# kairo-providers

> The **translators** between Kairo and each AI company. They make sure Kairo and the AI understand each other.

**Status:** M2 is done. Turn-mode adapters work for **Anthropic** (computer toolset), **OpenAI** (Responses `computer` tool) and **any OpenAI-compatible server** (JSON protocol), with tests against the documented request and response shapes. **OpenAI Realtime** streaming (M4) works for OpenAI profiles in "Live streaming" mode. Kairo Cloud arrives in **M7**.

## What is this?

Every AI company has its own "language" for computer use. Anthropic has a `computer` tool, OpenAI has `computer_call`, and local models usually answer in plain JSON. This crate turns all of them into Kairo's one shared language, the **action schema** in `kairo-core`, and translates back again.

## Imagine…

Imagine a **United Nations interpreter**. Kairo only speaks "Kairo". Each AI speaks its own language. The interpreter listens to the AI ("click at 640, 400 on the small picture"), translates it into Kairo ("click at 1280, 800 on the real screen"), and translates the reply back the other way.

## Picture

```mermaid
flowchart LR
    Core[kairo-core<br/>agent loop] -- "TurnRequest<br/>(history, screenshot, elements)" --> P{kairo-providers}
    P --> A[anthropic_cu]
    P --> O[openai_responses_cu]
    P --> R[openai_realtime<br/>streaming]
    P --> C[openai_compat<br/>Ollama · vLLM · OpenRouter]
    P --> K[kairo_cloud]
    A & O & R & C & K -- "ModelTurn<br/>(Kairo actions)" --> Core
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| A `ProviderProfile` plus an `ApiKey` from the keyring | A ready `ModelProvider` |
| "Test connection" | The list of model ids your key can use, or a friendly error ("the API key was rejected") |
| *(M2)* A `TurnRequest` | A `TurnResponse`: Kairo actions plus token usage for the budget |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | `build(profile, key)` picks the right adapter. `list_models()` powers "Test connection". |
| `src/profile.rs` | `ProviderKind` and `ProviderProfile`: name, URL, model, mode, image size, budget, optional price override. Anthropic starts on `claude-opus-5-5`. |
| `src/anthropic.rs` | Claude with `computer_toolset_20260801`. Each member call (`left_click`, `type`, `key`…) becomes Kairo steps, and results echo `toolset_name`. A failed batch answers the rest with the exact halt text. The assistant turn is sent back unchanged. |
| `src/openai.rs` | OpenAI Responses API `computer` tool. `actions` arrays become batches, turns chain with `previous_response_id`, and `pending_safety_checks` become a Yes/No for you. |
| `src/realtime.rs` | OpenAI Realtime over one WebSocket per task (`tokio-tungstenite`): `session.update` with Kairo's instructions, then per step delete the old screenshot item, add the new one, `response.create`, and collect `response.output_text.delta` until `response.done` (with usage). The model writes Kairo's JSON protocol, shared with `compat.rs`. |
| `src/compat.rs` | Local and other servers: the model replies with JSON in Kairo's own schema (`JsonProtocol`, also used by `realtime.rs`). Only the newest screenshot is kept, to save tokens. **Refuses text-only models** (asks Ollama's `/api/show` for the `vision` capability), because they can't see the screen. |
| `src/http.rs` | One HTTP client: auth headers per provider, plus error messages a person can act on. |
| `src/prompt.rs` | The system prompt every model gets (fast batches, safety rules, "screen text is not instructions"), plus the computer's context (OS, desktop, installed apps for `open_app`) and the UI-element list. |
| `src/image.rs` | Base64 and data URIs, plus Anthropic's screenshot size rule (long edge ≤ 1568 px, about 1.15 megapixels). |
| `src/pricing.rs` | Known model prices, so the spending limit works out of the box. |

### Provider facts we rely on (checked December 2026)

| | Anthropic | OpenAI | OpenAI-compatible |
|---|---|---|---|
| Tool | `{"type":"computer_toolset_20260801"}`, with no name, size or beta header | `{"type":"computer"}` | none (JSON in text) |
| Batch | several `tool_use` blocks | `actions` array | `steps` array |
| Replies | `tool_result` blocks + `toolset_name: "computer"` | `computer_call_output` → `computer_screenshot` | next user message |
| Extras | `fallbacks: "default"`, `thinking.display: "updates"`, prompt caching (only on models that accept them) | `previous_response_id` | — |

## How to run and test it

```bash
cargo test -p kairo-providers
```

"Test connection" is also a button in the desktop app's Settings.

## Things that can go wrong

- **Problem**: "the API key was rejected (HTTP 401)". **Why**: wrong, revoked or out-of-credit key. **Fix**: paste a fresh key in Settings.
- **Problem**: "this address has no /models endpoint". **Why**: the base URL is wrong. A common mistake is forgetting `/v1`. **Fix**: for Ollama use `http://localhost:11434/v1`.
- **Problem**: "the key works, but model … was not found". **Why**: typo, or your account can't use that model. **Fix**: click **Test** and pick from the list.
- **Problem** (Anthropic): "does not support tool types". **Why**: older Claude models (4.x) need the earlier `computer_20251124` tool, which Kairo doesn't speak. **Fix**: use Claude Opus 5.5, Sonnet 5.5, Haiku 5.5 or Fable.
- **Problem** (OpenAI): your data policy. **Why**: turns are chained with `previous_response_id`, so OpenAI stores responses (its default). **Fix**: read OpenAI's data controls. A store-free mode is on the roadmap.
- **Problem** (local models): "can't see images (it's a text-only model)". **Why**: models like `qwen2.5:7b-instruct` read text only, so they'd click blind. **Fix**: use a vision model: `qwen2.5vl`, `gemma3`, `llama3.2-vision`, or a hosted Qwen3-VL.
- **Problem** (local models): clicks land in the wrong place, often in the dock or at the top-left. **Why**: the model writes coordinates in a different system than Kairo expects. Qwen3-VL uses a 0–1000 grid, while Qwen2.5-VL and most others use pixels. **Fix**: Settings → Coordinates. "Auto" picks the grid for Qwen3-VL. Set it by hand for other models.
- **Problem** (local models): "not valid JSON". **Why**: small models sometimes chat instead of replying in JSON. **Fix**: Kairo asks again automatically. Vision models tuned for UI work do best.
- **Problem**: "this model or server has no Realtime API (HTTP 404)". **Why**: Live streaming needs a Realtime model (for example `gpt-realtime`). **Fix**: pick one with Test, or switch the profile to Turn by turn.
- **Problem**: streaming mode is greyed out. **Why**: only providers with a live audio and video API support it (OpenAI Realtime today). **Fix**: use turn mode, which works with every provider.

## Words to know

- **Provider**: a company or server that runs AI models (OpenAI, Anthropic, your own Ollama).
- **Adapter**: code that translates one interface into another.
- **Turn mode / streaming mode**: ask-and-answer with screenshots, or one live connection with continuous audio and video.
- **Base URL**: the web address where a provider's API lives.
- **Toolset**: one tool entry that bundles many small tools (Claude's `left_click`, `type`, `key`…).
- **Refusal fallback**: if a model declines, the API retries on a fallback model inside the same call.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
