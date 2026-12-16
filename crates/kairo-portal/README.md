# kairo-portal

> The **permission desk** on Linux: one approved session that lets Kairo see the screen (and, on Wayland, use the mouse and keyboard).

**Status:** M1. It's built and type-checked, and the screen-only mode is available on X11 as an opt-in (`KAIRO_X11_CAPTURE=portal`). The full RemoteDesktop mode (Wayland input) still **needs testing on a real Wayland session**.

## What is this?

On modern Linux, especially **Wayland**, an app may not look at your screen or move your mouse on its own. It has to ask the desktop through **xdg-desktop-portal**, and you approve in a dialog. This crate opens that session once and shares it with `kairo-capture` (screen) and `kairo-input` (mouse and keyboard), so you only see **one** dialog.

## Imagine…

Imagine a museum where you can't take photos or touch exhibits unless the **front desk** gives you a wristband. You ask once. The desk gives you a band for photos (screen) and one for touching (input). After that, every guard just checks the band. Next visit, you show your saved ticket (the *restore token*) and skip the queue.

## Picture

```mermaid
flowchart LR
    Cap[kairo-capture] --> P[kairo-portal<br/>PortalSession]
    Inp[kairo-input<br/>Wayland] --> P
    P -- "D-Bus (ashpd)" --> Portal[xdg-desktop-portal<br/>dialog: Allow?]
    Portal -- "PipeWire fd + stream ids" --> P
    P -- "video thread" --> PW[(PipeWire)]
    PW -- "newest frame per monitor" --> P
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| `PortalSession::shared()` (Wayland) | One RemoteDesktop + ScreenCast session (dialog the first time) |
| `PortalSession::shared_screencast()` (X11 fallback) | A screen-only session |
| `frame(i)` | The newest `Frame` of monitor `i` (in memory only) |
| `move_to(point)`, `button()`, `scroll()`, `keysym()` | Pointer and keyboard events (Wayland session only) |

The restore token is saved in `~/.local/state/kairo/` so later runs can skip the dialog, if your desktop supports that.

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | Front door. On non-Linux systems every call says "unsupported". |
| `src/linux.rs` | Opens the portal session(s), saves the restore tokens, runs the PipeWire video thread (connected through the portal's file descriptor, so it also works in Flatpak), and sends input. |

## How to run and test it

```bash
cargo check -p kairo-portal
# Live: on a Wayland session (or an X11 desktop with a GPU compositor), run
cargo run -p kairo-probe -- capture       # approve the "Share screen" dialog
```

## Things that can go wrong

- **Problem**: "screen sharing was not allowed". **Why**: you pressed Cancel in the dialog. **Fix**: run again and choose Share.
- **Problem**: the dialog appears every time. **Why**: your portal backend ignores restore tokens. **Fix**: update `xdg-desktop-portal-gnome`/`-kde`, or delete `~/.local/state/kairo/` once and approve again.
- **Problem**: "no video from the screen-sharing stream yet". **Why**: PipeWire isn't running, or the wrong portal backend is installed. **Fix**: install `pipewire`, `wireplumber` and the portal backend for your desktop (see [docs/WAYLAND.md](../../docs/WAYLAND.md)).
- **Problem**: "monitor … was not shared". **Why**: you picked a different screen in the dialog. **Fix**: share all screens, or the one Kairo should use.

## Words to know

- **Portal (xdg-desktop-portal)**: the Linux "permission desk" for screen, input and files.
- **PipeWire**: the system that streams the screen video to Kairo.
- **Restore token**: a saved "yes" that lets later sessions skip the dialog.
- **Keysym**: a number for a key's meaning (like "Enter" or "é"), used to type through the portal.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
