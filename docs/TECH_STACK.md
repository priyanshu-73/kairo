# Kairo's tech stack, explained simply

Every tool Kairo uses, what it is, a kid-sized comparison, and where we use it.
If you only read one page before contributing, read this one.

```mermaid
flowchart TB
    subgraph Desktop["🖥️ On your computer (open source, Apache-2.0)"]
        UI["Svelte + TypeScript<br/>what you see"]
        Tauri["Tauri<br/>the glue"]
        Rust["Rust crates<br/>the brain, eyes, hands"]
        OS["OS layers<br/>PipeWire · portals · X11 · Windows APIs · AT-SPI · UIA · keyring"]
        UI <--> Tauri <--> Rust <--> OS
    end
    subgraph AI["🤖 AI providers (your key)"]
        OAI[OpenAI]
        ANT[Anthropic]
        LOC[Local: Ollama · vLLM · LM Studio]
    end
    subgraph Cloud["☁️ Kairo Cloud (paid, Enterprise License)"]
        Axum["Rust + axum services"]
        PG[(PostgreSQL)]
        RD[(Redis)]
        RZP[Razorpay]
        Next["Next.js website"]
    end
    Rust -- HTTPS / WebSocket --> AI
    Rust -. "Cloud plan only" .-> Axum
    Axum --> PG & RD
    Axum <--> RZP
    Axum --> AI
```

## Where we are: milestones

Think of building Kairo like building a robot friend, one body part at a time.

| Milestone | Status | What it gave Kairo | Main tech that arrived |
|---|---|---|---|
| **M0** Foundation | ✅ Done | A home: the monorepo, the app shell, tray, hotkey, settings | Rust workspace, Tauri 2, Svelte 5, pnpm, GitHub Actions, OS keyring |
| **M1** Platform layer | ✅ Done | **Eyes and hands**: see the screen, move the mouse, notice *your* hands | x11rb (X11), ashpd + PipeWire (Wayland portals), enigo, XInput2, Windows hooks |
| **M2** Turn-mode agent | ✅ Done | A **brain**: look → decide → act, with batches and a budget | Anthropic computer use, OpenAI Responses, OpenAI-compatible (Qwen-VL, Ollama…), PNG encoder |
| **M3** Overlay + safety | ✅ Done | A **pointing finger**: ghost pointer, circles, notes, the "OK?" countdown, kill switch | A see-through, click-through Tauri window, shown only with a compositor |
| **M4** Voice + streaming | ✅ Done: live listening, noise reduction, local speech-to-text, speculative start, command queue, OpenAI Realtime streaming mode | **Ears and a mouth**: talk instead of type, say "stop", hear short replies | cpal, our adaptive speech detector, whisper.cpp, spd-say / Windows SAPI |
| **M5** Accessibility tree | ✅ Done on X11, Windows and Wayland (native Wayland apps: pressed by name) | **Name tags**: "click Save" instead of guessing pixels | AT-SPI over zbus, UI Automation |
| **M6** OSS release | ⏳ Started (.deb and Windows installer build; not signed) | Installers for everyone | Tauri bundler, NSIS, later Flatpak/AppImage and signing |
| **M7** Kairo Cloud | ⬜ Not started | The paid plan | axum, PostgreSQL, Redis, Razorpay |
| **M8** Team / Enterprise | ⬜ Not started | Company rules, audit log, SSO | ee/ |

---

## 1. The language of the app: Rust 🦀

**What it is:** a programming language that is very fast, like C++, but stops most memory bugs before the program even runs.

**Imagine…** a LEGO set where pieces that don't fit simply *won't click together*. You can't build something that falls apart later.

**Why we picked it:** Kairo must grab screenshots many times a second, move the mouse within milliseconds and stop instantly when you touch the mouse. It also handles API keys and sees your screen, so crashes or memory bugs could become security bugs. Rust gives us speed *and* safety.

**Where:** everything in `crates/`, `services/` and `apps/desktop/src-tauri/`.

Helpers we use with Rust:

| Library | What it does | Kid version |
|---|---|---|
| **tokio** | Runs many tasks at once (wait for the AI *while* watching the mouse) | A juggler keeping many balls in the air |
| **serde** | Turns Rust data into JSON and back | A translator between Rust and "computer letters" |
| **thiserror / anyhow** | Nice error messages | Labels on boxes that say what went wrong |
| **tracing** | Logging | The ship's logbook |
| **reqwest** | Makes web requests | A postman |
| **clap** | Reads command-line arguments | A waiter taking your order |

## 2. The desktop shell: Tauri

**What it is:** a toolkit for making desktop apps where the *look* is a web page and the *engine* is Rust.

**Imagine…** a puppet show. The puppets (web page) are what you see. The puppeteer (Rust) does the real work behind the curtain. They talk through small holes in the curtain called **commands** and **events**.

