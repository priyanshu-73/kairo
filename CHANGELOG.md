# Changelog

Every notable change goes here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

Nothing yet.

## [0.1.2] - 2026-12-22

Notes for users: [docs/releases/v0.1.2.md](docs/releases/v0.1.2.md).

- **Hold-to-talk is live.** Kairo starts each sentence as soon as you pause, while you still hold the shortcut, and keeps working after you let go. When you let go it listens 0.3 s more, sends what's left, and turns the microphone off. A quick tap still opens the panel.
- **Speak to change the running task.** A sentence spoken while Kairo works no longer waits in line: Kairo stops the task and starts again with your new words added ("open YouTube" … "search for cats"). Saying "stop" still stops everything.
- **Pauses are noticed.** One noisy moment in a pause (a breath, a click) used to make the pause count from zero, so a long command never ended until you let go. The voice now has to come back for about 60 ms to restart it.
- **Other voices are ignored while you hold.** A video or a person nearby used to become commands ("It was a"). While you hold the shortcut, later sentences that are a single word or much quieter than your usual voice (18 dB) are now skipped. Your first sentence is always taken.
- **The shortcut doesn't stop Kairo.** Pressing Alt+Space during a task counted as you taking over. Keys now wait 0.3 s before they count, in case they are the talk shortcut; the mouse still stops Kairo at once. The log says which one stopped it.
- **Only answers on screen.** The AI is asked for the answer alone ("1.2M views"), and replies that talk about the command instead ("this is not an actionable task") are hidden. No more "I didn't catch that" for noise after a command went through.
- **No number on the badge.** The count of waiting commands is only in the badge's tooltip now.
- **Websites are opened like a person would.** When the AI opens a site ("youtube.com"), Kairo opens your default browser, presses Ctrl+L, types the address and presses Enter. The AI is told never to click the dock or taskbar to open things.
- **The AI knows where the pointer is.** Screenshots don't show the mouse pointer, so each turn says where it is, in the AI's own coordinates. On Wayland apps can't read it, so it's left out there.
- **The pointer doesn't jump to the middle.** Before opening an app the pointer was moved to the middle of the screen. It now stays where it is when it is already on the screen Kairo works on.
- **Another JSON slip forgiven.** A step closed one brace too early (`[{"type":"click","at":{…}},"button":"left"]`), seen from Qwen3-VL, is now repaired instead of thrown away.

## [0.1.1] - 2026-12-20

Notes for users: [docs/releases/v0.1.1.md](docs/releases/v0.1.1.md).

- **Forgives the AI's JSON slips.** A reply with a quote inside a text that isn't escaped, a trailing comma, a line break inside a text, `"finished": "true"`, or a single step not in a list used to be thrown away whole; three of those ended the task ("The AI kept replying without doing anything"). Kairo now repairs these and does the steps. The log names the kind of slip (syntax, data) and where, never the reply itself.

- **No more silent waits for a busy AI.** Replies from hosted AI services now stream in. If not even the start of a reply arrives within 35 s, the request is stuck in the service's queue (free tiers do this; one task once waited 42 s for nothing), so Kairo asks again, and after a second try says the service is busy instead of waiting up to 5 minutes. A reply that has started is never cut off, so models that think for a long time still finish. Servers on your computer or network (Ollama, LM Studio, a GPU box) still get all the time they need.

