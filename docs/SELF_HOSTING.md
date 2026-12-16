# Self-hosting the cloud services

> The cloud services are under the **Kairo Enterprise License**. You may run them for development and testing. Production use needs a subscription. See [ee/LICENSE](../ee/LICENSE).
>
> You **don't** need any of this to use Kairo with your own API keys. The desktop app works fully on its own.

## Local development

```bash
cp .env.example .env           # fill in Razorpay TEST keys if you work on billing
just cloud-up                  # starts Postgres + Redis (infra/docker/docker-compose.dev.yml)
cargo run -p kairo-api         # http://localhost:8080/healthz
cargo run -p kairo-billing     # http://localhost:8082/healthz
```

## Pieces

| Service | Port | Needs |
|---|---|---|
| `kairo-api` | 8080 | Postgres, Redis, `ENTITLEMENT_SIGNING_KEY` |
| `kairo-gateway` | 8081 | Redis, upstream provider keys |
| `kairo-billing` | 8082 | Postgres, `RAZORPAY_*` |
| `kairo-worker` | — | Postgres |

## Entitlement keys

The API signs entitlement tokens with an Ed25519 **private** key (`ENTITLEMENT_SIGNING_KEY`). Desktop builds that should trust your server must embed the matching **public** key (M7 adds a build-time setting for this).

## Razorpay

1. Create **test** keys in the Razorpay dashboard (`rzp_test_…`).
2. Add a webhook pointing to `https://<your-host>/webhooks/razorpay`, with a secret. Subscribe to `subscription.*`, `order.paid`, `payment.failed` and `refund.processed`.
3. Put `RAZORPAY_KEY_ID`, `RAZORPAY_KEY_SECRET` and `RAZORPAY_WEBHOOK_SECRET` in `.env`.
