# How Kairo works: one command, start to finish

Let's follow one request all the way through:

> **"Open my notes and make the shopping list bold."**

```mermaid
sequenceDiagram
    autonumber
    actor You
    participant Bar as Jelly badge
    participant Core as kairo-core<br/>(session + agent loop)
    participant Eyes as kairo-capture
    participant Labels as kairo-a11y
    participant AI as AI provider
    participant Safe as kairo-safety
    participant Hands as kairo-input
    participant Ov as Overlay

    You->>Bar: press Ctrl+Alt+K, type or say the request
    Bar->>Core: submit_command
    Core->>Eyes: take a screenshot
    Core->>Labels: which buttons are on screen?
    Core->>AI: request + small screenshot + button list
    AI-->>Core: plan: click "Notes", wait, select text, press Ctrl+B
    loop each step
        Core->>Safe: is this OK?
        Safe-->>Core: Allow
        Core->>Ov: show where Kairo is about to click
        Core->>Hands: click / type / press
    end
    Core->>Eyes: look again: did it work?
    Core->>AI: here's the new screen
    AI-->>Core: finished ✔
    Core->>Bar: Done
```

## Step by step, in plain words

**1. You ask.** Click the little jelly badge (or press the hotkey), then type (or, from M4, just talk). The badge sends your words to the Rust side.

**2. Kairo looks.** It takes a picture of your screen (`kairo-capture`) and, at the same time, reads the names of the buttons in the window in front (`kairo-a11y`), numbering them: e1, e2, e3… The picture is **shrunk** to a size the AI handles well, which makes it faster and cheaper. It stays **in memory only**.

**3. Kairo asks the AI.** It sends your request, the small picture and the button list to the provider you chose with **your** API key (`kairo-providers`).

**4. The AI makes a plan.** It answers with several steps at once ("click here, wait, select that, press Ctrl+B"). The provider adapter translates its answer into Kairo's own small list of actions. Positions in the small picture are converted back to real screen pixels.

**5. Every step is checked.** If the AI said "click e3", Kairo first checks that e3 is still the same thing (say, the chat with Asha); if the screen changed, it doesn't click and looks again. Then `kairo-safety` decides **Allow**, **Confirm** or **Block**. Clicking "Send" or "Delete" pauses and shows a countdown on the overlay: you say yes or no.

**6. Kairo acts.** `kairo-input` moves the mouse and types. The badge spins a ring, so you always know Kairo is in control. Clicks pass through it, so it never gets in the way.

**7. You can grab the wheel anytime.** Move your mouse or press the kill switch, and Kairo stops **immediately**. Your hands always win.

**8. Kairo checks its work.** It looks again. If the screen changed, it sends the new picture. If not, it saves time and money by not sending one. The loop repeats until the AI says "finished", you stop it, or the spending limit is reached.

## The speed tricks (why Kairo feels fast)

| Trick | Kid version | Where |
|---|---|---|
| Only send a picture when the screen **really changed** | Don't send your friend the same photo twice | `kairo-core/src/frame.rs` (`ChangeDetector`) |
| **Shrink** pictures before sending | A thumbnail is quicker to post than a poster | `kairo-core/src/geometry.rs` (`Scaler`) |
| Send **button names** with the picture | Name tags instead of feeling around in the dark | `kairo-a11y` |
| Run **several steps** per AI answer | Get the whole shopping list at once, not one item per phone call | `ModelTurn.steps` |
| **Start while you're still talking** (M4) | A helper who starts fetching the bread while you're still listing the milk | `kairo-audio` + streaming mode |
| **Live streaming** with OpenAI Realtime (M4) | A phone call instead of letters | `kairo-providers` |
| **Prompt caching** | The AI remembers the rulebook instead of re-reading it every time | provider adapters (M2) |

## Where things are **not** stored

- Screenshots and audio: **never** written to disk or logs. They go only to the AI provider you chose.
- API keys: only in your OS keyring.
- Settings: `settings.json`, which holds no secrets.
