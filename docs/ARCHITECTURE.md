# Architecture

## The map

```mermaid
flowchart TB
    subgraph apps
        desktop[apps/desktop<br/>Tauri: src-tauri + ui]
    end
    web[website<br/>Next.js static site<br/>kept outside this repo]
    subgraph crates["crates/ (Apache-2.0)"]
        core[kairo-core<br/>actions · session · ports · budget]
        capture[kairo-capture]
        input[kairo-input]
        a11y[kairo-a11y]
        audio[kairo-audio]
        providers[kairo-providers]
        safety[kairo-safety]
        keys[kairo-keys]
        portal[kairo-portal<br/>Linux permission desk]
        ent[kairo-entitlements]
        tel[kairo-telemetry]
        probe[kairo-probe]
    end
    subgraph services["services/ (Enterprise License)"]
        api[api]
        gateway[gateway]
        billing[billing · Razorpay]
        worker[worker]
    end
    desktop --> core & safety & keys & providers & tel
    capture & input & a11y & audio & providers & safety --> core
    capture & input --> portal
    providers --> keys
    probe --> capture & input & a11y
    api --> ent
    web --> api
    providers -. "Kairo Cloud" .-> gateway
    billing --> api
```

## The rules between folders

1. **`kairo-core` has no OS code and no network code.** It defines the action schema, the session state machine and the **ports** (traits): `ScreenSource`, `InputSink`, `HumanInputWatcher`, `A11yTree`, `ModelProvider`. Everything else plugs into it. That's why it's fully unit-testable.
2. **Platform code lives only in platform crates**, behind `cfg(target_os = …)`, and the backend is chosen at runtime from `DisplayServer::detect()`.
3. **Provider specifics live only in `kairo-providers`.** The executor, safety engine and overlay see the normalized action schema only.
4. **Every action passes the safety gate before `kairo-input`.** `kairo-core::agent` calls `SafetyGate::check` (implemented by `kairo-safety::PolicyGate`) for every action. There's no other path.
5. **Secrets only in `kairo-keys`.** Frames and audio are never serialized to disk (`Frame` has no `Serialize` impl, and its `Debug` skips pixels).
6. **License boundary:** `services/` and `ee/` may depend on Apache crates. Apache crates **must not** depend on `services/` or `ee/`.
7. **Every module has a kid-friendly README** (enforced by `scripts/check-docs.sh`).

## Coordinates

All points inside Kairo are **physical pixels in the virtual desktop** (all monitors glued together, top-left = 0,0). Provider adapters convert to and from the shrunken **model space** with `Scaler`, right at the edge.

## Session lifecycle

See the diagram in [`crates/kairo-core/src/session.rs`](../crates/kairo-core/src/session.rs). Key guarantees:
- human input interrupts every active state;
- the kill switch works from **any** state;
- a denied confirmation goes back to the AI (Planning) with a note, so it can choose another approach.

## Roadmap

| Milestone | What ships |
|---|---|
| **M0 Foundation** ✅ | Monorepo, licenses, CI, docs system, core types + state machine, safety rules, keyring, entitlement tokens, Razorpay signature checks, Tauri shell (tray, hotkeys, command bar, overlay frame, Settings + Test connection) |
| **M1 Platform layer** ✅ | X11: own x11rb capture (RandR, zero-conversion GetImage, blank-screen detection, opt-in portal mode), enigo input with smooth glide, XInput2 watcher that ignores Kairo's own input. Tested on Xvfb and live on a dual-monitor GNOME laptop (capture, glide, click, and a watcher that separates XTEST from the physical mouse). Wayland: `kairo-portal` (RemoteDesktop + ScreenCast + PipeWire). Windows: xcap + enigo + low-level hooks + DPI awareness. Wayland and Windows still need runtime testing on those systems. |
| **M2 Turn-mode agent** ✅ | Agent loop (batches, adaptive settle, safety gate, confirmations, interrupts, budget). Adapters: Anthropic `computer_toolset_20260801`, OpenAI Responses `computer`, OpenAI-compatible JSON. PNG frame encoder. Desktop wiring. |
| **M3 Overlay + safety UX** | Annotations, ghost pointer, confirm countdown, interrupt-on-mouse, live hotkey changes, layer-shell overlay. |
| **M4 Voice + streaming** | Mic, VAD, local whisper, OpenAI Realtime streaming mode, speculative start. |
| **M5 Accessibility** | AT-SPI / UI Automation → `click_element`, safety labels. |
| **M6 OSS release** | Signed AppImage, Flatpak, .deb, .rpm, MSI. Opt-in metrics. Public launch. |
| **M7 Kairo Cloud** | API, gateway, Razorpay billing, worker, `kairo_cloud` provider, web dashboard. |
| **M8 Team / Enterprise** | Org policies, audit log, SSO (`ee/`). |

## Decisions

Big decisions are recorded in [adr/](adr/).
