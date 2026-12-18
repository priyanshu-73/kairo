# kairo-desktop (src-tauri)

> The **puppeteer**: the Rust half of the desktop app that talks to your operating system.

**Status:** M2. Tray, hotkeys, windows, settings, keyring and "Test connection" work. Commands now run the **real agent loop** with your provider, with confirmations in the jelly badge's panel. Until the M1 eyes and hands land, a run stops with "screen capture … arrives in milestone M1".

## What is this?

This is the Rust program that starts when you open Kairo. It creates the tray icon and the windows, listens for hotkeys, saves settings, stores API keys in the keyring, and answers requests from the web UI.

## Imagine…

Imagine a **theatre stage manager**. They don't act, but they open the curtains (windows), ring the bell (hotkeys), keep the script (settings) and lock the valuables in the safe (keyring). When an actor whispers "I need a chair", the stage manager fetches it (a command).

## Picture

```mermaid
flowchart LR
    main[main.rs] --> lib[lib.rs: run]
    lib --> tray[tray.rs]
    lib --> hk[hotkeys.rs]
    lib --> win[windows/: command_bar · overlay · settings]
    lib --> st[state.rs: AppState]
    st --> set[settings.rs → settings.json]
    st --> keys[kairo-keys → OS keyring]
    UI[web UI] -- invoke --> cmd[commands/: settings · session · windows]
    cmd --> st
    cmd -- "emit session://state" --> UI
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| `invoke("save_settings", …)` and other commands from the UI | Saved settings, keys in the keyring, a model list, errors as plain text |
| Hotkey presses, tray clicks | Windows shown or hidden, kill switch |
| Session changes | `session://state` events to every window |

Where things are stored:
- Settings: `~/.config/dev.kairo.desktop/settings.json` (Linux) or `%APPDATA%\dev.kairo.desktop\settings.json` (Windows).
- API keys: the OS keyring, service `dev.kairo.desktop`, one entry per profile id. **Never** in settings.json.

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/main.rs` | Entry point. Hides the console window on Windows release builds. |
| `src/lib.rs` | Builds the Tauri app: plugins, setup (tray, overlay, hotkeys, first-run setup window); closing Settings or setup only hides them and the command list. |
| `src/state.rs` | `AppState`: settings, the session state machine and the key store, shared by all commands. |
| `src/settings.rs` | The `Settings` struct with defaults, plus atomic load and save of `settings.json`. |
| `src/error.rs` | `CmdError`: turns any error into a message the UI can show. |
| `src/tray.rs` | Tray icon and menu (Open, Stop, Settings, Run setup again, Quit). |
| `src/onboarding.rs` | Setup's rules: **who receives data** (Anthropic, OpenAI, "the server at 10.0.0.5"; a server on this computer counts as nobody), the exact "what is sent" text, and whether your consent still covers everyone. `submit_command` and Cloud voice refuse until it does. |
| `src/hotkeys.rs` | Global shortcut plugin: open/close the badge's panel, and the kill switch. |
| `src/windows/*.rs` | `badge.rs`: places the jelly badge (remembers your spot in `badge.json`, checks it is still on a screen), opens its panel toward the middle of the screen, and makes it click-through while Kairo works. Also the overlay (click-through, all monitors, draws nothing by default) and Settings. |
| `src/commands/*.rs` | Functions the UI may call: settings and keys, setup (`check_and_save_key`, `cloud_speech_models`, `check_setup`, `accept_consent`, `finish_onboarding`), session (`submit_command` runs the agent and forwards its events, `answer_confirm`, `kill_switch`), windows. |
| `src/memory.rs` | Short-term memory, like a sticky note that peels off after 30 minutes: what you asked, how it ended and what Kairo said, sent along with the next task so "send the same to Priya" makes sense. In memory only, never saved; Settings → Memory turns it off. |
| `src/confirm.rs` | `UiConfirmer`: asks "are you sure?" in the badge's panel (it pops open). No answer before the timeout means **no**. |
| `tauri.conf.json` | Window definitions, security policy (CSP) and installer settings. |
| `capabilities/default.json` | What our own windows are allowed to do. No file-system or shell access. |

## How to run and test it

```bash
pnpm --filter @kairo/desktop tauri dev
cargo clippy -p kairo-desktop -- -D warnings
```

## Things that can go wrong

- **Problem**: "could not register the open Kairo shortcut" in the logs. **Why**: another app already uses the shortcut (Kairo also shows a message about it), or you're on GNOME Wayland. **Fix**: change it in Settings (applies after restart), or use the tray.
- **Problem**: "settings.json is invalid". **Why**: the file was hand-edited with a mistake. **Fix**: fix the JSON or delete the file. Kairo recreates it with defaults (keys stay in the keyring).
- **Problem**: the overlay blocks clicks. **Why**: click-through wasn't applied. That can happen after showing on some systems. **Fix**: `overlay::show` re-applies it. If it still happens, please file a bug with your OS and desktop.

## Words to know

- **Tray**: the small icons area of your taskbar or top bar.
- **Global shortcut**: a key combo that works even when the app isn't focused.
- **CSP (Content Security Policy)**: rules about what the web UI may load. Ours allows only the app's own files.
- **Atomic save**: write to a temp file, then rename, so a crash can't leave half a file.

More words are in the [GLOSSARY](../../../docs/GLOSSARY.md).
