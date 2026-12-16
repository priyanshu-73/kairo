# kairo-safety

> The **grown-up who says "wait, are you sure?"** It checks every action *before* Kairo does it.

**Status:** working, and plugged into the agent loop since M2 (`PolicyGate`). It has a rule engine with tests for send/delete buttons, password fields, dangerous terminal commands, risky shortcuts and app block/allow lists. It also has a **messaging rule**: in a messaging or mail app (`message_apps`, matched against the front window's title), a click or Enter right after Kairo typed something may send it, so you are asked first. The question shows the window title, which usually names the chat. The overlay countdown that asks you arrives in **M3**. An optional AI second opinion and org-pushed policies come later (**M3**, **M8**).

## What is this?

Before every click, keypress or bit of typing, Kairo asks this crate: *is this OK?* There are three possible answers:

- **Allow**: go ahead.
- **Confirm**: pause, show you what's about to happen, and wait for your OK.
- **Block**: never do it.

## Imagine…

Imagine a kid helping in the kitchen. They can stir, pour and fetch things on their own. But before they **use the big knife** or **turn on the oven**, a grown-up says "wait, let me check". Some things, like **touching the gas valve**, are simply not allowed.

The rules are written down. They aren't decided by mood, so nobody can trick the grown-up with a clever note on the fridge. (For computers, that trick is called **prompt injection**.)

## Picture

```mermaid
flowchart LR
    AI[AI plan] --> Step[next action]
    Step --> SAFE{kairo-safety<br/>evaluate}
    SAFE -- Allow --> Do[kairo-input does it]
    SAFE -- Confirm --> Ask[overlay: countdown + Yes/No] -- yes --> Do
    Ask -- no --> Back[tell the AI 'user said no']
    SAFE -- Block --> Back
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| The action, the element under the pointer, the focused element and the app name | `Allow`, `Confirm { reason }` or `Block { reason }` |
| A `Policy` (your rules, from Settings or your organization) | Decisions based on those rules |

Examples, all covered by tests:

| Situation | Verdict |
|---|---|
| Click a button named **Send**, **Delete**, **Pay now**, **Move to Trash** | Confirm |
| Click **Sender settings**, **Formatting**, **Open** | Allow ("Sender" isn't the word "send") |
| Type anything into a **password field** | Block (or Confirm if you allowed it) |
| Type `sudo rm -rf …` | Confirm |
| Press **Enter** while a **Send** button is focused | Confirm |
| Press **Shift+Delete** (permanent delete) | Confirm |
| Anything in **KeePassXC / Bitwarden / 1Password** | Block |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/lib.rs` | `Verdict`, `Policy` (with safe defaults), `Context`, `evaluate()` (app rules first, then typing, shortcuts and clicks), and `PolicyGate`, which plugs the policy into the agent loop. |

## How to run and test it

```bash
cargo test -p kairo-safety
```

## Things that can go wrong

- **Problem**: Kairo asks "This may send what Kairo typed" when it is only searching for a contact. **Why**: in a messaging app it can't tell a search click from a send click without the accessibility tree (M5). **Fix**: say yes if the window title is right. Asking too often is safer than sending to the wrong person.

- **Problem**: Kairo asks for confirmation too often. **Why**: a word like "post" or "accept" is in `confirm_words` and appears on a harmless button. **Fix**: edit the policy in Settings. You can trust a few extra questions more than a few missing ones.
- **Problem**: a risky button wasn't caught. **Why**: no accessibility info was available (until M5), so the engine couldn't read the button's label. **Fix**: M5 adds labels. Meanwhile, keep sensitive apps on the block list.
- **Problem**: "Kairo never types into password fields". **Why**: on purpose. **Fix**: type passwords yourself, or turn on "Allow typing into password fields" (always asks first).

## Words to know

- **Policy**: the written list of rules.
- **Verdict**: the decision for one action.
- **Prompt injection**: hidden text on a web page or document that tries to give the AI orders. Rules in code can't be talked out of their decisions.
- **Allow list / block list**: "only these apps" and "never these apps".

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
