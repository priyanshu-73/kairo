# Contributing to Kairo

Thank you for helping! This page explains how to make a change and get it merged.

## 1. Before you start

- For bugs or small fixes, just open a pull request (PR).
- For big changes, such as a new provider, a new platform or a change to the safety engine, open an [issue](https://github.com/priyanshu-73/kairo/issues) or [discussion](https://github.com/priyanshu-73/kairo/discussions) first. That way nobody wastes work.
- The first time you open a PR, a bot asks you to sign the **Contributor License Agreement (CLA)**. It says you're allowed to give us the code, and that we can keep shipping it under our licenses, including the commercial ones. You sign once by clicking a link.

## 2. Set up your machine

```bash
git clone https://github.com/priyanshu-73/kairo.git && cd kairo
./scripts/bootstrap.sh   # tells you what is missing
just check               # format + lint + test + docs check
just ci                  # everything GitHub CI runs, in Docker (needs Docker)
```

**Before you push or open a pull request, run `just ci`.** `just check` only
checks your own system. CI also checks the code **for Windows** and the
**licences and security of every dependency**. Code that only Linux uses
becomes "never used" on Windows, and CI treats that warning as an error. If
`just ci` passes, CI passes. The first run takes about half an hour; later runs
are much faster. `just ci fast` skips the Windows part.

## 3. Where things live

```
apps/       things people run (desktop app, website)
crates/     Rust building blocks (open source)
services/   Kairo Cloud backend (Enterprise License)
ee/         enterprise-only features (Enterprise License)
packages/   shared TypeScript code
docs/       explanations for humans
```

The full map is in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## 4. The golden rules

1. **Every module has a kid-friendly README.** If you add a crate, service, app or package, copy [docs/templates/MODULE_README.md](docs/templates/MODULE_README.md) into it and fill in every section. CI runs `scripts/check-docs.sh` and fails if a section is missing.
2. **Update the module README when you change how a module works.**
3. **Never write screen frames or audio to disk or logs.** No exceptions.
4. **Any new action must go through `kairo-safety`.** No action can skip it.
5. **Platform code stays behind traits.** Linux and Windows code goes in `cfg`-gated modules in the platform crates, never in `kairo-core`.
6. **Explain new words.** If a doc uses a new technical word, add it to [docs/GLOSSARY.md](docs/GLOSSARY.md).

## 5. Code style

- Rust: `cargo fmt`, plus `cargo clippy -- -D warnings`. Every public item needs a `///` doc comment.
- TypeScript and Svelte: Prettier and ESLint, with TSDoc on exported functions.
- Commits: [Conventional Commits](https://www.conventionalcommits.org/), for example `feat(capture): add PipeWire source`.

## 6. Making a big decision?

Write a short **ADR** (Architecture Decision Record) in [docs/adr/](docs/adr/). Copy the newest one and bump the number.
