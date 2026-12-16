# kairo-api

> The Kairo Cloud **front desk**: sign-in, accounts, teams, plans, and syncing your settings.

**License:** Kairo Enterprise License (source-available; see [ee/LICENSE](../../ee/LICENSE)).
**Status:** M0 serves health checks (`/healthz`, `/readyz`) and has the first database schema written. Real endpoints arrive in **M7**.

## What is this?

A web server that Kairo Cloud users talk to. It knows who you are, which team you're in and which plan you pay for. It gives the desktop app a signed **entitlement token** (see `kairo-entitlements`).

## Imagine…

Imagine a **hotel front desk**. You check in (sign in), they look up your booking (your plan), and they hand you a key card (the entitlement token) that opens the doors you paid for. You don't go back to the desk every time you open a door. The card is enough.

## Picture

```mermaid
flowchart LR
    App[desktop app] -- "device-code sign-in" --> API[kairo-api]
    Web[web dashboard] --> API
    API --> DB[(Postgres)]
    API --> Redis[(Redis)]
    API -- "signed entitlement token" --> App
    Billing[kairo-billing] -- "plan changed" --> DB
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| `GET /healthz` | `{"status":"ok","version":"0.1.0"}` |
| *(M7)* Sign-in requests from the app and the website | Access tokens and entitlement tokens |
| *(M7)* Settings to sync, org policies | Stored and served back to your other devices |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/main.rs` | Starts the server and shuts it down gracefully on Ctrl+C. |
| `src/config.rs` | Reads settings from environment variables (`API_BIND`…). |
| `src/routes/mod.rs` | Lists every URL the API answers. |
| `src/routes/health.rs` | Liveness and readiness checks for load balancers. |
| `migrations/0001_init.sql` | Database tables: users, orgs, subscriptions, the credit ledger, usage events and webhook events. |

## How to run and test it

```bash
cargo test -p kairo-api
just cloud-up                           # Postgres + Redis in Docker
cargo run -p kairo-api                  # then: curl localhost:8080/healthz
```

## Things that can go wrong

- **Problem**: "address already in use". **Why**: something else is on port 8080. **Fix**: `API_BIND=0.0.0.0:9080 cargo run -p kairo-api`.
- **Problem** (M7): `/readyz` fails. **Why**: Postgres or Redis isn't reachable. **Fix**: `just cloud-up`, and check `DATABASE_URL` / `REDIS_URL`.

## Words to know

- **API**: a set of web addresses that programs (not people) call.
- **Health check**: a tiny "are you alive?" request used by servers and load balancers.
- **Migration**: a versioned script that creates or changes database tables.
- **Device-code sign-in**: the "go to this website and enter this code" login used by desktop and TV apps.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