- **Catches loops that change their order.** The stuck check now treats the same keys or clicks with waits, an Escape or a few extra steps mixed in as the same try (a model once cycled Super+Up/Right/Down/Left in new orders for 1.5 minutes). The AI is also told the window shortcuts (Super+Shift+Left/Right moves a window to the other monitor) and to stop after two failed tries.
- **Faster key presses.** A wait the AI adds after a plain key (arrows, Tab, Super+Left) or after typing is cut to 0.3 s; after a click, Enter or a Ctrl/Alt shortcut it stays at most 1 s.
- **No question for the address bar.** Text typed after Ctrl+L (or Alt+D, F6, Ctrl+K, Ctrl+F, Ctrl+E) is a web address or a search, so Enter doesn't ask "are you sure?".
- **Safer arrow keys.** Up/Down after typing only means "picking a suggestion" for short text (under 20 letters); Enter after a longer message still asks.
- **Much less work while idle on Wayland.** Kairo copied every screen frame it was sent (about 8 MB each at 1080p, up to 30 times a second) even when nothing was asking for one. It now keeps the newest frame where it is and copies it only when it actually needs a screenshot.
- **No more clicks in the wrong place.** A point outside every screen used to land on the first screen. Kairo now refuses it, unless it is only 1 or 2 pixels off the edge, and the AI can try again.
- **A stop command for Wayland.** `kairo-desktop --stop` stops Kairo like the kill switch. Bind it to a shortcut on desktops that don't give apps global shortcuts, such as GNOME.
- **Only models that can chat are offered.** "Find models" used to list embedding, safety-filter and other models that can't hold a conversation (NVIDIA lists many). They are now hidden.
- **Clearer model errors.** A model the server doesn't offer is named in the message ("pick another model"), instead of "check the base URL". When the AI service itself has trouble, Kairo says it's on the service's side.
- **The model list closes after you pick.** The model picker in Setup and Settings is now a dropdown.
- **Clearer voice logs.** When nothing usable was heard, the log says how loud it was and why speech was dropped (numbers only, never words).
- **A clear message for models that can't see.** A text-only model (such as a coding model) used to fail with the server's own wording ("multimodal processing is not enabled"). Kairo now says the model can't see images and names ones that can.
- **Moving the mouse stops Kairo on Wayland** (GNOME and KDE), as it already did on X11 and Windows. The screen-sharing portal now reports where the pointer is; a pointer somewhere Kairo didn't put it means you moved it. Kairo draws the pointer into its screenshots itself, and pointer moves start from where the pointer really is. Typing still doesn't stop Kairo on Wayland.
- **Hold-to-talk on Wayland.** Kairo asks the desktop for its shortcuts through the GlobalShortcuts portal (KDE, Hyprland, GNOME 48+), which reports releases too. The desktop shows a dialog the first time.
- **No overlapping screens with mixed scaling.** On Wayland, a 2x laptop next to a 1x monitor could make the two screens overlap in Kairo's coordinates, so a click meant for one landed on the other. Screens now never overlap.
- **Sway and Hyprland get the screen at least.** Their portals can't control mouse and keyboard, and Kairo used to fail to open there at all. It now shares the screen only and says why it can't click or type.
- **Docs:** stopping Kairo on Wayland, shortcuts per desktop, and which desktops support what ([docs/WAYLAND.md](docs/WAYLAND.md)).

## [0.1.0] - 2026-12-18

First public release. Notes for users: [docs/releases/v0.1.0.md](docs/releases/v0.1.0.md).

- **Safer: passwords stay off limits within a step.** When the AI clicked a password field and typed in the same step, Kairo still checked the field that had the keyboard before the click. It now follows the focus, and looks again when it isn't sure.
- **Safer: a line break can't send a chat message unasked.** A typed line break presses Enter. In chat and mail apps that now asks first, like Enter itself.
- **A short hiccup no longer ends a task.** When the AI service is briefly busy or unavailable, Kairo tries twice more before it stops.
- **Kairo always opens.** A shortcut it couldn't read, or a damaged settings file, used to stop it from starting. Bad shortcuts are now refused when you type them, and a damaged file is kept as `settings.json.broken` while setup starts again.
- **New shortcuts work right away**, without a restart.
- **A microphone that sends no sound** (some webcams) is named, and on Windows Kairo uses another one the next time.
- **The badge can't be closed by accident** (Alt+F4). Before, Kairo kept running with nothing to click.
- **Faster voice:** Kairo leaves some processor threads free, which is quicker on busy laptops.
- `kairo-desktop --toggle` opens or closes the panel, for GNOME on Wayland, where apps can't have global shortcuts (see docs/WAYLAND.md).
- Removed the "Share anonymous speed metrics" switch: it never did anything, and Kairo has no telemetry.
- **Fixed: Kairo closed by itself right after starting (seen on Windows).** The v0.1.0 speech engine was built for the build server's processor (AVX-512), so on PCs without AVX-512 the app crashed when it loaded the local speech model. Releases are now built for any processor with AVX2 (most PCs since about 2013-2015).
- **Fixed on Windows: the badge and the overlay didn't react to tasks.** Their pages could start before Kairo was ready and then never heard about tasks. So the type-in panel stayed open (Kairo could even type into it), and the thinking ripple, the working ring and the voice glow never showed. Windows are now created after the app's state, and the panel folds before a task starts.
- **Fixed on Windows: voice took a minute or more to understand a short command.** The speech engine was built without compiler optimizations.
- **Kairo now says what went wrong.** A failed task (for example, the AI service is down) shows the reason in the badge's panel instead of only in the log, and Kairo tells you at startup if voice is on but its speech model is missing or can't be loaded. If you hold the shortcut or press the microphone while "Talk to Kairo" is off, it says so.
- **Voice listens for English and Hindi by default** (Settings → Voice), on Linux and Windows, instead of guessing among about 100 languages. An empty setting from an older version now means this too; type `auto` for any language.
- Releases now have two installers: `.exe` for Windows and `.deb` for Ubuntu, Debian and similar. The `.msi`, `.rpm` and AppImage are no longer built.
- The badge and its panel take less room: the window is only as tall as what it shows, so it no longer blocks clicks on empty space around it.
- The landing page (`apps/web`) is no longer part of this repository. It is a separate project with its own copy of the design tokens, so it can be deployed on its own.
- Release builds for Linux now run on Ubuntu 24.04: the PipeWire library needs libpipewire 0.3.65+, which Ubuntu 22.04 doesn't have. The Linux package needs Ubuntu 24.04+ or Debian 13+.

