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
| Your typed or spoken command | Kairo working on your screen, with a red ghost pointer and notes drawn over it |
| Provider choice and API key in Settings | `settings.json` (no keys) plus an entry in the OS keyring |
| Hotkey **Alt+Space** (changeable in Settings) | The badge opens its panel: type and press Enter. Or just click the badge. Drag it to move it. |
| Kill switch **Ctrl+Alt+Escape** | Everything stops |
| *(Voice on, Hold to talk: the default)* Hold **Alt+Space** while talking | Each sentence becomes a task as soon as you pause, while you still hold it. Letting go sends what you were saying and turns the microphone off; Kairo keeps working. Only you are heard, so other people talking nearby never start a task. When Kairo asks "are you sure?", hold the shortcut and say "yes" or "no". |
| *(Voice on, Live mode, opt-in)* Tap **Alt+Space** once, then talk | Each sentence becomes a task. Say more while it works: commands wait their turn (the blob shows how many). Say "stop" to stop it and drop the waiting ones. Tap again or say "stop listening" to end. When Kairo asks "are you sure?" (in the badge), say "yes" or "no". Best in a quiet room: it hears everyone nearby. |

> **GNOME and Alt+Space:** GNOME uses Alt+Space for the window menu, so Kairo cannot get it. Free it with `gsettings set org.gnome.desktop.wm.keybindings activate-window-menu "[]"` (undo: `gsettings reset org.gnome.desktop.wm.keybindings activate-window-menu`), then restart Kairo.

## The main pieces

| Path | What it does (one sentence) |
|---|---|
| `package.json` | JS dependencies and scripts (`dev`, `build`, `tauri`). |
| `vite.config.ts` | Builds four pages, one per window (`index.html`, `overlay.html`, `settings.html`, `onboarding.html`). |
| `src-tauri/` | The Rust shell. See [its README](src-tauri/README.md). |
| `ui/` | The Svelte pages. See [its README](ui/README.md). |

## First-run setup

Think of the safety talk before a ride: you hear what will happen, say "yes", then it starts.
The first time Kairo opens it shows **setup** instead of Settings (tray → "Run setup again…" shows it later):

1. **AI**: pick Anthropic, OpenAI or your own server. A pasted key is **checked with the provider before it is saved**, and a refused key is never saved. Then pick a model from the ones the key can use.
2. **What is sent, and to whom**: the exact text of what leaves the computer and which company gets it. **Nothing is sent before "I understand"**. Switching to a new company later (another provider, or Cloud voice) asks again.
3. **Permissions**: see the screen, move the mouse and type, hear you, read buttons and labels. Each is checked on this computer, and nothing is sent. Allowed ones fold away; on Wayland the desktop asks the first time.
4. **Voice**: Live or hold-to-talk, then **On this PC** (Whisper, private) or **Cloud**. Cloud asks your provider which speech models it has and offers **only those**. A provider with none (Anthropic, a chat-only gateway) can't be used for voice.
5. **Practice** (optional): a pretend app in the window, plus the kill switch and the shortcut.

The flow follows freefall's first run. The rules are in `src-tauri/src/onboarding.rs` and `ui/src/lib/onboardingFlow.ts`.

## How to run and test it

```bash
# Linux system packages (Ubuntu/Debian):
sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev \
                 libssl-dev libdbus-1-dev libxdo-dev libasound2-dev cmake build-essential pkg-config \
                 libpipewire-0.3-dev libclang-dev clang      # screen capture via portals
# Fedora: sudo dnf install webkit2gtk4.1-devel gtk3-devel libappindicator-gtk3-devel librsvg2-devel openssl-devel dbus-devel pipewire-devel clang-devel

pnpm install
pnpm --filter @kairo/desktop tauri dev     # or: just desktop
pnpm --filter @kairo/desktop typecheck     # check the UI types
pnpm --filter @kairo/desktop tauri build   # make the installer (.deb on Linux, .exe on Windows)
```

