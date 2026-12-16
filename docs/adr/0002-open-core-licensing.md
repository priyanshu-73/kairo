# ADR 0002: Open core: Apache-2.0 app, source-available cloud

- **Status:** accepted
- **Date:** 2026-12-15

## Context

We want Kairo to be truly open source *and* to fund its development.

## Decision

- Desktop app and `crates/` are **Apache-2.0**.
- `services/` and `ee/` are under the **Kairo Enterprise License** (source-available, production use needs a subscription).
- Contributors sign a **CLA**. The name and logo are protected by a **trademark policy**.
- Paid features only add cloud-backed capabilities (managed models, sync, team policy, audit, SSO). Local features are never locked.

## Why we chose this (plain words)

Anyone can use, change and share the app for free, forever. Companies that want the hosted service, or team features, pay. That money keeps the free app alive. The CLA lets us keep offering both licenses. The trademark stops someone from selling a copy under our name.

## Consequences

- Apache crates must never depend on `services/` or `ee/`.
- Reviewers check license boundaries on every PR.
