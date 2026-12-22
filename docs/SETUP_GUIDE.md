# Setting up Kairo

Kairo needs two things before it can help you: an **AI** to plan each step, and
permission to **see, hear and act** on your computer. Setup walks you through
both the first time Kairo starts. This page tells you the same steps, so you can
follow along or come back later.

> **Imagine…** Kairo is a helper with hands and eyes but no brain of its own.
> In step 1 you lend it a brain (an AI). The key is the brain's front-door key:
> it stays in your computer's keyring, never in a file.

## 1. Install

| System | File | How |
|---|---|---|
| Ubuntu 24.04+ / Debian 13 | `Kairo_<version>_amd64.deb` | `sudo apt install ./Kairo_*.deb` |
| Windows 10 / 11 | `Kairo_<version>_x64-setup.exe` | Double-click it |

Download the files from the project's GitHub **Releases** page. Then start
**Kairo** from your app menu.

Windows may show a warning because Kairo isn't signed with a certificate yet:
[what it means and what to do](../README.md#windows-shows-a-warning).

## 2. Pick your AI (the "AI" step)

Choose a card. The setup screen shows a short **How to set up** guide for
the card you picked, plus a button that opens the right page for a key.

### NVIDIA (free key, the model Kairo is tested with)

1. Open **<https://build.nvidia.com/settings/api-keys>** and sign in (a free
   NVIDIA account is enough).
2. Press **Generate API Key** and copy it. It starts with `nvapi-`.
3. In Kairo, pick the **NVIDIA** card. The server address is filled in for you:
   `https://integrate.api.nvidia.com/v1`
4. Paste the key and press **Check and save**.
5. Pick the model. Use the recommended **`qwen/qwen4-35b-a3b`**: it is the one
   Kairo is built and tested with. Press **Use it** if another model is chosen.

### Another cloud AI

| Card | Where to get a key | Tip |
|---|---|---|
| Anthropic | console.anthropic.com/settings/keys | Claude with computer use: best results |
| OpenAI | platform.openai.com/api-keys | Also gives Cloud voice (speech to text) |
| Google Gemini | aistudio.google.com/apikey | Free tier available |
| More… (OpenRouter, Groq, xAI, Mistral, Together, Fireworks) | shown on screen | Pick from the **More platforms** list |

The steps are the same: open the key page, create a key, paste it, press
**Check and save**, then **Find models** and pick a model that can **see
images** (vision). Kairo warns you if the model you chose can't see the screen.

### On this computer (no key, nothing leaves your PC)

- **Local (Ollama):** install Ollama from <https://ollama.com/download>, run
  `ollama pull qwen2.5vl`, keep the address `http://localhost:11434/v1`, then
  press **Find models**. It needs a strong graphics card to be quick.
- **Local / OpenAI-compatible:** any server that speaks the OpenAI format: LM
  Studio, vLLM, a company gateway, or a cloud not listed. Type its address
  (ending in `/v1`), paste a key if it needs one, and pick a model.

## 3. What is sent, and to whom

Kairo shows exactly which companies would receive your screen pictures and
words. Nothing leaves your computer until you press **I understand**. Local
choices send nothing.

## 4. Permissions

Allow Kairo to **see the screen**, **move the mouse and type**, **hear you**
and **read buttons and labels**. On Wayland your desktop asks once in its own
window. Kairo stops the moment you touch the mouse.

## 5. Voice (optional)

- **Hold to talk** (recommended): hold the shortcut while you speak. Kairo starts
  as soon as you pause; you can let go and it keeps working.
- **Speech to text on this PC** (recommended): press **Download Small** once.
  Your voice never leaves the computer.
- Kairo listens for **English and Hindi** (`en, hi`). If you speak something
  else, change it. One language (`en`) is quickest; `auto` means any language.

## 6. Try it

Practice on the built-in pretend app, then press **Done**. Open Kairo with its
shortcut and say or type what you want, for example *"open my email and reply
to Asha saying I'll be late"*. Kairo asks before anything risky, such as
sending or deleting.

## Changing things later

Open **Settings** (the gear on the Kairo badge). Every platform there has a
**Get a key** link and shows its recommended model.

## Things that can go wrong

| You see | Do this |
|---|---|
| "The key was refused" | Make a new key on the key page and paste it again |
| "This model can't see images" | Pick a vision model (for NVIDIA: `qwen/qwen4-35b-a3b`) |
| Find models shows nothing (local) | Start Ollama or your server, check the address ends in `/v1` |
| The key page doesn't open | Copy the address from the guide into your browser yourself |
