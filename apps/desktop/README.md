# Kairo Desktop

> The app you actually run: a jelly badge you click to type, a see-through overlay and a Settings window, all built with Tauri.

**Status:** M2. Tray, hotkeys, the jelly badge, Settings with keyring-backed API keys and "Test connection" work, and Kairo runs real tasks on your computer.

## What is this?

This folder is the desktop app. It has two halves:
- **`src-tauri/`**: the Rust part. It talks to your operating system: tray icon, hotkeys, windows, keyring, and later the agent.
- **`ui/`**: the web part. It's what you see: the jelly badge, the overlay and Settings, written in Svelte.

**Tauri** glues them together. It shows the web part in your system's own web view, so the app stays small (about 10 MB instead of about 150 MB).

## Imagine…

Imagine a **puppet show**. The **puppets** are what the audience sees (the `ui/`). The **puppeteer** behind the curtain pulls the strings and can reach the real world (the `src-tauri/` Rust code). The curtain between them has small holes: the puppets can only ask for things through **named holes** (Tauri commands), never reach through.

## Picture

```mermaid
flowchart TB
    subgraph app[apps/desktop]
        subgraph ui[ui/ — Svelte]
            CB[jelly badge]
            OV[overlay]
            ST[settings]
        end
        subgraph rust[src-tauri/ — Rust]
            CMD[commands]
            TRAY[tray + hotkeys]
            WIN[window helpers]
        end
        ui -- "invoke('submit_command')" --> CMD
        CMD -- "event: session://state" --> ui
    end
    rust --> crates[crates/: core, safety, keys, providers…]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| Your typed command (voice from M4) | Kairo working on your screen (from M2) |
| Provider choice and API key in Settings | `settings.json` (no keys) plus an entry in the OS keyring |
| Hotkey **Ctrl+Alt+K** (changeable in Settings) | The badge opens its panel: type and press Enter. Or just click the badge. Drag it to move it. |
| Kill switch **Ctrl+Alt+Escape** | Everything stops |

## The main pieces

| Path | What it does (one sentence) |
|---|---|
| `package.json` | JS dependencies and scripts (`dev`, `build`, `tauri`). |
| `vite.config.ts` | Builds three pages, one per window (`index.html`, `overlay.html`, `settings.html`). |
| `src-tauri/` | The Rust shell. See [its README](src-tauri/README.md). |
| `ui/` | The Svelte pages. See [its README](ui/README.md). |

## How to run and test it

```bash
# Linux system packages (Ubuntu/Debian):
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev \
                 libssl-dev libdbus-1-dev libxdo-dev build-essential pkg-config \
                 libpipewire-0.3-dev libclang-dev clang      # screen capture via portals
# Fedora: sudo dnf install webkit2gtk4.1-devel gtk3-devel libappindicator-gtk3-devel librsvg2-devel openssl-devel dbus-devel pipewire-devel clang-devel

pnpm install
pnpm --filter @kairo/desktop tauri dev     # or: just desktop
pnpm --filter @kairo/desktop typecheck     # check the UI types
pnpm --filter @kairo/desktop tauri build   # make installers (.deb, .rpm, AppImage / .msi, .exe)
```

## Things that can go wrong

- **Problem**: `webkit2gtk-4.1 not found` while building. **Why**: missing Linux system packages. **Fix**: install the packages above.
- **Problem**: the badge has a black square around it instead of being see-through. **Why**: no compositor is running (common on bare X11 window managers). **Fix**: run a compositor (e.g. `picom`) or use a desktop like GNOME/KDE.
- **Problem**: the hotkey does nothing on GNOME Wayland. **Why**: Wayland doesn't let apps grab global shortcuts. **Fix**: use the tray menu, or bind a system shortcut (see [docs/WAYLAND.md](../../docs/WAYLAND.md)).
- **Problem**: no tray icon on GNOME. **Why**: GNOME hides tray icons by default. **Fix**: install the "AppIndicator and KStatusNotifierItem Support" extension.

## Words to know

- **Tauri**: a toolkit for desktop apps with a Rust back end and a web front end.
- **WebView**: a browser engine built into the operating system that shows the app's pages.
- **Command (Tauri)**: a named Rust function the web UI is allowed to call.
- **Event (Tauri)**: a message Rust sends to the UI ("state changed").

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
