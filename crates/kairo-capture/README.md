# kairo-capture

> Kairo's **eyes**: takes pictures of your screen so the AI can see what's there.

**Status:** M1 is done. **X11** works and is tested, both on a real X server and on a dual-monitor GNOME laptop (10–20 ms per 1080p frame). **Wayland** (portal) and **Windows** (xcap) are built and type-checked, but still need testing on those systems.

## What is this?

This crate takes **screenshots**: pictures of what's on your monitors right now. It hands them to the rest of Kairo as `Frame`s. It knows how to do this on Windows, on Linux with X11, and on Linux with Wayland. Each one needs a different trick.

## Imagine…

Imagine you're helping a friend over a video call. Your friend can't help until you **point your camera at the screen**.

- On **Windows** and **X11**, the camera is just lying on the table: Kairo can pick it up and look.
- On **Wayland**, the camera is in a locked cupboard. Kairo has to **ask permission** first ("Kairo wants to share your screen: Allow?"). After you say yes, a stream of pictures flows in through a pipe called **PipeWire**.

## Picture

```mermaid
flowchart LR
    Agent[agent loop<br/>kairo-core] -- "capture(display)" --> CAP[kairo-capture]
    CAP --> X11[X11<br/>x11rb GetImage<br/>~10–20 ms]
    X11 -. "KAIRO_X11_CAPTURE=portal (opt-in)" .-> P[kairo-portal<br/>ScreenCast]
    CAP --> WL[Wayland<br/>kairo-portal ➜ PipeWire]
    CAP --> WIN[Windows<br/>xcap]
    X11 & P & WL & WIN -- "Frame (in memory only)" --> Agent
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| "Which monitors are there?" | A list of `Display`s: position, size, scale, primary or not |
| "Take a picture of display #1" | A `Frame`: pixels in memory, size, and the time it was taken |
| A `Frame` and a target size | A small picture for the AI (`AutoEncoder`: PNG, or JPEG when the PNG would be over 300 KB) |

The pixels are **never written to disk**.

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | `default_source()` picks the backend for your desktop: X11, Wayland or Windows. |
| `src/x11_source.rs` | X11 capture: one persistent connection, monitors from RandR 1.5, and one `GetImage` per frame with **no pixel conversion** (the data is already BGRA). An all-black frame (screen asleep or locked) is retried once, then reported as an error. Portal mode is opt-in. |
| `src/portal_source.rs` | Wayland capture: frames from the shared `kairo-portal` session. |
| `src/xcap_source.rs` | Windows capture through the `xcap` crate. |
| `src/encode.rs` | `PngEncoder`: shrinks a frame to the AI's size and writes a fast PNG (about 35 ms for 1080p → 720p in a release build). `AutoEncoder` (used by the app): the same PNG, but a busy screen (photos, video) whose PNG would be big is sent as a JPEG instead, which is several times smaller and uploads faster. |
| `examples/x11_diag.rs` | Diagnostic that compares X11 capture methods and prints statistics only (no images). |

## How to run and test it

```bash
cargo test -p kairo-capture
cargo run -p kairo-probe -- env        # which backend will be used on this machine
cargo run -p kairo-probe -- displays   # list monitors (works from M1)
```

## Things that can go wrong

- **Problem** (X11): "your screen looks blank". **Why**: the screen is asleep (blanked after idle) or locked. A blanked screen really is black to every app. **Fix**: wake the screen. If it's clearly on and this still happens, your compositor hides pixels from X11: set `KAIRO_X11_CAPTURE=portal` and approve the "Share your screen" dialog once.
- **Problem** (Wayland): the dialog appears every time. **Why**: your portal backend ignores restore tokens. **Fix**: see [docs/WAYLAND.md](../../docs/WAYLAND.md).
- **Problem** (Wayland): black frames. **Why**: the portal backend for your desktop is missing. **Fix**: install `xdg-desktop-portal-gnome` or `-kde` (or `-wlr` / `-hyprland` for screen only, see [docs/WAYLAND.md](../../docs/WAYLAND.md)), to match your desktop.
- **Problem**: unusual X11 colour depth. **Why**: only 24/32-bit screens are supported. **Fix**: use a 24-bit display mode, which is the default almost everywhere.

## Words to know

- **Display server**: the program that draws windows on Linux: X11 (old, open) or Wayland (new, private by design).
- **Portal**: a "permission desk" on Linux that apps ask before using the screen, camera or files.
- **PipeWire**: the Linux system that streams screen video and audio between programs.
- **Frame**: one screenshot.
- **Compositor**: the part of the desktop that combines windows into the final picture. When the screen is blanked it stops painting, so screenshots come back black.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
