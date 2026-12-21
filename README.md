<div align="center">

# Kairo

**Tell your computer what to do. Watch it happen.**

An open-source AI that sees your screen and uses your mouse and keyboard for you, on **Linux** and **Windows**. Bring your own API key.

[![License: Apache-2.0](https://img.shields.io/github/license/priyanshu-73/kairo)](LICENSE)
[![Latest release](https://img.shields.io/github/v/release/priyanshu-73/kairo)](https://github.com/priyanshu-73/kairo/releases/latest)
[![CI](https://github.com/priyanshu-73/kairo/actions/workflows/ci.yml/badge.svg?branch=development)](https://github.com/priyanshu-73/kairo/actions/workflows/ci.yml?query=branch%3Adevelopment)
[![LinkedIn](https://img.shields.io/badge/LinkedIn-follow-0A66C2?logo=linkedin&logoColor=white)](https://lnkd.in/p/dDrBrHfs)
<!-- Discord: replace SERVER_ID and INVITE, then uncomment.
[![Discord](https://img.shields.io/discord/SERVER_ID?label=Discord&logo=discord)](https://discord.gg/INVITE)
-->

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

- **Runs on Linux and Windows.** On Linux that includes X11 and Wayland (some features are [limited on Wayland](docs/WAYLAND.md)).
- **Bring your own key.** Use OpenAI, Anthropic or any OpenAI-compatible model, including local ones like Ollama or vLLM. Your keys stay in your OS keyring.
- **Fast.** Kairo sends only what changed on screen, reads the screen's accessibility tree, and runs several steps per model call.
- **Safe by default.** Moving your mouse takes control back immediately. Risky actions wait for your OK. Screen images and audio are never saved to disk.
- **Open source.** The desktop app is Apache-2.0.

> Kairo is inspired by the idea of real-time computer-use agents. It's an independent project and isn't affiliated with any AI lab.

## Download and install

Get Kairo from the **[Releases page](https://github.com/priyanshu-73/kairo/releases)** and pick the file for your system:

| Your system | Download the file ending in | How to install |
|---|---|---|
| **Windows 10 / 11** (64-bit) | **`_x64-setup.exe`** | Double-click it ([Windows may show a warning](#windows-shows-a-warning)) |
| **Ubuntu 24.04+, Debian 13, Linux Mint 22, Pop!_OS 24.04** | **`_amd64.deb`** | `sudo apt install ./Kairo_*_amd64.deb` |

**Not sure?** On Windows take the `.exe`; on Ubuntu take the `.deb`. You don't need the "Source code" files. There's no ready-made installer for other Linux systems (Fedora, openSUSE, Arch) yet, but you can [build Kairo yourself](#quick-start-developers). Next, follow the [setup guide](docs/SETUP_GUIDE.md) to connect your AI.

### Windows shows a warning

Windows may say **"Windows protected your PC"** or **"Unknown publisher"** when you open the installer. This is expected: Kairo doesn't have a **code-signing certificate** yet. A certificate tells Windows who made an app. Without one, Windows warns about new apps it doesn't recognise. The message doesn't mean that a virus was found.

To install, press **More info → Run anyway**.

**If there is no "Run anyway" button,** your PC probably has **Smart App Control** turned on. It can block unsigned apps completely, including Kairo's uninstaller. Please don't turn off your protection just for Kairo: wait for the signed version.

You don't have to take our word for it:

- **Read the code.** The desktop app is open source, and [this workflow](.github/workflows/release-desktop.yml) builds the installers on GitHub's servers.
- **Check your download.** Run `Get-FileHash .\Kairo_*_x64-setup.exe` in PowerShell and compare the result with the SHA-256 shown next to the file on the Releases page.
- **Know what it sends.** Kairo has no telemetry. Your screen goes only to the AI you choose, after you agree, and your API keys stay in your computer's keyring.

Only download Kairo from the Releases page above. If your antivirus names a specific threat, don't run the file: [tell us](https://github.com/priyanshu-73/kairo/issues). We plan to sign the Windows installer in a future release.

## Status

**Early release (v0.1).** Kairo does real tasks on Linux and Windows today, but expect rough edges: see the [known issues](docs/releases/v0.1.0.md#known-issues). macOS is planned. See the [roadmap](docs/ARCHITECTURE.md#roadmap).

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
