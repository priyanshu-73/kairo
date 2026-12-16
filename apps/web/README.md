# Kairo web

> The **shop window**: Kairo's website, and later the Kairo Cloud account and billing dashboard.

**Status:** the animated landing page is done. It shows Kairo working in a live demo, with no videos or images. Docs pages arrive in **M6**. Docs pages arrive in **M6**. The account and billing dashboard (`src/app/(dashboard)/`, under the Enterprise License) arrives in **M7**.

## What is this?

A Next.js website. Right now it's a simple landing page. Later it will host the docs, the download page, and the dashboard where Cloud customers manage plans, seats, invoices and credits.

## Imagine…

The desktop app is the **workshop** where things get made. The website is the **shop window** on the street. People look in, learn what's for sale, and step inside to buy or manage their account.

## Picture

```mermaid
flowchart LR
    Visitor((visitor)) --> Web[apps/web<br/>Next.js]
    Web -- tokens.css --> UIKit[packages/ui-kit]
    Web -- "KairoApi" --> Client[packages/api-client] --> API[services/api]
    Web -. "M7: checkout" .-> Razorpay[Razorpay Checkout]
```

## What goes in, what comes out

| Goes in | Comes out |
|---|---|
| A visitor's browser | Landing page (docs, downloads, dashboard later) |

## The main pieces

| File | What it does (one sentence) |
|---|---|
| `src/app/layout.tsx` | Page frame, Inter font, title, and a one-line script that marks "JavaScript is on" so scroll animations never hide content when it's off. |
| `src/app/page.tsx` | Puts the landing sections in order. |
| `src/app/landing.css` | All landing styles and animations (beams, keyboard wave, marquees, spotlight, cube…). Respects "reduce motion". |
| `src/components/landing/HeroBackground.tsx` | The hero's light: crisp diagonal SVG slats with a glow layer, a slow light sweep, a fading grid and film grain. |
| `src/components/landing/HeroDemo.tsx` | The looping product demo: the command bar types, the ghost cursor acts, the overlay circles Share, the safety countdown runs, then done. |
| `src/components/landing/Keyboard.tsx` | Keyboard whose keys ripple in, then press Kairo's hotkey (Ctrl+Alt+K). |
| `src/components/landing/AnyApp.tsx` | Category tabs with task cards for real Linux/Windows apps, each with a tiny animated preview. |
| `src/components/landing/AgentDemo.tsx` | Agent window that streams its steps (spinner → check), including a safety pause. |
| `src/components/landing/Safety.tsx` | Bento grid of safety features, with a spotlight that follows your mouse. |
| `src/components/landing/Reveal.tsx` | `useInView` + `<Reveal>`: fade things in as they scroll into view. |
| `src/components/landing/*` (others) | Nav, Models marquee, Capabilities (words light up as you scroll), Desktops, Pricing, FinalCta (3D cube), Footer. |
| `src/app/globals.css` | Base colours and fonts. |
| `next.config.mjs` | Lets Next compile our shared TypeScript packages. |

## How to run and test it

```bash
pnpm --filter @kairo/web dev        # http://localhost:3000
pnpm --filter @kairo/web build
```

## Things that can go wrong

- **Problem**: an animation looks frozen. **Why**: your system has "reduce motion" turned on. Kairo then shows the final state instead of animating, on purpose. **Fix**: none needed.
- **Problem**: "Module not found: @kairo/ui-kit". **Why**: workspace packages weren't installed. **Fix**: run `pnpm install` at the repo root.

## Words to know

- **Next.js**: a React framework for websites, with pages, routing and server rendering.
- **Workspace package**: a package that lives in this repo and is shared between apps.

More words are in the [GLOSSARY](../../docs/GLOSSARY.md).