**Why we picked it:** the app is about 10 MB instead of about 150 MB with Electron, because it uses the web engine already in your OS (WebKitGTK on Linux, WebView2 on Windows). And it's Rust, like the rest of Kairo.

**Where:** `apps/desktop/src-tauri/`. Plugins: `tauri-plugin-global-shortcut` (hotkeys) and the built-in tray icon.

## 3. What you see: Svelte + TypeScript + Vite

- **TypeScript** is JavaScript with **labels on every box**, so you can't put a number where text belongs.
- **Svelte 5** turns small components into fast JavaScript. When a value changes, the screen updates by itself (`$state`, `$derived`).
- **Vite** is the **oven**: it bakes the source files into the final pages, and reloads instantly while you work.

**Where:** `apps/desktop/ui/` (jelly badge, overlay, settings).

**The overlay (M3)** is one more Tauri window: see-through, always on top, and click-through, so your clicks pass straight to the app below. It draws in SVG: the red ghost pointer, circles, boxes, arrows, labels and the countdown ring. **Imagine…** a sheet of clear plastic laid over your screen that Kairo draws on with a marker. On Linux it is only shown when a compositor is running (the program that mixes windows together), because without one a see-through window turns black.

## 4. Kairo's eyes on Linux and Windows

| Tool | What it is | Kid version | Where |
|---|---|---|---|
| **X11 + XCB + MIT-SHM** | The older Linux display system. Apps can read the screen directly. Shared memory makes it fast. | The camera is lying on the table | `kairo-capture` (M1) |
| **Wayland** | The newer Linux display system. Private by design, so apps *must ask* first. | The camera is in a locked cupboard | — |
| **xdg-desktop-portal** | The "permission desk" on Linux. Shows "Allow screen sharing?" | The receptionist who asks you first | `kairo-capture`, `kairo-input` (M1) |
| **PipeWire** | Streams screen video and audio between programs on Linux | A water pipe, but for pictures and sound | `kairo-capture` (M1) |
| **Windows.Graphics.Capture** | Windows' modern, fast screen capture API | The built-in Windows camera | `kairo-capture` (M1) |

**Libraries we use (M1):** `x11rb` (talks to X11 directly), `ashpd` (talks to the portals), `pipewire` (reads the video stream), `xcap` (Windows screenshots). Kid version: the plugs that fit each country's wall socket.

## 5. Kairo's hands

| Tool | What it is | Where |
|---|---|---|
| **XTest** (X11) | Pretend mouse and keyboard events on X11 | `kairo-input` (M1) |
| **RemoteDesktop portal + libei** (Wayland) | The permitted way to send input on Wayland | `kairo-input` (M1) |
| **SendInput** (Windows) | Windows' function for pretend input | `kairo-input` (M1) |

**Kid version:** these are the "remote-control" buttons for your mouse and keyboard. Each OS has its own remote.

**Libraries we use (M1):** `enigo` (one remote that works on X11 and Windows), the RemoteDesktop portal via `ashpd` (Wayland), XInput2 via `x11rb` and Windows low-level hooks (to notice *your* hands, so Kairo stops when you move).

## 6. Reading button labels: accessibility APIs

**AT-SPI** (Linux) and **UI Automation** (Windows) let screen readers for blind people know every button's name and position.

**Imagine…** every light switch in a dark room has a glowing name tag.

**Why:** clicking "the button named Save" is more accurate and cheaper than guessing from pixels. It also tells the safety engine when you're about to click "Send". **Where:** `kairo-a11y`. On Linux it talks to AT-SPI over D-Bus with **zbus** (a pure-Rust D-Bus library, the same one the portal code uses); on Windows it uses UI Automation through Microsoft's `windows` crate, on its own thread. On Wayland, native apps don't say *where* their buttons are, so Kairo presses them through AT-SPI's own **Action** interface ("click"), like a screen reader would.

## 7. Ears and mouth: audio

| Tool | What it is | Kid version |
|---|---|---|
| **cpal** | Records the microphone and plays sound on every OS | The microphone cable |
| **RNNoise** (via `nnnoiseless`, pure Rust) | A tiny neural network that removes fans, traffic and typing from the microphone, 10 ms at a time, before Kairo listens | Noise-cancelling headphones for Kairo's ears |
| **Adaptive speech detector** (our own, in Rust) | Learns how loud the room is, then spots when you start and stop talking | A friend who nods when you've finished your sentence |
| **whisper.cpp** (via `whisper-rs`) | Turns speech into text on your computer, no internet or API key needed | A typist who writes down what you say |
| **spd-say / espeak-ng** (Linux), **SAPI** (Windows) | The computer's built-in voice, used to read Kairo's short replies | A friend reading a note out loud |

**Where:** `kairo-audio` (M4). **Speculative start:** during a short pause (0.24 s) Kairo already starts writing down the sentence; if you keep talking, that draft is thrown away. That saves about half a second per command. **Why whisper.cpp:** many AI keys (for example a gateway that only serves one vision model) can't turn speech into text, so Kairo does it on your computer. The model is downloaded once (190 MB for Small, the default) and checked with SHA-256.

