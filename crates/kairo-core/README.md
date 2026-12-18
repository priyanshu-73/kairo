# kairo-core

> The brain of Kairo. It decides *what* happens and *in what order*, but never touches your screen itself.

## What is this?

`kairo-core` is the part of Kairo that keeps everything organized. It holds:
- the list of things Kairo is allowed to do (click, type, draw a circle…);
- the rules for what Kairo is doing right now (listening, thinking, acting…);
- a money counter so Kairo never spends more than you allowed.

- **the agent loop** (`agent.rs`): look at the screen, ask the AI, check every action, act, and repeat until the task is done.

It doesn't know about Windows or Linux, and it doesn't know about any particular AI company.

## Imagine…

Imagine a **conductor in an orchestra**. The conductor can't play the violin or the drums. They hold the music sheet, point at who should play next, and stop everyone if something goes wrong.

- The **music sheet** is the *action schema*: the only notes anyone is allowed to play.
- The **players** are the other crates: the eyes (`kairo-capture`), the hands (`kairo-input`) and the AI (`kairo-providers`).
- The **conductor's rules** are the *state machine*: you can't take a bow before the song starts.
- The **ticket box** is the *budget*: when the money is gone, the concert stops.

## Picture

```mermaid
flowchart TB
    subgraph core[kairo-core]
        A[action<br/>the music sheet]
        S[session<br/>the conductor's rules]
        B[budget<br/>the ticket box]
        F[frame<br/>did the picture change?]
        G[geometry<br/>small picture ↔ real screen]
        P[ports<br/>plugs for the players]
        AG[agent<br/>the loop that runs a task]
    end
    AG --> S & B & F & G & P
    P -.implemented by.-> CAP[kairo-capture<br/>eyes]
    P -.implemented by.-> INP[kairo-input<br/>hands]
    P -.implemented by.-> A11Y[kairo-a11y<br/>button labels]
    P -.implemented by.-> PROV[kairo-providers<br/>AI brain]
    SAFE[kairo-safety] --uses--> A
    APP[apps/desktop] --drives--> S
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| Events like "user gave a command" or "AI plan ready" | The next state (or "not allowed") |
| Text such as `{"type":"click","at":{"x":10,"y":20}}` | A typed `Action` the rest of Kairo understands |
| A point in the AI's small picture | The real point on your monitor (`Scaler`) |
| Two screenshots | "Changed enough to send?" yes/no (`ChangeDetector`) |
| Token counts from the AI | Updated cost, or "budget exceeded" |
| A task, a provider and the plugs (`AgentDeps`) | Events for the UI, then `Done`, `Interrupted` or `Stopped` (`agent::run`) |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | Front door: lists the modules and re-exports `Error`/`Result`. |
| `src/agent.rs` | The agent loop. It runs model batches, scales points, asks the safety gate, waits for your OK, can be interrupted by your mouse, waits for the screen to settle, and charges the budget. Two safety nets: when the AI says "done" in the same breath as acting, it must look at the result first (a Save dialog may still be open); and if it repeats the exact same steps 3 times it is told to try another way, and after 6 times Kairo stops and says it got stuck. |
| `src/agent/tests.rs` | Runs the whole loop with fake eyes, hands, AI and human, so no screen or internet is needed. |
| `src/action.rs` | The fixed list of actions (click, type, key…), overlay drawings and the `ModelTurn` batch. |
| `src/session.rs` | The state machine: which state may follow which, plus `Session`, which remembers the current state. |
| `src/geometry.rs` | Points, rectangles, and the `Scaler` that converts the AI's small picture to real pixels and back. |
| `src/frame.rs` | A screenshot in memory (never on disk) and the `ChangeDetector` speed trick. |
| `src/space.rs` | The **empty space finder**: lays squared paper over the screenshot, marks squares with text or pictures in them as busy, and returns the biggest boxes of plain squares. The overlay writes answers there, so they never cover what you are reading. |
| `src/budget.rs` | Counts tokens and money in micro-dollars and stops at your limit. |
| `src/ports.rs` | The traits (plugs): eyes, frame encoder, hands, accessibility, safety gate, confirmer, app launcher, and AI providers (`ModelProvider` plus a per-task `ProviderSession`, started with a `TaskContext`: which computer and what's installed). |
| `src/error.rs` | One error type shared by every crate. |
| `src/platform.rs` | Detects whether we are on Windows, X11 or Wayland, by reading environment variables. |

## How to run and test it

```bash
cargo test -p kairo-core          # runs all unit tests (no screen or internet needed)
cargo doc -p kairo-core --open    # browse the API docs in your web browser
```

## Things that can go wrong

- **Problem**: "The AI kept replying without doing anything". **Why**: three replies in a row had no steps and no words (often a model that can't follow the reply format). Two replies with words but no steps simply end the task and show the words. **Fix**: say the task differently, or choose a stronger model.
- **Problem**: "Kairo got stuck doing the same thing over and over". **Why**: the AI kept repeating a step that didn't work (for example, clicking a folder in a Save dialog). **Fix**: describe the task differently, or do that step yourself. The limits are `repeat_nudge` (2) / `repeat_stop` (3) in `AgentConfig`; batches that only scroll or wait never count.

- **Problem**: `InvalidTransition` error. **Why**: something sent an event at the wrong moment, such as "plan ready" while idle. **Fix**: check the state diagram in `src/session.rs`. The bug is in the caller, not here.
- **Problem**: clicks land in the wrong place on a second monitor. **Why**: the `Scaler` was built with the wrong `origin` or `physical` size. **Fix**: build it from the `Display` the screenshot came from, using physical pixels and not "logical" scaled ones.
- **Problem**: the AI says it can't see a small change, such as a new letter typed. **Why**: `ChangeDetector` ignores very small changes on purpose. **Fix**: the agent loop always sends a fresh frame after actions run. If you need more sensitivity, lower `min_changed_fraction`.
- **Problem**: "gave up after 40 turns". **Why**: the model kept acting without finishing. **Fix**: give a clearer task, or raise `AgentConfig::max_turns`.
- **Problem**: Kairo stops as soon as it starts. **Why**: real mouse or keyboard input after the first 1.5 seconds (the grace period) means "you took over", whether Kairo is thinking or acting. **Fix**: keep your hands off while it works. Input in the grace period, and for 0.8 s after you click "Yes" on a question, is ignored.
- **Problem**: `BudgetExceeded`. **Why**: the session hit the spending cap you set. **Fix**: raise the cap in Settings, or start a new session.

## Words to know

- **Action schema**: the agreed list of actions and their exact shape.
- **State machine**: a set of states plus rules for moving between them.
- **Trait / port**: a promise like "anything plugged in here can take screenshots". Different platforms keep the promise in different ways.
- **Model space vs. screen space**: the AI sees a shrunken copy of your screen. Model space is the copy's pixels, and screen space is the real ones.
- **Token**: a small chunk of text or image the AI reads or writes. Providers charge per token.
- **open_app**: an action that opens an installed app by name through `kairo-apps`, instead of clicking around. The pointer moves to the working screen first, so the app opens there.
- **Batch**: several actions the AI sends at once. Kairo runs them without asking the AI in between.
- **Settle**: waiting until the screen stops changing before looking again.
- **Micro-USD**: one millionth of a US dollar. We count money in whole micro-USD to avoid rounding errors.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