- Setup: a **How to set up** guide for the chosen AI, with a button that opens its key page (only known key pages can be opened).
- Setup: **NVIDIA** is a built-in platform (`https://integrate.api.nvidia.com/v1`, key from build.nvidia.com/settings/api-keys) with the tested model `qwen/qwen4-35b-a3b` filled in and offered as "Recommended".
- Setup: the **Local (Ollama)** and **Local / OpenAI-compatible** cards are back on the first screen, and the server address is shown for every OpenAI-compatible platform.
- Settings: a **Get a key** link and the recommended model for each platform.
- Docs: `docs/SETUP_GUIDE.md`, the step-by-step setup guide.

### Changed
- Default open shortcut is now Alt+Space. On GNOME, Alt+Space opens the window menu, so free it first (see apps/desktop/README.md).

### Added
- **Commands line up (voice and typing).** Keep talking while Kairo works: each new command waits its turn and starts as soon as the current task ends, in the order you said them. The blob shows how many are waiting. "Stop" stops the task and forgets the waiting ones; taking over the mouse does too. You can also type the next command while Kairo works.
- **Noise reduction.** The microphone goes through RNNoise (a small neural network, pure Rust, on your computer) that removes fans, traffic and typing before Kairo listens, so sentences end on time in a noisy room. The microphone is also filtered properly when brought down to 16 kHz, so high hiss no longer folds back into speech. On by default; Settings → Voice.
- **Faster voice (speculative start).** During a short pause Kairo already starts writing down what you said; if you go on talking, that draft is dropped. About half a second quicker per command.
- **Live streaming mode (OpenAI Realtime, M4).** An OpenAI profile in "Live streaming" mode keeps one WebSocket open for the whole task: each step sends only the new screenshot and results, old screenshots are deleted from the call, and the reply streams back. "Test" checks the connection.
- **Wayland accessibility (M5).** The button list now works on Wayland too. Apps under XWayland report positions as on X11. Native Wayland apps don't say where things are, so Kairo lists their buttons by name and presses them through the accessibility system itself (no mouse move), after checking it is still the same button. The window title comes from the same place.

