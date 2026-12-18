# Kairo desktop UI

> The **puppets**: what you see and click. The jelly badge, the overlay and the Settings window, written in Svelte.

**Status:** M2. All three pages work. There is no glowing frame: the jelly badge alone shows that Kairo is working. Drawings on the overlay arrive in **M3**.

## What is this?

Three small web pages, one for each Kairo window. They run inside Tauri's WebView, not in a normal browser. They can only reach the computer by asking the Rust side, through the functions in `src/lib/ipc.ts`.

## Imagine…

Imagine the **dashboard of a car**. It shows the speed and lights (state), and it has buttons and a steering wheel (inputs). But the dashboard doesn't make the car move. It sends your wishes to the engine (the Rust side), which does the real work.

## Picture

```mermaid
flowchart LR
    subgraph pages
        CB[routes/badge<br/>Badge.svelte]
        OV[routes/overlay<br/>Overlay.svelte]
        ST[routes/settings<br/>Settings.svelte]
    end
    pages --> IPC[lib/ipc.ts<br/>typed invoke + events]
    pages --> Store[stores/session.svelte.ts]
    IPC -- invoke --> Rust[src-tauri commands]
    Rust -- session://state --> Store
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| Your typing and clicks | Calls like `api.submitCommand(text)`, `api.saveSettings(…)` |
| `session://state` events | Updated state pill, messages and the overlay frame |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `index.html`, `overlay.html`, `settings.html`, `onboarding.html` | One page per Tauri window. |
| `src/lib/ipc.ts` | TypeScript types that **mirror the Rust structs**, plus one wrapper per Rust command. |
| `src/stores/session.svelte.ts` | Shared, reactive session state and the friendly label for each state. |
| `src/routes/badge/Badge.svelte` | The **jelly badge**. Drag it anywhere: a tiny spring simulation stretches it the way it moves and wobbles it back to round. Click it to open the panel: type, press Enter. Escape closes it, ■ stops Kairo, and the **Yes/No card with a countdown** appears when Kairo asks (Enter = yes, Escape = no). While Kairo works it folds back, ripples (thinking) or spins a ring (acting), and lets clicks pass through. |
| `src/routes/overlay/Overlay.svelte` | The see-through layer: Kairo's ghost pointer, hand-drawn circles, boxes and arrows, and speech bubbles. Like a person pointing at your screen: captions go on whichever side has room, and nothing is ever drawn past the edge of its monitor. |
| `src/routes/settings/Settings.svelte` | Providers and keys, model list from "Test", shortcuts, safety lists, privacy. |
| `src/routes/onboarding/Onboarding.svelte` | **First-run setup**: pick your AI (key checked before saving), what is sent and to whom, permissions, voice, practice. |
| `src/lib/catalog.ts` | Every AI platform Kairo knows (Gemini, OpenRouter, Groq, Ollama…), with its address and where to get a key, so nobody has to look one up. |
| `src/lib/onboardingFlow.ts` | Setup's order and gates as plain rules: Skip never passes "what is sent" or Permissions, and a restart resumes where you left off. |
| `src/lib/components/LocalSpeech.svelte` | "On this PC" voice: the Whisper models to download, with progress. Used by setup and Settings. |
| `src/lib/components/CloudSpeech.svelte` | "Cloud" voice: asks your provider which speech models it has and offers only those. Used by setup and Settings. |
| `src/app.css` | Shared colours and form styles. |

## How to run and test it

```bash
pnpm --filter @kairo/desktop typecheck   # Svelte + TypeScript checks
pnpm --filter @kairo/desktop dev         # UI alone in a browser (Tauri calls will fail, which is fine for styling work)
pnpm --filter @kairo/desktop tauri dev   # the real thing
```

## Things that can go wrong

- **Problem**: a field doesn't save, or a Rust error says "missing field". **Why**: `ipc.ts` types and the Rust structs drifted apart. **Fix**: update both sides together (search for the struct name).
- **Problem**: clicks on the overlay do nothing. **Why**: correct! The overlay is click-through on purpose.

## Words to know

- **Svelte**: a UI framework that compiles components into small, fast JavaScript.
- **Rune (`$state`, `$derived`)**: Svelte 5's way to mark values that update the screen when they change.
- **IPC (inter-process communication)**: the web page and the Rust program talking to each other.

More words are in the [GLOSSARY](../../../docs/GLOSSARY.md).