## 8. The AI brains (bring your own key)

| Provider | How Kairo talks to it | Kid version |
|---|---|---|
| **OpenAI**: computer-use tool | Send a screenshot, get back "click here, type this" | Sending a photo by post and waiting for a letter back |
| **OpenAI**: Realtime API (`tokio-tungstenite`) | One WebSocket stays open for the whole task: each step sends only the new screenshot and results, and the reply streams back. Old screenshots are deleted from the call so a long task doesn't pay for them again. | A phone call instead of letters: much faster |
| **Anthropic**: Claude computer use | Screenshot in, actions out, very accurate | A careful expert answering your letters |
| **OpenAI-compatible** (Ollama, vLLM, LM Studio, OpenRouter) | Same format as OpenAI, often on your own machine | A friend next door who speaks the same language |

**Where:** `kairo-providers`. Each provider's answer is translated into Kairo's single **action schema** (`kairo-core/src/action.rs`).

## 9. Keeping secrets: the OS keyring

**What it is:** your operating system's built-in encrypted password safe: GNOME Keyring or KWallet on Linux (through the **Secret Service** standard), Credential Manager on Windows. We use the `keyring` Rust library.

**Imagine…** the safe in a hotel room. Only you can open it.

**Where:** `kairo-keys`. API keys go *only* here, never in files or logs.

## 10. Proving what you paid for: Ed25519-signed tokens (JWT)

**What it is:** a small signed note from Kairo Cloud: "Pro plan until March". **Ed25519** is the signature method, and **JWT** is the note's format.

**Imagine…** a theme-park wristband that ride operators can check, but nobody can fake.

**Where:** `kairo-entitlements`.

## 11. Kairo Cloud (the paid part)

| Tool | What it is | Kid version | Where |
|---|---|---|---|
| **axum** | A Rust library for web servers | The shop counter where requests arrive | `services/*` |
| **PostgreSQL** | A reliable database | A giant, careful filing cabinet | users, plans, ledger, usage |
| **sqlx** | Talks to Postgres from Rust and checks SQL at compile time | A librarian who double-checks your request slip | `services/api` (M7) |
| **Redis** | A super-fast in-memory store | A sticky-note board for quick counts (rate limits) | `services/gateway` (M7) |
| **Razorpay** | Indian payment company: cards, UPI, net-banking, subscriptions | The cash register | `services/billing` |
| **HMAC-SHA256** | A keyed fingerprint used to prove a message came from Razorpay | A secret stamp on every real banknote | `services/billing/src/razorpay.rs` |
| **Next.js + React** | Framework for websites | The shop window | the website, kept outside this repo |
| **OpenTelemetry** | Standard way to send traces and metrics | A fitness tracker for servers | services (M7) |

## 12. Building, shipping and checking

| Tool | What it is | Kid version |
|---|---|---|
| **Cargo** | Rust's builder and package manager | The LEGO instruction booklet plus the bricks store |
| **pnpm** | Fast JavaScript package manager. Workspaces share one install. | A shared toy box for all the JS projects |
| **Turborepo** | Runs JS tasks across packages, skipping work that hasn't changed | A teacher who only re-marks homework that changed |
| **just** | A short list of handy commands (`just check`, `just desktop`) | Speed-dial buttons |
| **GitHub Actions** | Runs tests on Linux and Windows for every change | A robot that checks your homework every time |
| **cargo-deny** | Checks dependency licenses and known security holes | A customs officer for libraries |
| **Docker / Docker Compose** | Packs services with everything they need, and starts Postgres and Redis locally | Lunchboxes that hold the whole meal |
| **Terraform** | Describes cloud servers in files | A blueprint the builders follow |
| **Flatpak, AppImage, .deb, .rpm, MSI/NSIS** | Installer formats for Linux and Windows | Different-shaped gift boxes for different houses |

## 13. Why not something else? (short answers)

- **Why not Electron?** Much bigger downloads and higher memory use, and we'd still need native code for capture and input.
- **Why not Python?** Great for experiments, but harder to ship as a small, fast, self-contained desktop app. The real-time parts (capture, input, interrupt within 50 ms) benefit from Rust.
- **Why Razorpay?** Our first market is India: UPI, cards, net-banking and GST invoices in one place. Billing sits behind a `BillingProvider` trait, so another processor can be added for other countries.
- **Why plain rules for safety, not AI?** Rules run in microseconds and can't be "talked out of" a decision by text on a web page (prompt injection). An AI second opinion may be added, but it can only make things **stricter**.

See [GLOSSARY.md](GLOSSARY.md) for any word you don't recognise, and [ARCHITECTURE.md](ARCHITECTURE.md) for how the pieces connect.
