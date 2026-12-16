# kairo-worker

> The **night-shift helper**: does Kairo Cloud's background chores that don't need to happen this very second.

**License:** Kairo Enterprise License (source-available; see [ee/LICENSE](../../ee/LICENSE)).
**Status:** M0 starts up and waits. Jobs arrive in **M7**.

## What is this?

Some work shouldn't slow down a web request: adding up usage, retrying failed webhooks, double-checking subscriptions with Razorpay, sending emails. The worker does these jobs in the background on a schedule.

## Imagine…

Imagine a shop. During the day, the cashier serves customers quickly. After closing, the **night-shift helper** counts the till, restocks shelves and writes the reorder list. Customers never wait for that work.

## Picture

```mermaid
flowchart LR
    W[kairo-worker] -- "every minute" --> U[sum usage_events ➜ credit_ledger]
    W -- "every few minutes" --> R[retry unprocessed webhook_events]
    W -- "daily" --> Z[reconcile subscriptions with Razorpay]
    W -- "on events" --> E[send emails: receipts, payment failed, low credits]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| *(M7)* Rows in `usage_events` and `webhook_events` | Ledger entries, updated subscriptions, emails |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/main.rs` | Starts logging and waits. Doc comments list the M7 jobs. |

## How to run and test it

```bash
cargo run -p kairo-worker
```

## Things that can go wrong

- **Problem** (M7): two workers process the same job. **Why**: several copies are running. **Fix**: jobs take a Postgres row lock (`FOR UPDATE SKIP LOCKED`), so each job runs once.

## Words to know

- **Background job**: work done later, outside a user's request.
- **Reconciliation**: comparing two records (ours and Razorpay's) and fixing any difference.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
