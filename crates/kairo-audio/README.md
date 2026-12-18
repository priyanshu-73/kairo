# kairo-audio

> Kairo's **ears and mouth**: hears you speak, notices when you stop, writes down what you said, and can talk back.

**Status:** M4. Microphone capture, a speech detector that adjusts to your room, live listening, on-computer speech-to-text (whisper.cpp) and spoken replies all work on Linux and Windows.

## What is this?

This crate handles sound. It records your microphone into memory, never to disk. It works out when you start and stop talking. It turns each sentence into text on your own computer, so voice works with any AI provider, even one that can only read text.

## Imagine…

Imagine a **friend who sits next to you and listens**. You don't press anything. Each time you finish a sentence, the friend writes it down and passes the note on. If you say "stop", they stop what's going on. When Kairo talks back, the friend covers their ears, so Kairo doesn't hear itself.

## Picture

```mermaid
flowchart LR
    Mic[🎤 microphone] --> MIC[mic.rs<br/>any rate → 48 kHz mono]
    MIC --> DN[denoise.rs<br/>RNNoise removes fans and typing<br/>→ 16 kHz]
    DN --> VAD[AdaptiveVad<br/>learns the room's noise]
    VAD --> L[listen.rs<br/>cut into sentences]
    L --> STT[stt.rs<br/>whisper.cpp on this computer]
    STT --> CLEAN[clean_transcript<br/>drop noise like BLANK_AUDIO]
    CLEAN -- "stop / cancel / ruko" --> STOP[stop the task]
    CLEAN -- "anything else" --> TASK[new task for the AI]
    Reply[AI reply] --> SPK[speech.rs<br/>spd-say or Windows voice]
    SPK -. "while speaking, ignore the mic" .-> L
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| Your microphone (any rate, any channel count) | 16 kHz mono chunks of 20 ms, in memory, with background noise removed |
| Chunks | "talking" or "quiet" (`AdaptiveVad`) |
| A stream of chunks | One sentence at a time (`Utterance`) |
| A sentence of sound | Text (`LocalStt`), or a WAV for a cloud speech service (`wav::encode`) |
| The AI's short reply | Spoken out loud (`speech::speak`) |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | Shared numbers (16 kHz, 20 ms chunks), `EnergyVad`, and `AdaptiveVad`, which listens to the room for 0.1 s first so a fan or hum doesn't count as talking. |
| `src/mic.rs` | Opens the default microphone with cpal on its own thread and hands out tidy 16 kHz mono chunks. |
| `src/resample.rs` | Brings any microphone rate (44.1 kHz, 96 kHz…) to 48 kHz. |
| `src/denoise.rs` | Noise reduction: RNNoise (pure Rust `nnnoiseless`) cleans 10 ms at a time at 48 kHz, then a low-pass filter and 3:1 thinning give 16 kHz without hiss folding back in. RNNoise also scores each frame "is this a voice?" (0–1); the score rides along with every chunk and the speech detector needs it, so typing or a door never starts a sentence. `Mic::open_with(false)` skips the network. |
| `src/listen.rs` | Decides when a sentence has ended: on key release (hold to talk), after a pause (one sentence), or forever, sentence after sentence (live). `pause_chunks` lets live listening start writing a sentence down early, during a pause (speculative start). |
| `src/stt.rs` | Speech-to-text with whisper.cpp on your computer; the list of downloadable models with their checksums; cleaning up whisper's made-up words; recognising "stop" words and spoken "yes" / "no" answers; ignoring speech in languages you didn't choose; dropping sentences whisper was only guessing at (low word confidence). |
| `src/wav.rs` | Wraps sound in a WAV file in memory, for cloud speech services. |
| `src/speech.rs` | Reads replies out loud (`spd-say`/`espeak-ng` on Linux, the built-in voice on Windows) and says whether it is still talking. |

### Speech models

Models are downloaded once from Hugging Face (a fixed revision), and checked with SHA-256 before use.

| Id | Size | Good for |
|---|---|---|
| `base` | 60 MB | Fastest (~0.2 s a sentence), but gets names wrong |
| `small` | 190 MB | Quick (~0.6 s) and accurate: the default |
| `turbo` | 574 MB | Most accurate, ~2 s a sentence on a laptop CPU |

Times are for a 4.6 s sentence on an Intel i7-13620H. Whisper normally reads a fixed 30 s window, however short you spoke. Kairo tells it how long the speech really is (`audio_ctx`), which makes it 4-6x faster with the same words. Flash attention is left off: combined with a short window it made whisper repeat itself.

The `local-stt` feature (on by default) builds whisper.cpp. That needs **cmake** and a C++ compiler. Turn it off with `--no-default-features` if you only use a cloud speech service.

## How to run and test it

```bash
cargo test -p kairo-audio
```

## Things that can go wrong

- **Problem**: nothing is heard. **Why**: the wrong default microphone, or the app isn't allowed to use it. **Fix**: pick the microphone in your system sound settings, or allow microphone access in your privacy settings.
- **Problem**: Kairo cuts you off mid-sentence. **Why**: you paused for more than 0.7 seconds. **Fix**: keep talking, or raise the hangover in `listen.rs`.
- **Problem**: your voice sounds thin or cut off. **Why**: noise reduction can be too eager with a very quiet microphone. **Fix**: raise the microphone level, or turn off "Reduce background noise" in Settings → Voice.
- **Problem**: noise starts a task. **Why**: the room got much louder after listening began. **Fix**: stop and start listening again so it re-learns the room.
- **Problem**: whisper writes "Thank you." when nobody spoke. **Why**: whisper invents common phrases from silence. **Fix**: `clean_transcript` throws these away; add new ones to its list.
- **Problem**: the build fails in `whisper-rs-sys`. **Why**: cmake or a C++ compiler is missing. **Fix**: install `cmake` and `build-essential`, or build without `local-stt`.

## Credits

The live listening design (cut speech into sentences, throw away whisper's noise tags, a whole-sentence "stop" word, and ignoring the microphone while Kairo speaks) follows [freefall](https://github.com/walidboulanouar/freefall) (MIT License, Copyright (c) 2026 Freefall contributors).

## Words to know

- **VAD (voice activity detection)**: telling speech from silence.
- **Noise floor**: how loud the room is when nobody talks.
- **Hangover**: how long to wait after the last loud sound before deciding you've stopped.
- **STT (speech-to-text)**: turning spoken words into written words.
- **whisper.cpp**: a free speech-to-text program that runs on your own computer.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
