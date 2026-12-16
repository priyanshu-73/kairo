# kairo-gateway

> The **ticket counter** between Kairo Cloud users and the AI companies.

**License:** Kairo Enterprise License (source-available; see [ee/LICENSE](../../ee/LICENSE)).
**Status:** M0 serves `/healthz`. The model proxy, metering and rate limits arrive in **M7**.

## What is this?

Kairo Cloud customers don't bring their own API keys. Their app sends AI requests to this gateway instead. The gateway checks that they have credit, forwards the request to OpenAI or Anthropic using **Kairo's** keys, counts how many tokens were used, and records the cost.

## Imagine…

Imagine a **cinema ticket counter**. You show your membership card. The counter checks you still have movie credits, lets you into the right screen, and writes down that you used one credit. You never see the projector room, and nobody writes down what you whispered during the film.

## Picture

```mermaid
flowchart LR
    App[desktop app<br/>kairo_cloud provider] -- "request + token" --> GW[kairo-gateway]
    GW -- "check credit" --> DB[(Postgres / Redis)]
    GW -- "forward with Kairo's key" --> AI[OpenAI / Anthropic]
    AI -- "reply + token usage" --> GW
    GW -- "usage event" --> DB
    GW -- reply --> App
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| *(M7)* An AI request plus the user's access token | The provider's reply, streamed back |
| *(M7)* The provider's usage numbers | A row in `usage_events`, charged to the credit ledger by the worker |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/main.rs` | Starts the server (health check only for now). Doc comments describe the M7 design. |

## How to run and test it

```bash
cargo run -p kairo-gateway      # then: curl localhost:8081/healthz
```

## Things that can go wrong

- **Problem** (M7): voice feels laggy through the cloud. **Why**: the gateway is far from you or the AI provider. **Fix**: deploy the gateway in several regions close to users.
- **Problem** (M7): a user goes over their limit. **Why**: caps were only checked at the start of a long stream. **Fix**: the gateway also checks during streaming and closes the stream at the cap.

## Words to know

- **Proxy**: a middleman that forwards requests.
- **Metering**: counting usage so it can be billed.
- **Rate limit**: the most requests allowed per minute.
- **WebSocket**: a connection that stays open so data can flow both ways continuously (used for voice).

**Privacy rule:** the gateway **never logs request or response bodies**, because they contain screenshots and audio.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
