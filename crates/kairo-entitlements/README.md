# kairo-entitlements

> The **wristband at a theme park**: proof of which rides (cloud features) you paid for.

**Status:** working in M0. It signs and verifies tokens, with tests for forgery, tampering and expiry. The cloud API starts handing out tokens in **M7**.

## What is this?

When you sign in to Kairo Cloud, the server gives the app a small **signed token**. It says "this person is on the Pro plan until 31 March, with managed models and sync". The app checks the signature with Kairo's **public key**. Without the server's **private key**, nobody can make a token that passes.

The free, open-source app **never needs a token**. Without one you get the full local app. Tokens only switch on features that use Kairo's servers anyway.

## Imagine…

At a theme park, you get a **wristband** at the entrance. Ride operators don't call the ticket office every time. They just look at the band: right colour, right date, can't be faked. If you draw your own band with a marker, they can tell.

## Picture

```mermaid
flowchart LR
    API[Kairo Cloud API<br/>has the PRIVATE key] -- "sign(claims)" --> T[token<br/>header.payload.signature]
    T --> App[desktop app<br/>has the PUBLIC key]
    App -- "verify()" --> E{valid?}
    E -- yes --> Unlock[unlock cloud features]
    E -- no / none --> Free[free plan: all local features]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| A token string, Kairo's public key and the current time | `Entitlements` (plan, features, expiry), or `Malformed` / `WrongAlgorithm` / `BadSignature` / `Expired` |
| *(server only, `issuer` feature)* Claims plus the private key | A signed token |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | `Plan`, `Feature`, `Entitlements` (with `free()`), `verify()`, and `sign()`, which is only built with the `issuer` feature. |

## How to run and test it

```bash
cargo test -p kairo-entitlements
```

## Things that can go wrong

- **Problem**: "token expired" right after signing in. **Why**: your computer's clock is wrong by more than 60 seconds. **Fix**: turn on automatic time sync.
- **Problem**: "bad signature" on a self-hosted cloud. **Why**: the app has Kairo's public key, but your server signs with a different private key. **Fix**: build the app with your server's public key (see [docs/SELF_HOSTING.md](../../docs/SELF_HOSTING.md)).

## Words to know

- **JWT (JSON Web Token)**: a standard format for signed tokens: three base64 parts joined by dots.
- **Ed25519 / EdDSA**: a modern, fast digital-signature method.
- **Public / private key**: the private key signs and stays secret. The public key can only *check* signatures, so it's safe to share.
- **Claims**: the facts written inside a token.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
