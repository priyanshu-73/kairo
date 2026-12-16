# ee/ (Enterprise Edition)

> The **members-only room**: features for paying teams and companies, like single sign-on and audit logs.

**License:** Kairo Enterprise License ([ee/LICENSE](LICENSE)). It also covers `services/`.
**Status:** empty in M0. Team and enterprise features arrive in **M8**.

## What is this?

This folder holds the source code for features that only paying organizations use:
- **SSO / SAML**: sign in with your company account;
- **Org safety policies**: an admin sets the safety rules for everyone;
- **Audit log**: a record of what Kairo did, in text only and never screenshots, for compliance.

In plain words, the license says: you can **read, change and test** this code for free. **Running it for real** (in production) needs a paid subscription. Everything outside `ee/` and `services/` stays Apache-2.0 open source.

## Imagine…

Imagine a **public library** (the open-source app). Anyone can walk in and read any book for free. Upstairs is a **members' room** with meeting rooms and a photocopier for businesses. You can peek in and see how it works, but businesses pay a membership to use it every day. That membership keeps the library open.

## Picture

```mermaid
flowchart LR
    OSS[apps/desktop + crates/<br/>Apache-2.0] -- "uses if subscribed" --> Cloud[services/<br/>Enterprise License]
    Cloud --> EE[ee/<br/>SSO · org policy · audit log]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| *(M8)* Org admin settings | Policies pushed to members' desktop apps, plus SSO sign-in and audit records |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `LICENSE` | The Kairo Enterprise License text (a draft to be reviewed by a lawyer before launch). |

## How to run and test it

Nothing to run yet. From M8, `cargo test` and `pnpm test` cover these features like everything else.

## Things that can go wrong

- **Problem**: someone opens a PR that moves an `ee/` feature into the Apache-licensed area, or the other way round. **Why**: licensing mistakes are easy to make. **Fix**: maintainers check license boundaries in review. The CLA lets us keep both licenses.

## Words to know

- **Open core**: the core product is open source, and some extra business features are paid.
- **SSO / SAML**: signing in with your company's identity system.
- **Audit log**: a tamper-evident record of who did what, and when.
- **CLA (Contributor License Agreement)**: a one-time agreement contributors sign so the project can ship their code under its licenses.

More words are in the [GLOSSARY](../docs/GLOSSARY.md).
