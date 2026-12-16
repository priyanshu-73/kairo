# Changelog

Every notable change goes here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- `open_app`: the AI opens installed apps by name (`kairo-apps`: Linux `.desktop` files, Windows Start Menu), with common-name mapping (notepad → Text Editor); the model is told the OS, desktop and installed apps.
- Local/compatible models are checked for vision support; text-only models are refused with a clear message.
- **The jelly badge** replaces the command bar: a small blob that floats above your apps. Drag it anywhere (it wobbles like jelly and remembers the spot); click it, or press the hotkey, to type. While Kairo works it folds back, shows what it is doing (ripple = thinking, spinning ring = acting) and lets clicks pass through. Questions pop its panel open.
- No more glowing frame around the screen while Kairo works.
- Saving files works more reliably. The AI is told where your Downloads folder is and types the full path into the Save dialog. It also has to look at the result before saying "done", so a Save dialog can't be left open.
- Kairo no longer gets stuck repeating the same click. After 3 repeats the AI is told to try another way, and after 6 Kairo stops and explains why.
- **Safer messaging.** In Teams, Slack, WhatsApp, Gmail, Outlook and other messaging apps, a click or Enter right after Kairo typed something now needs your OK. The question shows the window title (usually the chat or person's name), so you can catch a wrong recipient before anything is sent. The AI must also check that the conversation header shows the right person before typing.
- Kairo now knows the title of the window in front (X11 and Windows) and tells the AI about it.
- Dragging the badge is smooth and exact: on X11 and Windows Kairo moves the window itself to follow the real cursor, instead of leaving it to the window manager.
- **Kairo reads the buttons and labels of the window in front** (Linux X11, over AT-SPI) and gives the AI a numbered list, so it can say "click e3" instead of guessing pixels. Open menus and dialogs come first; password fields are listed but never read. Right before clicking, Kairo checks the element is still the same: if a chat list reordered, it doesn't click and looks again. The safety rules now see the real button being clicked. New setting: "Read buttons and labels on screen" (on by default; on Linux it turns on the desktop's accessibility support). Walk rules adapted from freefall (MIT).
- The badge no longer gets stuck showing the open panel squeezed inside the small blob. Opening and closing at the same moment (a click while Kairo shows its result) could reach the window and the page in different orders; now they always arrive in the same order, and the badge repairs itself if the window size and the drawing ever disagree.
- Quieter logs: the input library no longer warns on every keystroke.
- Settings save automatically; the command bar shows the active model; Kairo's windows open on the primary monitor.

### Fixed
- Moving the mouse now stops Kairo while it is thinking too (only a 1.5 s grace period after starting is ignored), and long typing stops within a few characters.
- Qwen3-VL clicks landed in the wrong place (it answers on a 0–1000 grid); local/compatible profiles now have a Coordinates setting with automatic detection.
- Actions and how each task ended are written to the system log (never typed text).
- Desktop app crashed at startup on Linux (click-through set on a never-shown window).
- Default hotkey changed to Ctrl+Alt+K (Ctrl+Alt+Space is often taken); taken shortcuts are reported in the app.

### Added (earlier)
- M1 platform layer: X11 capture (x11rb, RandR, zero-conversion GetImage; blank/asleep screens reported clearly; opt-in ScreenCast-portal mode), X11/Windows input (enigo, smooth pointer glide), XInput2 and Windows-hook watchers that ignore Kairo's own input, Wayland portal session (`kairo-portal`: RemoteDesktop + ScreenCast + PipeWire), Windows DPI awareness, `kairo-probe capture/watch/move/key`.
- M2 turn-mode agent: the agent loop in `kairo-core` (batches, adaptive settle, safety gate, confirmations, human interrupt, kill switch, budget); provider adapters for Anthropic (`computer_toolset_20260801`), OpenAI (Responses `computer` tool) and OpenAI-compatible servers; PNG frame encoder; command-bar confirmations; modifier keys on clicks, drags and scrolls.
- Landing page (`apps/web`) with animated product demo, mobile layout.
- M0 foundation: monorepo layout, Rust workspace, Tauri desktop shell, docs, CI.
