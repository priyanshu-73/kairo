# kairo-input

> Kairo's **hands**: it moves the mouse and types. It also *feels* when **you** touch the mouse, so it can let go at once.

**Status:** M1 is done. **X11** is tested on a real X server: pointer glide, click, Unicode typing, shortcuts, and a watcher that ignores Kairo's own input (0 false alarms). **Windows** (enigo + hooks) and **Wayland** (portal) are built and type-checked, but still need testing on those systems. On Wayland, apps can't watch input, so the kill switch is how you stop Kairo there.

## What is this?

This crate does the actions the AI decided on: click here, type this, press Ctrl+S. It also watches for *real* human input. If you move the mouse while Kairo is working, Kairo stops right away. Your hands always win.

## Imagine…

Imagine a **driving-school car with two steering wheels**. The student (Kairo) drives, but the teacher (you) has a second wheel and brake. The moment the teacher touches them, the student lets go.

- `InputSink` is the student's hands on the wheel.
- `HumanWatcher` is the sensor on the teacher's wheel.

## Picture

```mermaid
flowchart LR
    Exec[executor<br/>after safety check] -- "Action: click / type / key" --> INP[kairo-input<br/>InputSink]
    INP --> OS[Windows SendInput · X11 XTest · Wayland portal/libei]
    You((You)) -- "move mouse" --> Hook[OS input hook]
    Hook --> HW[HumanWatcher] -- "HumanInputEvent::Mouse" --> Session[session ➜ Interrupted]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| An `Action` (already approved by `kairo-safety`) | Real mouse or keyboard events on your computer |
| Your physical mouse and keyboard activity | `HumanInputEvent`s (`Mouse`, `Keyboard`, `KillSwitch`) to every subscriber |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | `default_sink()` / `sink_with(options)` pick the backend. `start_watching()` starts the platform watcher. `HumanWatcher` broadcasts events. `glide()` makes smooth pointer paths. |
| `src/enigo_sink.rs` | X11 and Windows input through `enigo`, on one worker thread so actions stay in order. The pointer glides so you can follow it. Long typing goes in 12-character chunks and glides go step by step, both checking an abort flag, so a takeover stops them within milliseconds. `paste` puts long text in through the clipboard (`arboard`) with Ctrl+V and then restores what you had copied. |
| `src/portal_sink.rs` | Wayland input through the portal: absolute pointer motion per monitor, buttons, scroll, and typing by keysym. |
| `src/keys.rs` | Key names → `enigo` keys and X keysyms (including Unicode characters). |
| `src/watch/x11.rs` | Watches XInput2 **raw** events and ignores the XTEST devices Kairo itself uses. |
| `src/watch/windows.rs` | Low-level hooks that ignore events Windows marks as *injected* (Kairo's own). Also sets per-monitor DPI awareness. |

## How to run and test it

```bash
cargo test -p kairo-input
cargo run -p kairo-probe -- click 200 300     # works from M1 (3-second countdown first)
cargo run -p kairo-probe -- type "hello"
```

## Things that can go wrong

- **Problem** (Windows): clicks do nothing in some windows. **Why**: Windows blocks normal apps from controlling "admin" (elevated) apps. This is called UIPI. **Fix**: Kairo detects this and tells you. Run Kairo as admin only if you really need to.
- **Problem** (Wayland): a "Allow remote control?" dialog appears. **Why**: Wayland asks before any app controls input. **Fix**: allow it. Kairo keeps the permission for the session.
- **Problem** (Wayland): moving the mouse doesn't stop Kairo. **Why**: Wayland doesn't let apps watch input, by design. **Fix**: use the kill switch (Ctrl+Alt+Esc or the tray).
- **Problem**: Kairo stops whenever *it* moves the mouse. **Why**: the watcher counted Kairo's own events as human ones. **Fix**: that's a backend bug. Each backend must filter out its own injected events (see the table above).

## Words to know

- **Input injection**: making the computer believe a mouse or keyboard did something.
- **UIPI**: User Interface Privilege Isolation. Windows won't let lower-privilege apps control higher-privilege ones.
- **libei**: the new Linux library for sending emulated input on Wayland.
- **XInput2 raw events**: X11's way to see every real mouse or key event, along with which device it came from.
- **XTEST**: the X11 extension Kairo uses to send input. Events from it are ignored by the watcher.
- **Keysym**: a number for a key's meaning ("Enter", "é"), used for typing on Wayland.
- **Broadcast channel**: a radio station. One sender, and anyone can tune in.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
