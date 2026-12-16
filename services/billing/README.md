# kairo-billing

> The **piggy bank**: takes payments through Razorpay and keeps an exact record of everyone's credits.

**License:** Kairo Enterprise License (source-available; see [ee/LICENSE](../../ee/LICENSE)).
**Status:** M0 checks Razorpay signatures (webhooks, payments, subscriptions), maps events to actions, and receives webhooks with tests. Saving events, updating plans and the credit ledger arrive in **M7**.

## What is this?

This service handles money. Customers pay through **Razorpay**, either monthly plans (subscriptions) or one-time credit top-ups (orders). Razorpay then calls this service (a **webhook**) to say "payment received". We check the message is genuinely from Razorpay, then give the customer their plan or credits.

## Imagine…

Imagine a **piggy bank with a notebook**.
- Each coin that goes in or out is written in the notebook with the date and why. You **never erase** a line. If you make a mistake, you write a new line to fix it. That's the **ledger**.
- The bank only accepts coins that carry a **secret stamp** from the real bank. Fake coins are thrown away. That's the **signature check**.
- If the same coin is shown twice, it's only counted once. That's **idempotency**.

## Picture

```mermaid
sequenceDiagram
    participant U as Customer
    participant R as Razorpay
    participant B as kairo-billing
    participant DB as Postgres
    U->>R: pays (checkout)
    R->>B: webhook + X-Razorpay-Signature
    B->>B: verify HMAC-SHA256 signature
    alt bad signature
        B-->>R: 401
    else good
        B->>DB: store event by id (skip if seen)
        B->>DB: activate plan / add credits (ledger row)
        B-->>R: 200 OK
    end
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| `POST /webhooks/razorpay` with the raw body and signature header | `200` (accepted), `401` (bad signature) or `400` (not JSON) |
| An event name such as `subscription.charged` | An `Effect`: `RenewPlan`, `AddTopUpCredits`, `SuspendPlan`… |
| Checkout result (`order_id`, `payment_id`, signature) | true/false from `verify_payment()` |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/razorpay.rs` | HMAC-SHA256 signature checks for webhooks, payments and subscriptions, compared in constant time. |
| `src/events.rs` | The webhook envelope and what each Razorpay event means for a customer. |
| `src/provider.rs` | `BillingProvider` trait and the `Razorpay` config (keys from environment variables, test-mode detection). |
| `src/main.rs` | The web server with the `/webhooks/razorpay` endpoint, plus tests that sign real requests. |

## How to run and test it

```bash
cargo test -p kairo-billing
# Run locally with Razorpay TEST keys (rzp_test_…) in .env:
cargo run -p kairo-billing
# Expose it to Razorpay's test dashboard with a tunnel (e.g. cloudflared) and send test webhooks.
```

## Things that can go wrong

- **Problem**: every webhook gets `401`. **Why**: `RAZORPAY_WEBHOOK_SECRET` doesn't match the secret in the Razorpay dashboard, **or** the body was changed before checking (it must be the raw bytes). **Fix**: copy the secret again. Never parse and re-serialize JSON before verifying.
- **Problem**: credits added twice. **Why**: Razorpay retries webhooks. **Fix**: from M7, events are stored by `x-razorpay-event-id` before processing, and the ledger has a `UNIQUE (reason, ref)` rule.
- **Problem**: a plan didn't activate. **Why**: a webhook was lost. **Fix**: the worker's daily reconciliation job (M7) asks Razorpay directly and fixes differences.

## Words to know

- **Razorpay**: an Indian payment company that handles cards, UPI, net-banking and subscriptions.
- **Webhook**: the payment company calling *our* server to tell us something happened.
- **HMAC-SHA256**: a fingerprint made with a secret. Only someone with the secret can make a matching one.
- **Idempotency**: doing the same thing twice has the same effect as doing it once.
- **Ledger**: an append-only list of money movements. The balance is the sum of all rows.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
