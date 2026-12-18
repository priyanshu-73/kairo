# kairo-a11y

> Reads the **labels on buttons**, so Kairo knows "that's the Save button" without guessing from pixels.

**Status:** **Linux X11: working.** Kairo reads the window in front over AT-SPI and gives the AI a numbered list (`e3: list item "Asha"`). Right before a `click_element`, it checks that e3 is still Asha; if the list changed, it doesn't click and the AI looks again. It also knows **the title of the window in front** (X11 and Windows). **Wayland: working.** Apps under XWayland report real positions, as on X11. Native Wayland apps only know positions inside their own window, so their buttons are listed by name without a position, and `click_element` presses them through AT-SPI's Action interface ("click"/"press", or focus for a text field) after the same "is it still that button?" check. The window title comes from the AT-SPI window name. **Windows:** UI Automation reads the whole foreground window in one call, on its own thread, with the same rules (compiled and clippy-checked for Windows; not yet run on a real Windows PC). You can turn the list off in Settings ("Read buttons and labels on screen").

## What is this?

Apps quietly publish a list of their buttons, text boxes and links, with names and positions. This list exists for screen readers that help blind people use computers. It's called the **accessibility tree** ("a11y" for short: a, then 11 letters, then y). Kairo reads it to click things more accurately and to tell the safety engine what's under the pointer.

## Imagine…

Imagine walking into a dark room and feeling around for the light switch. That's using **pixels only**. Now imagine every switch has a **glowing name tag**: "Light", "Fan", "Alarm". You'd go straight to the right one. The accessibility tree is those name tags.

## Picture

```mermaid
flowchart LR
    Apps[Your apps] -- "publish buttons & labels" --> OS[AT-SPI (Linux) / UI Automation (Windows)]
    OS --> A11Y[kairo-a11y]
    A11Y -- "[e12] button \"Save\" (100,40 80x24)" --> Prompt[model prompt]
    A11Y -- "what's under the pointer?" --> Safety[kairo-safety]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| "What's on screen?" | A list of up to 150 `Element`s from the window in front: id, role (e.g. "list item (selected)"), name, rectangle in physical pixels, enabled, focused, sensitive (password). Open menus and dialogs come first. |
| "Where is e3 now?" (`locate`) | Its current rectangle if it's still the same element, or an error if it changed or closed |
| A list of elements plus a point | The smallest element under that point (`element_at`) |
| A list of elements | Compact text for the AI: one line per element (`to_prompt`) |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | `tree_with()` picks the backend; reads the window title (X11, Windows); remembers the last list so `locate` can check an element again. |
| `src/walk.rs` | The rules: find the active window, walk it breadth-first with many calls at once, skip hidden parts, never look inside password fields, stop after 2,500 objects or 1.2 seconds, number what's left. Tested with a fake bus. |
| `src/atspi.rs` | Linux only: asks the real accessibility bus over D-Bus (zbus). Tells the desktop an assistive technology is running so Chrome, Electron and GTK 4 apps publish their buttons. Presses elements by id (`Action.DoAction`, else `Component.GrabFocus`). |
| `src/uia.rs` | The Windows rules (pure, tested on any OS): control types → roles, skip off-screen parts and password insides, controls first, number them. |
| `src/win.rs` | Windows only: the UI Automation thread. Reads the foreground window with one cache request, and re-reads one element live before a click. |

The walk rules are adapted from [freefall](https://github.com/walidboulanouar/freefall) (MIT License, Copyright (c) 2026 Freefall contributors).

## How to run and test it

```bash
cargo test -p kairo-a11y
cargo run -p kairo-probe -- a11y      # print the window title and the element list, with timing
```

## Things that can go wrong

- **Problem** (Linux): the list is empty or misses an app. **Why**: the app started before accessibility was turned on (Chrome and Electron apps check once, at start), or it doesn't publish a tree (some games). **Fix**: restart that app after Kairo has run once. Kairo falls back to pixels automatically.
- **Problem**: "Element e3 was not clicked: it changed". **Why**: the screen changed between the screenshot and the click (a new message moved a chat to the top). That's the check working. The AI looks again and picks again.
- **Problem**: rectangles are off by 2× on a HiDPI screen. **Why**: the toolkit reports logical pixels. Kairo compares the window's width from X11 with the toolkit's and scales; if an app reports odd sizes, send `kairo-probe a11y` output.
- **Note**: on GNOME, turning accessibility on is saved as the "toolkit-accessibility" setting and stays on after Kairo quits. To turn it off: `gsettings set org.gnome.desktop.interface toolkit-accessibility false`.
- **Problem**: Kairo clicks a big panel instead of a small button. **Why**: two elements overlapped. **Fix**: `element_at` already prefers the *smallest* one. If it still happens, the app reports wrong sizes, so report it with `kairo-probe a11y` output.

## Words to know

- **Accessibility tree (a11y)**: the hidden list of UI elements apps publish for assistive tools.
- **AT-SPI**: the Linux system for sharing that list (over D-Bus).
- **UI Automation (UIA)**: the Windows version.
- **Element**: one button, box, link or other control.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