**On Windows**, use the script instead of a plain `tauri build`. It uses the release settings (without them voice is very slow) and says which tools are missing:

```powershell
.\scripts\build-windows.ps1              # build and start Kairo
.\scripts\build-windows.ps1 -Installer   # build the setup .exe
```

Quit any running Kairo before you start this one: only one runs at a time. This build uses the same settings, keys and speech model as an installed Kairo.

## Things that can go wrong

- **Problem**: `webkit2gtk-4.1 not found` while building. **Why**: missing Linux system packages. **Fix**: install the packages above.
- **Problem**: the badge has a black square around it instead of being see-through. **Why**: no compositor is running (common on bare X11 window managers). **Fix**: run a compositor (e.g. `picom`) or use a desktop like GNOME/KDE.
- **Problem**: the hotkey does nothing on GNOME Wayland. **Why**: Wayland doesn't let apps grab global shortcuts. **Fix**: use the tray menu, or bind a system shortcut (see [docs/WAYLAND.md](../../docs/WAYLAND.md)).
- **Problem**: "Couldn't turn your voice into text … HTTP 401 … key not allowed to access model". **Why**: Voice was set to use a cloud speech service, and your key only serves other models. **Fix**: Settings → Voice → "On this PC", then download the Small model (190 MB, once).
- **Problem**: Kairo ignores you ("it sounded far away"). **Why**: you are much quieter than your usual commands (further from the laptop); the log says "ignored: far-away voice". **Fix**: come closer, or delete `~/.config/dev.kairo.desktop/voice_level.json` so it learns your level again, or turn off "Ignore far-away voices".
- **Problem**: in a noisy room a sentence never seems to end. **Why**: the noise sounds like talking. **Fix**: keep "Reduce background noise" on (Settings → Voice); move away from the fan or speaker.
- **Problem**: the voice button says the speech model isn't downloaded. **Why**: local speech-to-text needs a model file. **Fix**: Settings → Voice → Download next to Small.
- **Problem**: "Finish setup first" when you give Kairo a task. **Why**: nothing is sent before you agree to what is sent. **Fix**: finish setup (it opens by itself).
- **Problem**: Cloud voice says your provider has no speech-to-text models. **Why**: that server only serves chat or vision models. **Fix**: choose On this PC, or add an OpenAI key just for voice (the Cloud box offers it).
- **Problem**: the gear button did nothing after Settings was closed once. **Why**: closing destroyed the window. **Fix**: fixed. Closing now only hides it.
- **Problem**: Kairo is slow. **Why**: almost all the time is the AI thinking about each screenshot. **Fix**: open `~/.local/state/kairo/kairo.log` (Windows: `%LOCALAPPDATA%\Kairo\kairo.log`) and look at `model_ms` (the AI), `settle_ms` (waiting for the screen to stop moving), `look_ms` (screenshot + button list) and `took_ms` on `transcribed` lines (voice). A big `model_ms` means a slow model or a busy free server: try a faster model or a paid endpoint. A big voice `took_ms` means the speech model is too heavy for this PC: use Base, or Cloud voice.
- **Problem**: answers cover the text you were reading. **Why**: the screen had no empty part big enough. **Fix**: answers go in the biggest empty, plain area near what they are about; with no such area they sit beside the pointer. Leaving some blank space (a smaller window) gives them room.
- **Problem**: no tray icon on GNOME. **Why**: GNOME hides tray icons by default. **Fix**: install the "AppIndicator and KStatusNotifierItem Support" extension.

## Words to know

- **Tauri**: a toolkit for desktop apps with a Rust back end and a web front end.
- **WebView**: a browser engine built into the operating system that shows the app's pages.
- **Command (Tauri)**: a named Rust function the web UI is allowed to call.
- **Event (Tauri)**: a message Rust sends to the UI ("state changed").

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
