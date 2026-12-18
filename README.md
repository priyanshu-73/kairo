<div align="center">

# Kairo

**Tell your computer what to do. Watch it happen.**

An open-source AI that sees your screen and uses your mouse and keyboard for you, on **Linux** and **Windows**. Bring your own API key.

[GitHub](https://github.com/priyanshu-73/kairo) · [Issues](https://github.com/priyanshu-73/kairo/issues) · [Releases](https://github.com/priyanshu-73/kairo/releases)

</div>

---

## What is Kairo? (the 10-second version)

Imagine a very fast helper sitting next to you. You say *"open my notes and turn the shopping list into a table"*. The helper looks at your screen, moves the mouse, types, and gets it done while you watch. If you grab the mouse, the helper stops right away. Before it does anything scary, like sending a message or deleting a file, it asks you first.

That helper is Kairo.

```mermaid
flowchart LR
    You((You)) -- "talk or type" --> K[Kairo]
    K -- "looks at" --> S[Your screen]
    K -- "asks" --> AI[AI model<br/>your API key]
    AI -- "plan: click here, type this" --> K
    K -- "moves mouse & types" --> S
    K -- "draws hints on top" --> S
```

## Why Kairo?

- **Runs on Linux and Windows.** That includes X11 and Wayland, so GNOME, KDE, Sway and Hyprland all work.
- **Bring your own key.** Use OpenAI, Anthropic or any OpenAI-compatible model, including local ones like Ollama or vLLM. Your keys stay in your OS keyring.
- **Fast.** Kairo sends only what changed on screen, reads the screen's accessibility tree, and runs several steps per model call.
- **Safe by default.** Moving your mouse takes control back immediately. Risky actions wait for your OK. Screen images and audio are never saved to disk.
- **Open source.** The desktop app is Apache-2.0.

> Kairo is inspired by the idea of real-time computer-use agents. It's an independent project and isn't affiliated with any AI lab.

## Status

🚧 **Early development (M0: foundation).** See the [roadmap](docs/ARCHITECTURE.md#roadmap).

## Quick start (developers)

```bash
# 0. Get the code
git clone https://github.com/priyanshu-73/kairo.git && cd kairo

# 1. Prerequisites: Rust (rustup), Node 20+, pnpm, and on Linux the WebKitGTK/PipeWire dev packages
./scripts/bootstrap.sh        # checks your machine and tells you what's missing

# 2. Run the desktop app
just desktop                  # or: pnpm desktop

# 3. Run all checks (format, lint, tests, docs)
just check
```

## Where to read next

| If you want to… | Read |
|---|---|
| Install Kairo and connect your AI, step by step | [docs/SETUP_GUIDE.md](docs/SETUP_GUIDE.md) |
| Understand every tool we use, simply explained | [docs/TECH_STACK.md](docs/TECH_STACK.md) |
| Follow one command from your voice to the mouse click | [docs/HOW_KAIRO_WORKS.md](docs/HOW_KAIRO_WORKS.md) |
| See the big map of the code | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| Look up a strange word | [docs/GLOSSARY.md](docs/GLOSSARY.md) |
| Contribute | [CONTRIBUTING.md](CONTRIBUTING.md) |

## Free vs. Cloud

| | **Kairo (free, open source)** | **Kairo Cloud (paid)** |
|---|---|---|
| Desktop app, all local features | ✅ | ✅ |
| Use your own API keys | ✅ | ✅ |
| No API key needed: we provide the models | — | ✅ |
| Sync settings and history across devices | — | ✅ |
| Team safety policies, audit log, SSO | — | Team / Enterprise |

Paid features never lock local features. The free app is the full product.

## License

- Everything **outside** `services/` and `ee/` is licensed under **[Apache-2.0](LICENSE)**.
- `services/` and `ee/` are under the source-available **[Kairo Enterprise License](ee/LICENSE)**.
- The name and logo are covered by the [trademark policy](TRADEMARK.md).