- **Answers in empty space.** Kairo looks for empty, plain parts of the screen (blank page, empty editor, plain background) in each screenshot and writes its answers there, next to what they are about, instead of on top of your work. Answers and their explanations are shown whole (no more cut-off at 280 letters) and stay long enough to read (up to 45 s); circles stay with the answer that explains them. Captions pick the emptiest side of what they point at. Questions are answered with a short explanation and finish in one turn.
- **Fewer false starts.** The speech detector now also asks RNNoise "is this a voice?": loud sounds that aren't one (typing, a door, a cough) no longer start a sentence, and they no longer raise the bar for speech.
- **Long text is pasted, not typed.** Text of 40 letters or more goes in through the clipboard (Ctrl+V) and your clipboard is put back right after (copied text only; a copied picture is lost). An email now takes a moment instead of ~12 s, and it lands whole, so the AI no longer types it twice. Terminals still get typed text. The AI is also told to write directly in the right app (no drafting in Text Editor first) and never to retype text that is already there.
- **Answer "are you sure?" by voice.** With voice on, you can answer the question in the badge by saying "yes" or "no" (also "go ahead", "don't", "haan", "nahi"). Anything else gets "Say yes or no." These questions wait at least 20 s. Far-away voices can't answer for you. The buttons still work.
- **Remembers the last 30 minutes.** Each new task comes with a short list of what you asked in the last 30 minutes, how it ended and what Kairo said, so follow-ups work: "send the same to Priya", "reply to him too", "open that file again". Up to 12 tasks, each cut to 300 letters. Kept in memory only (never saved to disk, gone when Kairo quits); it goes to the AI with the next task, as the task itself does. Settings → Memory turns it off. Tasks that were stopped or failed are marked "NOT finished", and "continue" / "go on" / "carry on" picks up the latest one from where it stopped (it once answered "done" instead).
- **Uses your default browser.** Kairo reads your default web browser (on Linux from `xdg-settings`) and tells the AI to use it for web pages and links; "open the browser" opens it too. It used to pick whichever browser came to mind (Brave, when Chrome is the default).
- **No more extra windows and tabs.** "Open Teams" when Teams is already open now switches to its window instead of starting it again (web apps installed from the browser opened one more window or tab every time). It matches the window by the app's class, never by its title, and a browser web app never matches the browser itself. X11 for now; on Wayland it still launches.
- **Search for a model.** Setup and Settings now have a search box over the model list: type any part of the name ("qwen vl", "sonnet", "90b"), every word must match, and Enter picks the first match (or uses what you typed, for a model the server doesn't list).
- **Voice download in setup, up front.** When no voice model is on the computer yet, setup (and Settings) show "No voice model on this computer yet" with a one-click "Download Small (recommended)"; you can carry on with setup while it downloads.
- **Catches going round in circles.** The stuck check now counts every repeat within a task, not only back-to-back ones. A cycle like "search for the person, click a result, search again" (it once ran for two minutes in Teams) gets a nudge to try another way (Down then Enter to pick a result) the second time round and stops the third time.
- **Faster steps.** The AI used to add 2-5 s waits after almost every click (about 22 s of a 50 s email task). A wait at the end of a step is now skipped, since Kairo already waits for the screen to settle, and waits between steps are capped at 1 s (3 s when it is only waiting for a page). "Are you sure?" questions and their answers are now in the log (the action and how long you took, never typed text). The language filter only applies to Live listening: with hold to talk it's always you.
- **Hold to talk is the default.** Hold Alt+Space while you speak and let go when done; only you are heard, so people talking nearby never start a task. Existing setups switch to it once; choose Live again in Settings → Voice to keep listening hands-free (best in a quiet room). Same choice as freefall, which only opens the microphone while you hold its talk key.
- **Quiet while working.** Kairo no longer shows the AI's notes while it works, and doesn't read anything aloud. When a task ends it shows words only if they help: the answer to a question you asked, or why it couldn't do the task. The AI is told not to describe the screen, list options or ask what you meant. The "Speak replies" setting is gone.
- **Less reacting to the room.** Speech in a language you didn't choose in Settings → Voice (e.g. Russian when you set "en, hi") is ignored. And when what Kairo heard doesn't sound like a request to it (chatter, half a sentence, words to someone else), the AI now does nothing and shows nothing, instead of answering it in a bubble. Picking a person from a suggestion list (Down, then Enter) no longer asks "are you sure?", and Ctrl+Enter is only used once the whole email is written. Clicking the same place and typing the same text again with a different last key now counts as being stuck too.
- **Fewer "are you sure?" questions.** In chat and mail apps Kairo used to ask before any click that followed typing, even clicking a search result after typing a name. Now it asks when something may really be sent: Enter or Ctrl+Enter after typing, a button named Send, Delete, Pay and so on, or (when it can't read button names) a click right after a real message of 20+ letters. The AI is told to send with the keyboard, so sending always gets the question.
- **No more endless "thinking".** If the AI replies twice without doing anything, Kairo shows what it said (usually an answer or a question for you) and ends the task. If it says nothing at all three times, Kairo stops and tells you. It once asked the AI 34 times in a row, for almost two minutes. A reply with one step Kairo can't read no longer loses the rest: the good steps still run, and the AI is told which one was skipped. Bad replies are now noted in the log (counts only).
- **Stops sooner when stuck.** If the AI does exactly the same thing 3 times in a row, Kairo stops and tells you (it used to allow 6, and once pressed Alt+Tab over and over). Scrolling and waiting don't count. The AI is also told to switch apps with "open app" instead of Alt+Tab, which only flips between the last two windows.
- **Ignores far-away voices.** Live listening learns how loud your voice is from the commands it takes (and hold-to-talk) and ignores speech more than 12 dB quieter, about four times further away: people across the room, a video, a call on speaker. It starts after three commands and is remembered (`voice_level.json` next to the settings). On by default (Settings → Voice).
- **A log with timings.** `~/.local/state/kairo/kairo.log` (Windows: `%LOCALAPPDATA%\Kairo\kairo.log`) shows how long each part of a task took (model reply, screenshot, settling, transcription), so "why is it slow?" has an answer. Numbers only: never screen contents, typed text or keys. The previous run's log is kept as `kairo.log.1`.

### Fixed
- **Much faster with open "thinking" models.** Qwen 3/4, Nemotron and GLM think out loud before every answer unless told not to; Kairo now turns that off for them (servers that refuse the setting get the request again without it). Thinking that a server puts inside the answer is skipped, so its braces no longer confuse the reply reader.
- **Smaller screenshots.** A screenshot whose PNG would be over 300 KB (photos, videos, busy pages) is sent as a JPEG instead, several times smaller, so it uploads faster on every turn. Plain screens stay crisp PNGs.
- A question answered with circles no longer costs an extra screenshot and model turn "to check": nothing on the screen changed.
- **Ghost pointer.** It moves together with the real mouse (it used to trail behind it), shows a small ripple where it acts, stays on screen with "thinking" dots while Kairo waits for the AI (it used to vanish), and is drawn in the right place on the first move after the overlay appears on multi-monitor and scaled screens.
- What live listening heard is shown in the blob's note only, no longer as a quote bubble over your work. The panel no longer opens after a task that worked (answers are on the screen); the blob can't be dragged by Kairo's own mouse during a task; the "unknown prices" note shows once per model.
- In voice mode the typing panel no longer pops open after every task; the reply is spoken and the blob flashes instead. A voice error is shown in the blob's note without opening the panel.

- **Any AI platform.** Setup and Settings list Google Gemini, OpenRouter, Groq, xAI, Mistral, DeepSeek, Together, Fireworks, Ollama, LM Studio and vLLM with their addresses filled in, plus "Other server" for anything else that speaks OpenAI's format. Gemini models point on a 0–1000 grid, which Kairo now uses for them automatically.
- **First-run setup**, after freefall's: AI → What is sent → Permissions → Voice → optional practice. Keys are checked with the provider before they are saved. Nothing is sent to any company until you agree to it by name, and a new company (another provider, Cloud voice) asks again. Voice offers **On this PC** or **Cloud**. Cloud lists only the speech models your provider actually has, so it never asks for one it doesn't serve. "Run setup again" is in the tray and in Settings.
- **Live voice (M4).** Tap the shortcut once and just talk: Kairo listens sentence after sentence, like a person sitting next to you. Say "stop" (or "cancel", "ruko", "bas") to stop the running task; saying something new while it works queues it (see "Commands line up"). Tap again, or say "stop listening", to end. Hold-to-talk is still there (Settings → Voice). Kairo stops listening by itself after 3 minutes of quiet. Design follows freefall (MIT).
- **Speech-to-text on your computer.** whisper.cpp (Base 60 MB, Small 190 MB, Turbo 574 MB) is downloaded once in Settings → Voice and checked with SHA-256, so voice works with any key, even one that only serves a vision model. A cloud speech service (OpenAI or compatible) is still an option. Whisper's invented words ("[BLANK_AUDIO]", "Thank you.") are thrown away.
- **Kairo talks back.** Short answers are read out loud (Linux `spd-say`/`espeak-ng`, Windows built-in voice); the microphone is ignored while it speaks. Turn off with "Speak replies".
- **Overlay (M3).** A see-through layer over the screen shows a red ghost pointer where Kairo is about to act, circles, boxes, arrows and labels, short message bubbles, and a countdown ring while it waits for your OK. Clicks go straight through it. It is only shown when the desktop has a compositor, so the screen never goes black.
- `open_app`: the AI opens installed apps by name (`kairo-apps`: Linux `.desktop` files, Windows Start Menu), with common-name mapping (notepad → Text Editor); the model is told the OS, desktop and installed apps.
- Local/compatible models are checked for vision support; text-only models are refused with a clear message.
- **The jelly badge** replaces the command bar: a small blob that floats above your apps. Drag it anywhere (it wobbles like jelly and remembers the spot); click it, or press the hotkey, to type. While Kairo works it folds back, shows what it is doing (ripple = thinking, spinning ring = acting) and lets clicks pass through. Questions pop its panel open.
- No more glowing frame around the screen while Kairo works.
- Saving files works more reliably. The AI is told where your Downloads folder is and types the full path into the Save dialog. It also has to look at the result before saying "done", so a Save dialog can't be left open.
- Kairo no longer gets stuck repeating the same click. After 3 repeats the AI is told to try another way, and after 6 Kairo stops and explains why.
- **Safer messaging.** In Teams, Slack, WhatsApp, Gmail, Outlook and other messaging apps, a click or Enter right after Kairo typed something now needs your OK. The question shows the window title (usually the chat or person's name), so you can catch a wrong recipient before anything is sent. The AI must also check that the conversation header shows the right person before typing.
- Kairo now knows the title of the window in front (X11 and Windows) and tells the AI about it.
- Dragging the badge is smooth and exact: on X11 and Windows Kairo moves the window itself to follow the real cursor, instead of leaving it to the window manager.
- **Kairo reads the buttons and labels of the window in front** (Linux X11 over AT-SPI, Windows over UI Automation) and gives the AI a numbered list, so it can say "click e3" instead of guessing pixels. Open menus and dialogs come first; password fields are listed but never read. Right before clicking, Kairo checks the element is still the same: if a chat list reordered, it doesn't click and looks again. The safety rules now see the real button being clicked. New setting: "Read buttons and labels on screen" (on by default; on Linux it turns on the desktop's accessibility support). Walk rules adapted from freefall (MIT).
- The badge no longer gets stuck showing the open panel squeezed inside the small blob. Opening and closing at the same moment (a click while Kairo shows its result) could reach the window and the page in different orders; now they always arrive in the same order, and the badge repairs itself if the window size and the drawing ever disagree.
- Quieter logs: the input library no longer warns on every keystroke.
- Settings save automatically; the command bar shows the active model; Kairo's windows open on the primary monitor.

### Fixed
- **Pointing things out on screen now looks and lands right.** Captions and bubbles could hang off the screen edge, and a bad box from the AI was drawn as given. Now every drawing stays on the monitor it belongs to. Captions sit on whichever side of the target has room, and bubbles flip to the other side of the pointer near an edge. The AI can name an element (`e12`) to circle, and Kairo draws around its real bounds. A box that roughly matches a button snaps to it. Circles are one loose hand-drawn loop, drawn in like a pen stroke.
- Live voice went quiet once a task started. Kairo read every step's note aloud and ignores the microphone while it talks, so it was deaf all task long. Now it reads only the final answer, and keeps hearing you while it works (say something new to change course, or "stop"). An Escape press while Kairo works, which may be Kairo's own key, no longer ends listening.
- The Settings gear worked only once: closing Settings destroyed its window. Closing now hides it.
- **Voice is much faster.** Turning speech into text took 10-13 s with the Turbo model; now ~2 s (Small: ~0.6 s). Whisper is told how long the speech really is instead of reading a 30 s window, keeps its working memory between sentences, and can't get stuck repeating itself. Kairo also decides you've finished a sentence after 0.7 s of quiet instead of 1 s. Small is the new default model. A language setting such as "en, hi" now means "detect" instead of being passed to Whisper as-is.
- Sending a message in Teams asked for your OK several times. Typing a name into a search box and picking the result counted as "may send what Kairo typed". Now only text typed into a message box asks, once, before it is sent. Search boxes are recognised by their label, never by where they are, so a real message is never let through unasked.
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
