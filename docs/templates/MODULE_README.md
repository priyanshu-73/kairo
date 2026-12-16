<!--
  MODULE README TEMPLATE
  Copy this file to the root of every crate, service, app and package as README.md.
  Keep all eight "##" headings exactly as written: scripts/check-docs.sh looks for them.

  Writing rules (the "5-year-old test"):
  - Short sentences. One idea per sentence.
  - Start with a real-world comparison before any technical words.
  - When you must use a technical word, explain it right there, and add it to docs/GLOSSARY.md.
  - Show a picture (Mermaid diagram) before a wall of text.
-->

# <module-name>

> One line: what this module is, in everyday words.

## What is this?

One or two sentences. If a 5-year-old asked "what does this do?", what would you say?

## Imagine…

A real-world comparison. For example: "This is the app's **eyes**. Just like your eyes look at a picture and tell your brain what is there…"

## Picture

```mermaid
flowchart LR
    A[Who sends things here] --> M[this module] --> B[Who it hands things to]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| … | … |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | … |

## How to run and test it

```bash
cargo test -p <crate-name>
```

## Things that can go wrong

- **Problem**: what you see. **Why**: … **Fix**: …

## Words to know

- **Word**: one-sentence meaning. (More in [GLOSSARY](../../docs/GLOSSARY.md).)
