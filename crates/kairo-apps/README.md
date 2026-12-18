# kairo-apps

> The **app shelf**: knows which apps are installed and opens them by name, so the AI doesn't have to hunt for icons.

**Status:** Linux works (reads `.desktop` files, opens with `gio launch`). Windows is built and type-checked (Start Menu shortcuts plus built-ins) but still needs testing on Windows.

## What is this?

When you say "open Notepad", Kairo shouldn't click around hoping to find it. This crate lists the apps that are really installed and opens the right one directly. It also understands everyday names: on Ubuntu, "notepad" opens **Text Editor**, "word" opens **LibreOffice Writer**, and "cmd" opens **Terminal**.

## Imagine…

Imagine asking a friend to "grab the notepad". A new friend wanders around opening drawers (that's clicking on icons). A friend who knows your house goes straight to the shelf and knows that in this house the notepad is the blue notebook. This crate is the friend who knows your house.

## Picture

```mermaid
flowchart LR
    AI[AI: open_app "notepad"] --> Agent[kairo-core agent]
    Agent --> L[kairo-apps<br/>SystemLauncher]
    L --> R{resolve}
    R -- "exact name" --> App
    R -- "common name → role" --> App
    R -- "generic name / keywords" --> App
    App[Text Editor] --> G[gio launch / start]
    L -- "installed app names" --> Prompt[the AI's context]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| Nothing (`installed()`) | Sorted list of visible installed apps |
| A name like "notepad" (`resolve`) | The best matching installed app, or none |
| No match | Up to 6 similar app names (`suggest`), sent back to the AI |
| An app (`launch`) | The app starts, on the monitor where the pointer is |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | `App`, `installed()`, `launch()`, and `SystemLauncher`, the agent's `AppLauncher` port. |
| `src/resolve.rs` | Name matching: exact → common-name table (notepad, word, browser…) → generic name → prefix/contains → keywords. |
| `src/lib.rs` (default browser) | `default_browser` finds the browser you chose as default (`xdg-settings get default-web-browser`), so "the browser" and links open there. |
| `src/focus.rs` | If the app is already open, brings its window to the front (X11) instead of starting it again, so web apps like Teams don't pile up windows or tabs. Matches the window's class (`StartupWMClass`, or the program name), never its title; a browser web app never matches the browser itself. |
| `src/linux.rs` | Reads `.desktop` files from the XDG folders, Snap and Flatpak, honouring hidden and desktop-specific entries. Launches via `gio launch`, falling back to `gtk-launch`. |
| `src/windows.rs` | Reads Start Menu shortcuts and adds built-ins (Notepad, Calculator, Settings…). Launches with `start`. |

## How to run and test it

```bash
cargo test -p kairo-apps
cargo run -p kairo-probe -- apps              # list installed apps
cargo run -p kairo-probe -- apps notepad      # what "notepad" opens (opens nothing)
cargo run -p kairo-probe -- open notepad      # actually open it
```

## Things that can go wrong

- **Problem**: "no installed app matches". **Why**: the app isn't installed, or it has a different name. **Fix**: the error lists similar apps, and the AI usually retries with one of them. You can also check with `kairo-probe apps`.
- **Problem**: the app opens on the other monitor. **Why**: desktops open new windows where the pointer is. **Fix**: Kairo moves the pointer to its working screen (your primary monitor) before opening an app. If an app remembers its own last position, that app wins.
- **Problem**: an app you hid still appears, or a visible one is missing. **Why**: its `.desktop` file sets `NoDisplay`, `Hidden` or `OnlyShowIn`. **Fix**: that's the app's own setting; Kairo follows it like your app menu does.

## Words to know

- **`.desktop` file**: a small text file that tells Linux an app's name, icon and how to start it. Your app menu is built from these.
- **Generic name**: what kind of app it is ("Web Browser" for Firefox).
- **`gio launch`**: GNOME's command to start an app exactly like clicking it in the menu.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
