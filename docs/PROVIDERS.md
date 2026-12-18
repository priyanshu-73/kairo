# Setting up an AI provider

Kairo doesn't come with an AI. You connect one you already have, with **your own key**. Pick it in setup (or **Settings → AI provider → Add an AI platform**), paste your key, and Kairo checks it with the platform before saving it. Then it lists the models you can use.

**Any platform works.** Anthropic and OpenAI have their own connection. Every other platform below speaks OpenAI's format, so Kairo fills in its address for you:

| Platform | Address Kairo uses | Key from |
|---|---|---|
| Google Gemini | `https://generativelanguage.googleapis.com/v1beta/openai` | aistudio.google.com/apikey |
| OpenRouter | `https://openrouter.ai/api/v1` | openrouter.ai/keys |
| Groq | `https://api.groq.com/openai/v1` | console.groq.com/keys |
| xAI Grok | `https://api.x.ai/v1` | console.x.ai |
| Mistral | `https://api.mistral.ai/v1` | console.mistral.ai |
| DeepSeek (text only: can't see the screen) | `https://api.deepseek.com/v1` | platform.deepseek.com |
| Together AI | `https://api.together.xyz/v1` | api.together.ai |
| Fireworks | `https://api.fireworks.ai/inference/v1` | fireworks.ai |
| Ollama · LM Studio · vLLM (on your computer) | `localhost:11434` · `:1234` · `:8000` | no key |
| Anything else | "Other server": type its address | depends |

Pick a model that can **see images** (Kairo warns you if it can't). Gemini and Qwen3-VL point on a 0–1000 grid, and Kairo switches to it by itself.

| Provider | Best for | Needs a key? | Modes |
|---|---|---|---|
| **Anthropic** (Claude with computer use, default model **Claude Opus 5.5**) | Accuracy on tricky apps | Yes | Turn by turn |
| **OpenAI** (computer use / Realtime) | Voice and live streaming | Yes | Turn by turn, Live streaming (M4) |
| **Local / OpenAI-compatible** (Ollama, vLLM, LM Studio, OpenRouter…) | Privacy, no cost per token | Usually not for local servers | Turn by turn |
| **Kairo Cloud** (M7) | No key needed, just sign in | No (sign-in) | Both |

## Tips

- **Pick the model from the list** after clicking Test, because model names change often.
- **The model must be able to see images.** Kairo works from screenshots. Text-only models such as `qwen2.5:7b-instruct` are refused with a clear message. Good choices: `qwen2.5vl:7b`, `gemma3:12b` and `llama3.2-vision` on Ollama, or Qwen3-VL on a server.
- **Local servers:** Ollama is `http://localhost:11434/v1`. A LiteLLM or other gateway is usually `http://<host>:4000/v1`, with the gateway's key.
- **Check which model is running:** the badge's panel shows it ("Using Qwen3-VL-32B-Instruct · 10.10.110.24"). Settings save automatically.
- **Spending limit:** each profile has a per-session limit in US dollars. Kairo stops when it's reached.
- **Image size:** smaller screenshots are faster and cheaper, but too small hurts accuracy. 1280×800 is a good default.

## What Kairo turns on for you

- **Anthropic:** prompt caching, plus the server-side **refusal fallback** (if Claude declines, a fallback model continues in the same call) and short progress notes. Both extras are only sent to models that accept them. Older Claude 4.x models aren't supported, because they need an earlier computer-use tool version.
- **OpenAI:** turns are chained with `previous_response_id`, which means OpenAI keeps the responses (its default storage). If a step is flagged by OpenAI's own safety checks, Kairo asks you before continuing.
- **Local:** Kairo keeps only the newest screenshot in the conversation, to save memory and tokens.
- **Google Gemini:** the model list hides Live-only models (such as `gemini-4-live`), which only work over Google's real-time WebSocket API and refuse normal requests. Gemini has no `/audio/transcriptions`, so cloud voice sends your recording to its chat endpoint as audio and asks for the words back. Pick `gemini-3.5-transcribe` or `gemini-transcribe-1` under Voice.

## Privacy

Screenshots and audio go **only** to the provider you selected, and are never saved by Kairo. Read your provider's own data policy as well.
