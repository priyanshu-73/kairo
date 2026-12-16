# kairo-audio

> Kairo's **ears and mouth**: hears you speak, notices when you stop, and can talk back.

**Status:** M0 ships the `AudioChunk` type and a working loudness-based speech detector (`EnergyVad`) with tests. Microphone capture (cpal), the Silero ML detector, local speech-to-text (whisper) and playback arrive in **M4**.

## What is this?

This crate handles sound. It records your microphone into memory, never to disk. It works out when you start and stop talking, and it can turn speech into text on your own computer. That's useful for AI providers that can only read text.

## Imagine…

Imagine a **walkie-talkie with a smart button**. You don't have to hold the button down. It notices when you start talking and when you've finished your sentence, even if you pause between words, and then it sends the message.

## Picture

```mermaid
flowchart LR
    Mic[🎤 microphone] --> REC[record 20 ms chunks<br/>in memory]
    REC --> VAD[speech detector<br/>EnergyVad → Silero in M4]
    VAD -- "SpeechStart / SpeechEnd" --> Session[session: Listening ➜ Planning]
    REC -- "streaming mode" --> RT[OpenAI Realtime]
    REC -- "turn mode" --> STT[local whisper ➜ text]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| Microphone samples (16 kHz, mono) | `AudioChunk`s held in memory |
| A stream of chunks | `VadEvent::SpeechStart`, `SpeechEnd` or `None` |
| *(M4)* Your speech | Text (local whisper), or audio streamed to a voice-capable model |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | `AudioChunk` (with loudness `rms()`) and `EnergyVad`, a simple talking/not-talking detector with a short "hangover" so pauses between words don't cut you off. |
| *(M4)* `src/mic.rs` | Records from your microphone with cpal. |
| *(M4)* `src/silero.rs` | A smarter speech detector using a small ML model. |
| *(M4)* `src/whisper.rs` | Offline speech-to-text (optional feature). |

## How to run and test it

```bash
cargo test -p kairo-audio
```

## Things that can go wrong

- **Problem**: Kairo cuts you off mid-sentence. **Why**: the pause was longer than `hangover_chunks` (25 × 20 ms = 0.5 s). **Fix**: raise `hangover_chunks`.
- **Problem**: background noise counts as talking. **Why**: `threshold` is too low for a noisy room. **Fix**: raise it, or use the Silero detector from M4, which tells voices from noise.
- **Problem** (M4, Linux): no microphone found. **Why**: PipeWire/PulseAudio permissions, or the Flatpak sandbox. **Fix**: allow microphone access in your system's privacy settings.

## Words to know

- **VAD (voice activity detection)**: telling speech from silence.
- **RMS**: an average loudness number.
- **Hangover**: how long to wait after the last loud sound before deciding you've stopped.
- **STT (speech-to-text)**: turning spoken words into written words.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
