# @kairo/api-client

> The **phone book and phone** for calling Kairo Cloud from TypeScript.

**Status:** M0 has a hand-written `health()` call. In **M7** it's generated automatically from the API's OpenAPI description.

## What is this?

A small TypeScript library that knows the Kairo Cloud API's addresses and data shapes, so the website (and later the desktop UI) can call it without typos.

## Imagine…

Instead of remembering every friend's number, you press their name in your **phone's contacts**. The contacts app knows the number. This package is the contacts app for our API.

## Picture

```mermaid
flowchart LR
    Web[M7: Cloud dashboard] --> C[api-client<br/>KairoApi]
    C -- "GET /healthz" --> API[services/api]
    Spec[schemas/openapi.yaml] -. "M7: generates" .-> C
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| Base URL and optional access token | Typed results such as `Health` |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/index.ts` | `KairoApi` class with a typed `health()` call. |

## How to run and test it

```bash
pnpm --filter @kairo/api-client typecheck
```

## Things that can go wrong

- **Problem**: types don't match the server. **Why**: the API changed and the client wasn't regenerated. **Fix**: from M7, run `scripts/gen-openapi` after API changes.

## Words to know

- **OpenAPI**: a standard file that describes every address and data shape of an API, so tools can generate clients.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
