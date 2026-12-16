# Glossary

Every technical word used in Kairo's docs, in one or two plain sentences. Sorted A–Z.

| Word | Meaning |
|---|---|
| **Accessibility tree (a11y)** | A hidden list of buttons, boxes and links (with names and positions) that apps publish so screen readers can help blind people. Kairo reads it too. |
| **Action schema** | Kairo's fixed list of actions (click, type, key, scroll…) and their exact shape. Every AI's answer is translated into it. |
| **Adapter** | Code that translates one system's way of talking into another's. |
| **API** | A set of addresses that programs call to ask another program for something. |
| **API key** | A secret string that proves a request comes from your account. Treat it like a password. |
| **AT-SPI** | Linux's system for sharing the accessibility tree. |
| **Atomic save** | Writing a file to a temporary name and then renaming it, so it's never half-written. |
| **axum** | A Rust library for building web servers. |
| **Backend** | The behind-the-scenes code that does the work (for a platform, or for a website). |
| **Batch** | Several actions the AI sends in one reply. Kairo runs them in a row without asking the AI in between. |
| **Base URL** | The main web address of an API, such as `https://api.openai.com/v1`. |
| **Broadcast channel** | A radio station for messages: one sender, many listeners. |
| **Budget** | Kairo's spending cap per session, counted in micro-USD. |
| **CLA** | Contributor License Agreement. A one-time "you may ship my code" agreement for contributors. |
| **Claims** | The facts written inside a signed token (who, which plan, until when). |
| **Click-through** | A window that mouse clicks pass straight through, like glass. |
| **CLI** | Command-line interface: a program you use by typing commands. |
| **Compositor** | The part of a Linux desktop that combines windows into the final picture. It's needed for see-through windows. |
| **CSP** | Content Security Policy: rules about what a web page may load. |
| **Crate** | A Rust package. |
| **Device-code sign-in** | "Go to this website and type this code" login, used by desktop and TV apps. |
| **Display server** | The program that draws windows on Linux: X11 or Wayland. |
| **.desktop file** | A small text file that tells Linux an app's name, icon and how to start it. Kairo reads these to open apps by name. |
| **Ed25519 / EdDSA** | A modern, fast way to make digital signatures. |
| **Element** | One button, text box, link or other control from the accessibility tree. |
| **Entitlement** | What a user has paid for (their plan and features). |
| **Event (Tauri)** | A message the Rust side sends to the web UI. |
| **Frame** | One screenshot, held in memory. |
| **Global shortcut** | A key combo that works even when the app isn't focused. |
| **HMAC-SHA256** | A fingerprint of a message made with a secret key. Only someone with the secret can make one that matches. |
| **Idempotency** | Doing something twice has the same effect as doing it once. This matters for payments. |
| **Input injection** | Making the computer believe a mouse or keyboard did something. |
| **IPC** | Inter-process communication: two programs (or the web UI and Rust) talking. |
| **JWT** | JSON Web Token: a signed note made of three parts joined by dots. |
| **Keysym** | A number for a key's meaning (like "Enter" or "é"). Kairo uses keysyms to type through the Wayland portal. |
| **Keyring** | Your operating system's encrypted password store. |
| **Ledger** | An append-only list of money movements. The balance is the sum of all rows. |
| **libei** | The new Linux library for sending emulated input on Wayland. |
| **Micro-USD** | One millionth of a US dollar. Kairo counts money in whole micro-USD to avoid rounding errors. |
| **Migration** | A versioned script that creates or changes database tables. |
| **Model** | The AI itself (a specific version from a provider). |
| **Model space / screen space** | Pixels in the shrunken picture the AI sees, and pixels on your real screen. |
| **Monorepo** | One repository holding many related projects. |
| **Open core** | The core product is open source, and some business features are paid. |
| **OpenAPI** | A standard file describing every address and data shape of an API. |
| **Overlay** | Kairo's see-through, click-through window on top of everything, where it draws hints. |
| **PipeWire** | The Linux system that streams screen video and audio between programs. |
| **Policy** | The written safety rules Kairo follows. |
| **Port / trait** | A promise like "anything plugged in here can take screenshots". Different platforms keep it differently. |
| **Portal (xdg-desktop-portal)** | Linux's "permission desk" that apps must ask before using the screen, input or files. |
| **Prompt caching** | The AI provider remembers the unchanging start of a request, so repeats are faster and cheaper. |
| **Prompt injection** | Hidden text (on a web page, in a document) that tries to give the AI orders. |
| **Provider** | A company or server that runs AI models. |
| **Proxy** | A middleman that forwards requests. |
| **Rate limit** | The most requests allowed in a time window. |
| **Razorpay** | An Indian payment company: cards, UPI, net-banking, subscriptions. |
| **Reconciliation** | Comparing two records and fixing any difference. |
| **Restore token** | A saved "yes" from the portal dialog, so later sessions can skip asking. |
| **Rune** | Svelte 5's markers (`$state`, `$derived`) for values that update the screen. |
| **SAML / SSO** | Signing in with your company's account (single sign-on). |
| **Secret Service** | The Linux standard for talking to the keyring. |
| **Settle** | Waiting until the screen stops changing after Kairo acts, before taking the next look. |
| **Session** | One task from your command until it's done, stopped or failed. |
| **State machine** | A set of states plus rules for which state may follow which. |
| **STT** | Speech-to-text. |
| **Streaming mode** | One live connection where audio and screen changes flow in continuously. |
| **Refusal fallback** | If a Claude model declines a request, the API retries it on a fallback model in the same call. |
| **Toolset** | One tool entry that bundles many small tools, like Claude's computer toolset (`left_click`, `type`, `key`…). |
| **Tauri** | Toolkit for desktop apps with a Rust back end and a web front end. |
| **Telemetry** | Numbers sent back to developers to improve the app. Off in Kairo unless you opt in. |
| **Token (AI)** | A small chunk of text or image the AI reads or writes. Providers charge per token. |
| **Turn mode** | Ask-and-answer: send a screenshot, get back actions, repeat. |
| **UIPI** | Windows rule: normal apps can't control "admin" (elevated) apps. |
| **UI Automation (UIA)** | Windows' system for sharing the accessibility tree. |
| **VAD** | Voice activity detection: telling speech from silence. |
| **Verdict** | The safety engine's decision for one action: Allow, Confirm or Block. |
| **Wayland** | The newer Linux display system. Private by design, so apps must ask permission. |
| **WebSocket** | A connection that stays open so data can flow both ways continuously. |
| **WebView** | A browser engine built into the OS that shows an app's pages. |
| **Webhook** | Another service calling *our* server to say something happened (e.g. "payment received"). |
| **Workspace** | Several packages managed together (Cargo workspace, pnpm workspace). |
| **XInput2** | The X11 extension Kairo uses to notice real mouse and keyboard activity, and which device it came from. |
| **XTEST** | The X11 extension Kairo uses to send pretend input. Events from it never count as "the human took over". |
| **X11** | The older Linux display system. Apps can read the screen and send input directly. |
