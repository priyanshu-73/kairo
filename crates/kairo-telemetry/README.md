# kairo-telemetry

> The **diary that never writes secrets**: logging for developers, and opt-in speed metrics.

**Status:** M0 sets up logging (pretty for desktop, JSON for servers). Opt-in anonymous metrics arrive in **M6**.

## What is this?

When something goes wrong, developers read **logs**: notes the app writes about what it's doing. This crate sets up those notes in one consistent way for every Kairo program. It also enforces privacy: no screenshots, audio, typed text or API keys ever go in a log.

## Imagine…

Imagine a **ship's logbook**: "10:02, left harbour. 10:40, wind picked up." It helps figure out what happened later. But the captain never writes down the passengers' private conversations. Kairo's diary is the same.

## Picture

```mermaid
flowchart LR
    Desktop[desktop app] -- "init(Pretty)" --> T[kairo-telemetry]
    Services[cloud services] -- "init(Json)" --> T
    T --> Term[terminal / log file]
    T -. "M6, only if you opt in" .-> Metrics[anonymous speed metrics]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| `LogFormat::Pretty` or `LogFormat::Json`, plus the `RUST_LOG` variable | Configured logging for the whole program |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | `init(format)` sets up `tracing`. It reads the level from `RUST_LOG` (default `info`) and is safe to call twice. `init_with_file(path)` also writes the log to a file (the desktop app uses `default_log_file()`: `~/.local/state/kairo/kairo.log`, Windows `%LOCALAPPDATA%\Kairo\kairo.log`), keeping the run before as `kairo.log.1`. |

## How to run and test it

```bash
RUST_LOG=debug cargo run -p kairo-probe -- env   # see more detailed logs
```

## Things that can go wrong

- **Problem**: no logs appear. **Why**: `RUST_LOG` is set to a level above what you're looking for. **Fix**: `RUST_LOG=debug`, or `RUST_LOG=kairo_core=trace` for one crate.
- **Problem**: a log line contains private data. **Why**: a bug, which we treat as a security issue. **Fix**: report it privately (see [SECURITY.md](../../SECURITY.md)).

## Words to know

- **Log**: a line of text a program writes about what it's doing.
- **Log level**: how important a line is (error, warn, info, debug, trace).
- **Telemetry**: numbers sent back to developers to improve the app. In Kairo it's off unless you turn it on.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
