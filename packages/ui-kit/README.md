# @kairo/ui-kit

> The **paint box**: Kairo's colours, corner roundness and fonts, shared by the desktop app and the website.

## What is this?

One place that defines how Kairo looks. If we change the purple accent here, every app that uses the kit changes too.

## Imagine…

Imagine a family painting a house together. If everyone mixed their own purple, every wall would be a slightly different shade. So they buy **one big tin** and everyone dips into it. This package is that tin.

## Picture

```mermaid
flowchart LR
    UK[ui-kit<br/>tokens.css + index.ts] -. "copied into" .-> Web[website, outside this repo<br/>own copy of tokens.css]
    UK -. "M3: overlay drawing colours" .-> Desktop[apps/desktop]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| — | CSS variables (`--kairo-accent`…) and a TS `colors` object |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/tokens.css` | Design tokens as CSS variables. |
| `src/index.ts` | The same tokens for TypeScript, such as canvas drawing on the overlay. |

## How to run and test it

```bash
pnpm --filter @kairo/ui-kit typecheck
```

## Things that can go wrong

- **Problem**: colours differ between CSS and TS. **Why**: someone changed one file but not the other. **Fix**: keep `tokens.css` and `index.ts` in sync.

## Words to know

- **Design token**: a named design value, like "accent colour = #7c5cff".

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
