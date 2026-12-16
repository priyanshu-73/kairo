# kairo-keys

> A **locked drawer** for your API keys, built into your operating system.

**Status:** working in M0.

## What is this?

API keys are like passwords for AI services, and they cost real money if someone steals them. This crate stores them in your **operating system's keyring**: GNOME Keyring or KWallet on Linux, Credential Manager on Windows. They never go in a plain text file.

## Imagine…

Imagine you have a **house key**. You wouldn't tape it to the front door (a text file). You'd keep it in a **safe** that only opens for you (the keyring). And when someone asks to see it, you only show the last few teeth ("…a1b2"), never the whole key.

## Picture

```mermaid
flowchart LR
    Settings[Settings window] -- "paste key" --> K[kairo-keys]
    K -- "store" --> Ring[(OS keyring<br/>Secret Service / Credential Manager)]
    Providers[kairo-providers] -- "get key for profile" --> K
    K -- "ApiKey (prints as ***)" --> Providers
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| A profile id and an `ApiKey` | Saved in the keyring under service `dev.kairo.desktop` |
| A profile id | `Some(ApiKey)` or `None` |
| An `ApiKey` | `hint()` → `"…a1b2"` for display. `Debug` prints `ApiKey(***)`. |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | `ApiKey` (a secret that hides itself when printed), `KeyStore` (set/get/delete) and `KeyError`. |

## How to run and test it

```bash
cargo test -p kairo-keys
```

## Things that can go wrong

- **Problem** (Linux): "the system keyring is not available". **Why**: no Secret Service is running. This is common on minimal window managers or over SSH. **Fix**: install and start `gnome-keyring` (or KWallet), and make sure it unlocks at login.
- **Problem**: a key "disappears" after reinstalling. **Why**: the keyring entry was removed with your user profile. **Fix**: paste it again in Settings.

## Words to know

- **API key**: a secret string that proves to an AI provider that requests come from your account.
- **Keyring**: your operating system's encrypted password store.
- **Secret Service**: the Linux standard for talking to the keyring.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
