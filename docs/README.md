# Kairo docs: start here

Every page is written so that someone new to programming can follow it. If something is confusing, that's a bug in the docs, so please open an issue.

## Big picture

| Page | Read it when you want to… |
|---|---|
| [TECH_STACK.md](TECH_STACK.md) | know every tool we use and why, explained simply |
| [HOW_KAIRO_WORKS.md](HOW_KAIRO_WORKS.md) | follow one command from your voice to the mouse click |
| [ARCHITECTURE.md](ARCHITECTURE.md) | see the map of folders, the rules between them and the roadmap |
| [GLOSSARY.md](GLOSSARY.md) | look up a word |

## Topics

| Page | About |
|---|---|
| [SETUP_GUIDE.md](SETUP_GUIDE.md) | Install Kairo and connect your AI (NVIDIA, Anthropic, OpenAI, local), step by step |
| [PROVIDERS.md](PROVIDERS.md) | Setting up OpenAI, Anthropic, Ollama and other models |
| [SAFETY.md](SAFETY.md) | How Kairo avoids doing something you didn't want |
| [WAYLAND.md](WAYLAND.md) | Linux Wayland: permissions, hotkeys, overlay limits |
| [SELF_HOSTING.md](SELF_HOSTING.md) | Running the cloud services yourself |
| [adr/](adr/) | Why we made the big decisions (Architecture Decision Records) |

## Every module has its own page

Each folder in `crates/`, `services/`, `apps/` and `packages/`, plus `ee/`, has a `README.md` with the same eight sections: *What is this? · Imagine… · Picture · What goes in, what comes out · The main pieces · How to run and test it · Things that can go wrong · Words to know.*

The template lives at [templates/MODULE_README.md](templates/MODULE_README.md). CI checks every module has one (`scripts/check-docs.sh`).

| Module | Kid version |
|---|---|
| [kairo-core](../crates/kairo-core/README.md) | the conductor |
| [kairo-capture](../crates/kairo-capture/README.md) | the eyes |
| [kairo-input](../crates/kairo-input/README.md) | the hands (and the driving-school brake) |
| [kairo-portal](../crates/kairo-portal/README.md) | the museum's front desk (Linux permissions) |
| [kairo-apps](../crates/kairo-apps/README.md) | the friend who knows where things are kept |
| [kairo-a11y](../crates/kairo-a11y/README.md) | name tags on buttons |
| [kairo-audio](../crates/kairo-audio/README.md) | ears and mouth |
| [kairo-providers](../crates/kairo-providers/README.md) | the interpreters |
| [kairo-safety](../crates/kairo-safety/README.md) | the grown-up who says "are you sure?" |
| [kairo-keys](../crates/kairo-keys/README.md) | the locked drawer |
| [kairo-entitlements](../crates/kairo-entitlements/README.md) | the theme-park wristband |
| [kairo-telemetry](../crates/kairo-telemetry/README.md) | the diary that never writes secrets |
| [kairo-probe](../crates/kairo-probe/README.md) | the reflex hammer |
| [apps/desktop](../apps/desktop/README.md) | the puppet show |
| [landing](../landing/README.md) | the shop window (website, deployed on its own) |
| [services/api](../services/api/README.md) | the front desk |
| [services/gateway](../services/gateway/README.md) | the ticket counter |
| [services/billing](../services/billing/README.md) | the piggy bank |
| [services/worker](../services/worker/README.md) | the night-shift helper |
| [ee/](../ee/README.md) | the members' room |
