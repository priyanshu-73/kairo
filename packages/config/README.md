# @kairo/config

> The **house rules**: shared TypeScript settings so every package follows the same strictness.

## What is this?

A base `tsconfig` that other packages extend, so we set "strict mode on" once instead of in every folder.

## Imagine…

A family has **one list of house rules** on the fridge: shoes off, lights off when you leave. Each kid's room follows the same list, and a room can add its own extra rule.

## Picture

```mermaid
flowchart LR
    Base[config/tsconfig.base.json] --> UK[ui-kit]
    Base --> AC[api-client]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| `"extends": "@kairo/config/tsconfig.base.json"` | Strict, modern TypeScript settings |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `tsconfig.base.json` | Strict compiler options shared by packages. |

## How to run and test it

```bash
pnpm -r typecheck
```

## Things that can go wrong

- **Problem**: lots of new type errors after a change here. **Why**: every package inherits these settings. **Fix**: change rules in small steps and fix the packages in the same PR.

## Words to know

- **tsconfig**: the settings file for the TypeScript compiler.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
