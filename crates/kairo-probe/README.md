# kairo-probe

> The **doctor's reflex hammer**: a small command-line tool to test Kairo's eyes and hands on a real computer.

**Status:** M1. `env`, `displays`, `capture`, `watch`, `move`, `click`, `type` and `key` work. `a11y` works from **M5**.

## What is this?

A developer tool. Instead of running the whole app with an AI, you poke one part at a time: "can you see my monitors?", "click here", "type this". It's the fastest way to check a new platform backend.

## Imagine…

At a check-up, the doctor taps your knee with a little hammer to check your reflexes, one at a time. `kairo-probe` taps Kairo's capture and input, one at a time.

## Picture

```mermaid
flowchart LR
    Dev((developer)) --> P[kairo-probe]
    P -- env --> Core[kairo-core platform detection]
    P -- displays --> Cap[kairo-capture]
    P -- "click / type" --> Inp[kairo-input]
    P -- a11y --> A11y[kairo-a11y]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| `env` | Display server (Windows / X11 / Wayland / Headless), OS, CPU type |
| `displays` | One line per monitor: position, size, scale |
| `capture [--display N] [--out file.png]` | Capture timing, a content check (brightness and % not black, so you don't need to look at the picture), and PNG encode time |
| `watch --secs 10` | Prints *your* mouse and keyboard activity. Kairo's own input should never show up |
| `click X Y` / `type TEXT` | A 3-second countdown, then the real action |
| `a11y` | The accessibility tree as the AI would see it |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/main.rs` | Command-line parsing (clap) and one small function per command. |

## How to run and test it

```bash
cargo run -p kairo-probe -- env
cargo run -p kairo-probe -- displays
cargo run -p kairo-probe -- capture --repeat 5
cargo run -p kairo-probe -- watch --secs 10
cargo run -p kairo-probe -- click 400 300
cargo run -p kairo-probe -- type "hello from kairo"
# or: just probe env
```

## Things that can go wrong

- **Problem**: "not supported here … (arrives in milestone M1)". **Why**: that backend isn't built yet. **Fix**: expected on M0.
- **Problem**: the click landed in the wrong window. **Why**: you didn't switch windows during the countdown. **Fix**: use the 3 seconds to focus the target window.

## Words to know

- **CLI (command-line interface)**: a program you use by typing commands in a terminal.
- **Backend**: the platform-specific code behind a common interface.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
