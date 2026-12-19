<script lang="ts">
  /**
   * The see-through overlay that covers every monitor while Kairo works.
   * Clicks pass through it, and it never takes the keyboard (set in Rust).
   *
   * It draws only what Kairo is doing right now:
   * - the **ghost pointer**: where Kairo is about to click, scroll or drag;
   * - a **countdown ring** around it while Kairo waits for your OK;
   * - **drawings** the AI asked for (circle, box, arrow, label) to point things out;
   * - **answer bubbles**: what the AI says, written in an **empty part of the
   *   screen** (found by Rust in the screenshot, see `kairo_core::space`) close
   *   to the thing it is about, so it never covers what you are reading.
   *
   * Rust sends positions in physical screen pixels. The page works in CSS
   * pixels relative to the window, so every position goes through `toCss`.
   *
   * Like a person pointing at your screen: one loose hand-drawn loop around
   * the thing, a short caption on whichever side has room (preferring empty
   * space), and nothing ever drawn past the edge of the monitor it is on
   * (`place` and `screenOf`).
   */
  import { onMount, untrack } from 'svelte';
  import { availableMonitors, getCurrentWindow, primaryMonitor } from '@tauri-apps/api/window';
  import { session, connectSession } from '../../stores/session.svelte';
  import { onOverlay, onPointer, onSpace, type OverlayCommand, type Point, type Rect } from '../../lib/ipc';

  type Drawing = {
    id: number;
    shape: 'circle' | 'rect' | 'arrow' | 'text';
    rect: Rect;
    label?: string;
    until: number;
  };
  type Bubble = { id: number; text: string; until: number };
  /** A box in CSS pixels of this window. */
  type Box = { x: number; y: number; w: number; h: number };
  type Side = 'below' | 'above' | 'right' | 'left' | 'at';

  /** Where the window starts on the desktop, and its pixel scale. */
  let origin = { x: 0, y: 0 };
  let scale = 1;
  /** Each monitor, and the main one, in CSS pixels of this window. */
  let screens = $state<Box[]>([]);
  let mainScreen = $state<Box | null>(null);
  let pointer = $state<Point | null>(null);
  let pointerSeen = $state(0);
  /** A little ring where the pointer just landed (key restarts its animation). */
  let pulse = $state<{ id: number; at: Point } | null>(null);
  /** Empty places on the screen, physical desktop pixels (from the last screenshot). */
  let freeRaw = $state<Rect[]>([]);
  let drawings = $state<Drawing[]>([]);
  let bubbles = $state<Bubble[]>([]);
  let now = $state(Date.now());
  let nextId = 0;
  /** The window was already asked to hide (ask once, not every tick). */
  let hideAsked = false;

  const win = (() => {
    try {
      return getCurrentWindow();
    } catch {
      return null; // plain browser (vite dev)
    }
  })();

  async function readGeometry() {
    if (!win) return;
    try {
      const [pos, s, all, main] = await Promise.all([
        win.outerPosition(),
        win.scaleFactor(),
        availableMonitors(),
        primaryMonitor(),
      ]);
      origin = { x: pos.x, y: pos.y };
      scale = s || 1;
      const box = (m: { position: { x: number; y: number }; size: { width: number; height: number } }): Box => {
        const a = toCss(m.position);
        return { x: a.x, y: a.y, w: m.size.width / scale, h: m.size.height / scale };
      };
      screens = all.map(box);
      mainScreen = main ? box(main) : (screens[0] ?? null);
    } catch {
      /* keep the last values */
    }
  }

  const toCss = (p: Point): Point => ({ x: (p.x - origin.x) / scale, y: (p.y - origin.y) / scale });
  const rectCss = (r: Rect) => {
    const a = toCss({ x: r.x, y: r.y });
    return { x: a.x, y: a.y, w: r.width / scale, h: r.height / scale };
  };

  const windowBox = (): Box => ({ x: 0, y: 0, w: window.innerWidth, h: window.innerHeight });

  /** The monitor a point is on (else the nearest one). */
  function screenOf(x: number, y: number): Box {
    if (!screens.length) return windowBox();
    const inside = screens.find((m) => x >= m.x && x < m.x + m.w && y >= m.y && y < m.y + m.h);
    if (inside) return inside;
    const dist = (m: Box) => Math.hypot(m.x + m.w / 2 - x, m.y + m.h / 2 - y);
    return screens.reduce((a, b) => (dist(b) < dist(a) ? b : a));
  }

  const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(v, Math.max(lo, hi)));

  /** Keep a box inside its monitor, `m` pixels from the edges. */
  function inside(r: Box, sc: Box, m = 6): Box {
    const w = Math.min(r.w, sc.w - 2 * m);
    const h = Math.min(r.h, sc.h - 2 * m);
    return { x: clamp(r.x, sc.x + m, sc.x + sc.w - m - w), y: clamp(r.y, sc.y + m, sc.y + sc.h - m - h), w, h };
  }

  /** A drawing's box on screen: grown a little around the target, kept on its monitor. */
  function shapeBox(d: Drawing): Box {
    const r = rectCss(d.rect);
    const pad = d.shape === 'circle' ? 12 : d.shape === 'rect' ? 6 : 0;
    const b = { x: r.x - pad, y: r.y - pad, w: r.w + 2 * pad, h: r.h + 2 * pad };
    return inside(b, screenOf(b.x + b.w / 2, b.y + b.h / 2), 4);
  }

  /**
   * One loose loop drawn by hand: slightly more than a full turn, a little
   * wobble, starting top-left. `seed` keeps each loop's wobble stable.
   */
  function loop(b: Box, seed: number): string {
    const cx = b.x + b.w / 2;
    const cy = b.y + b.h / 2;
    const rx = b.w / 2;
    const ry = b.h / 2;
    const pts: string[] = [];
    const n = 56;
    for (let i = 0; i <= n; i++) {
      const t = -2.3 + (i / n) * Math.PI * 2.12;
      const wob = 1 + 0.035 * Math.sin(t * 3 + seed) + 0.02 * (i / n);
      pts.push(`${(cx + Math.cos(t) * rx * wob).toFixed(1)} ${(cy + Math.sin(t) * ry * wob).toFixed(1)}`);
    }
    return `M${pts.join(' L')}`;
  }

  /** A gently curved arrow from one corner of the box to the other. */
  function arrow(b: Box): string {
    const x1 = b.x;
    const y1 = b.y;
    const x2 = b.x + b.w;
    const y2 = b.y + b.h;
    const mx = (x1 + x2) / 2 - (y2 - y1) * 0.18;
    const my = (y1 + y2) / 2 + (x2 - x1) * 0.18;
    return `M${x1} ${y1} Q${mx} ${my} ${x2} ${y2}`;
  }

  type PlaceArgs = {
    anchor: Box;
    screen: Box;
    prefer: Side[];
    gap?: number;
    /** Empty places to use first (CSS pixels). */
    free?: Box[];
    /** Once placed in an empty place, stay there while it still fits (answers). */
    sticky?: boolean;
  };

  const area = (b: Box) => Math.max(0, b.w) * Math.max(0, b.h);
  function cross(a: Box, b: Box): number {
    const w = Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x);
    const h = Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y);
    return w > 0 && h > 0 ? w * h : 0;
  }
  /** How much of `b` lies in empty space (0–1). */
  const emptiness = (b: Box, free: Box[]) =>
    free.length ? Math.max(0, ...free.map((f) => cross(b, f))) / Math.max(1, area(b)) : 0;

  /**
   * The spot in an empty place nearest to the anchor where a `w`×`h` box
   * fits, never on top of the anchor itself. `null` if none is big enough.
   */
  function emptySpot(
    a: Box,
    sc: Box,
    free: Box[],
    w: number,
    h: number,
  ): { x: number; y: number; room: Box } | null {
    const m = 12;
    const ax = a.x + a.w / 2;
    const ay = a.y + a.h / 2;
    let best: { x: number; y: number; room: Box; cost: number } | null = null;
    for (const f of free) {
      const room = { x: f.x + m, y: f.y + m, w: f.w - 2 * m, h: f.h - 2 * m };
      if (room.w < w || room.h < h) continue;
      const x = clamp(ax - w / 2, room.x, room.x + room.w - w);
      const y = clamp(ay - h / 2, room.y, room.y + room.h - h);
      const box = { x, y, w, h };
      let cost = Math.hypot(x + w / 2 - ax, y + h / 2 - ay);
      if (cross(box, { x: a.x - 8, y: a.y - 8, w: a.w + 16, h: a.h + 16 })) cost += 100_000;
      if (cross(box, sc) < area(box)) cost += 10_000; // on another monitor
      if (!best || cost < best.cost) best = { x, y, room, cost };
    }
    return best;
  }

  /**
   * Put a caption or bubble near `anchor`: in empty space when there is
   * some (sticky answers), else on the first side where it fits on that
   * monitor (the emptiest one, for captions); if none fits, as close as it
   * can, still on screen.
   */
  function place(node: HTMLElement, args: PlaceArgs) {
    let cur = args;
    /** The empty place a sticky box was put in, and where. */
    let pinned: { x: number; y: number; room: Box } | null = null;
    const apply = () => {
      const { anchor: a, screen: sc, prefer } = cur;
      const free = cur.free ?? [];
      const g = cur.gap ?? 14;
      const m = 10;
      const w = node.offsetWidth;
      const h = node.offsetHeight;
      const put = (x: number, y: number, side: string) => {
        node.style.left = `${clamp(x, sc.x + m, sc.x + sc.w - m - w)}px`;
        node.style.top = `${clamp(y, sc.y + m, sc.y + sc.h - m - h)}px`;
        node.dataset.side = side;
      };
      if (cur.sticky) {
        // Stay put while the words still fit where they are: a bubble that
        // jumps around is hard to read. (It may grow: keep its top-left.)
        const r = pinned?.room;
        if (pinned && r && pinned.x + w <= r.x + r.w && pinned.y + h <= r.y + r.h) {
          put(pinned.x, pinned.y, 'empty');
          return;
        }
        pinned = emptySpot(a, sc, free, w, h);
        if (pinned) {
          put(pinned.x, pinned.y, 'empty');
          return;
        }
      }
      const spots: Record<Side, { x: number; y: number }> = {
        below: { x: a.x + a.w / 2 - w / 2, y: a.y + a.h + g },
        above: { x: a.x + a.w / 2 - w / 2, y: a.y - g - h },
        right: { x: a.x + a.w + g, y: a.y + a.h / 2 - h / 2 },
        left: { x: a.x - g - w, y: a.y + a.h / 2 - h / 2 },
        at: { x: a.x, y: a.y },
      };
      const fits = (q: { x: number; y: number }) =>
        q.x >= sc.x + m && q.y >= sc.y + m && q.x + w <= sc.x + sc.w - m && q.y + h <= sc.y + sc.h - m;
      // Of the sides that fit, the one most in empty space (ties: the preferred order).
      let side: Side | undefined;
      let most = -1;
      for (const k of prefer) {
        if (!fits(spots[k])) continue;
        const e = emptiness({ ...spots[k], w, h }, free);
        if (e > most + 0.05) {
          side = k;
          most = e;
        }
      }
      side ??= prefer[0] ?? 'below';
      put(spots[side].x, spots[side].y, side);
    };
    apply();
    const ro = new ResizeObserver(apply);
    ro.observe(node);
    return {
      update(next: PlaceArgs) {
        cur = next;
        apply();
      },
      destroy() {
        ro.disconnect();
      },
    };
  }

  /** Long answers stay longer: 4 s plus time to read them (about 15 letters a second), at most 45 s. */
  const readTime = (text: string) => Math.min(45_000, 4_000 + text.length * 65);
  /** Answers and explanations are shown whole; only a runaway reply is cut. */
  const MAX_CHARS = 1_500;

  function handle(cmd: OverlayCommand) {
    hideAsked = false;
    const t = Date.now();
    if (cmd.type === 'clear') {
      drawings = [];
      bubbles = [];
      return;
    }
    // A circle and the answer that explains it go together: the circle stays
    // until the answer has been read.
    if (cmd.type === 'say') {
      const until = t + readTime(cmd.text);
      bubbles = [...bubbles.slice(-2), { id: nextId++, text: cmd.text, until }];
      drawings = drawings.map((d) => ({ ...d, until: Math.max(d.until, until) }));
      return;
    }
    const reading = Math.max(0, ...bubbles.map((b) => b.until));
    drawings = [
      ...drawings,
      {
        id: nextId++,
        shape: cmd.shape,
        rect: cmd.rect,
        label: cmd.label,
        until: Math.max(t + (cmd.ttl_ms ?? 4000), reading),
      },
    ];
  }

  const ended = (s: string) => s === 'idle' || s === 'done' || s === 'failed' || s === 'interrupted';

  // Rust shows this window when a task starts, so it must be hidden again
  // after every task, even one that failed before anything was drawn.
  $effect(() => {
    void session.state;
    hideAsked = false;
  });

  // Stopped or taken over: wipe everything at once.
  $effect(() => {
    if (session.state === 'failed' || session.state === 'interrupted') {
      drawings = [];
      bubbles = [];
      pointer = null;
    }
  });

  // The model's words (notes while it works, and its final answer) appear
  // as a bubble on the screen. The answer arrives together with "done", so
  // only a stop or a takeover (which wipe the screen) skips it.
  $effect(() => {
    const m = session.message;
    if (!m) return;
    // Only the message is a trigger: reading the state and the bubble list
    // here must not re-run this (that would repeat the bubble).
    untrack(() => {
      if (session.state !== 'failed' && session.state !== 'interrupted' && session.state !== 'idle')
        handle({ type: 'say', text: m.length > MAX_CHARS ? `${m.slice(0, MAX_CHARS - 1)}…` : m });
    });
  });

  onMount(() => {
    void connectSession();
    void readGeometry();
    const unlisten: Array<Promise<() => void>> = [
      onOverlay(handle),
      onPointer(async (p) => {
        hideAsked = false;
        // The window may just have been shown or moved: know where it is
        // before drawing, or the first pointer lands in the wrong place.
        await readGeometry();
        pointer = p;
        pointerSeen = Date.now();
        pulse = { id: nextId++, at: p };
      }),
      onSpace((areas) => {
        freeRaw = areas;
      }),
    ];
    if (win) unlisten.push(win.onMoved(() => void readGeometry()), win.onResized(() => void readGeometry()));

    // One clock drives fading and clean-up.
    const tick = setInterval(() => {
      if (hideAsked) return; // hidden: nothing to do until the next task
      now = Date.now();
      if (drawings.some((d) => d.until <= now)) drawings = drawings.filter((d) => d.until > now);
      if (bubbles.some((b) => b.until <= now)) bubbles = bubbles.filter((b) => b.until > now);
      // The pointer stays while Kairo works (it shows Kairo is still on it),
      // and rests 2.5 s after the task ends.
      if (pointer && ended(session.state) && now - pointerSeen > 2_500) pointer = null;
      if (pulse && now - pointerSeen > 700) pulse = null;
      // Nothing left to show and the task is over: get out of the way.
      if (ended(session.state) && !drawings.length && !bubbles.length && !pointer && !hideAsked) {
        hideAsked = true;
        void win?.hide();
      }
    }, 200);

    return () => {
      clearInterval(tick);
      unlisten.forEach((u) => void u.then((f) => f()));
    };
  });

  const fading = (until: number) => until - now < 400;
  const cssPointer = $derived(pointer ? toCss(pointer) : null);
  const cssPulse = $derived(pulse ? { id: pulse.id, ...toCss(pulse.at) } : null);
  const free = $derived(freeRaw.map(rectCss));
  /** Kairo is waiting for the AI (shown as dots beside the pointer). */
  const thinking = $derived(session.state === 'planning' || session.state === 'observing');
  const confirmLeft = $derived(
    session.confirm ? Math.max(0, session.confirm.deadline - now) / session.confirm.timeout_ms : 0,
  );
  // Answers go in the empty place nearest to what they are about: the newest
  // drawing, else the pointer, else the bottom middle of the main monitor.
  // With no empty place big enough: beside that (right, else left, below,
  // above). Always on screen.
  const bubbleArgs = $derived.by((): PlaceArgs => {
    // The AI sends its answer, then circles where it comes from: the first
    // circle after the newest bubble is what the answer is about.
    const newest = bubbles.at(-1)?.id ?? -1;
    const last = drawings.find((d) => d.id > newest) ?? drawings.at(-1);
    if (last) {
      const b = shapeBox(last);
      return {
        anchor: b,
        screen: screenOf(b.x + b.w / 2, b.y + b.h / 2),
        prefer: ['right', 'left', 'below', 'above'],
        free,
        sticky: true,
      };
    }
    if (cssPointer) {
      return {
        anchor: { x: cssPointer.x - 4, y: cssPointer.y - 4, w: 30, h: 34 },
        screen: screenOf(cssPointer.x, cssPointer.y),
        prefer: ['right', 'left', 'below', 'above'],
        gap: 10,
        free,
        sticky: true,
      };
    }
    const sc = mainScreen ?? windowBox();
    return {
      anchor: { x: sc.x + sc.w / 2, y: sc.y + sc.h - 96, w: 0, h: 0 },
      screen: sc,
      prefer: ['above'],
      gap: 0,
      free,
      sticky: true,
    };
  });
</script>

<svg class="layer" aria-hidden="true">
  <defs>
    <marker id="head" viewBox="0 0 10 10" refX="7" refY="5" markerWidth="5" markerHeight="5" orient="auto">
      <path d="M0 0 L10 5 L0 10 z" fill="var(--accent)" />
    </marker>
  </defs>
  {#each drawings as d (d.id)}
    {@const b = shapeBox(d)}
    <g class="draw" class:fading={fading(d.until)}>
      {#if d.shape === 'circle'}
        <path class="stroke" d={loop(b, d.id)} pathLength="1" />
      {:else if d.shape === 'rect'}
        <rect class="stroke soft" x={b.x} y={b.y} width={b.w} height={b.h} rx="10" pathLength="1" />
      {:else if d.shape === 'arrow'}
        <path class="stroke" d={arrow(b)} marker-end="url(#head)" pathLength="1" />
      {/if}
    </g>
  {/each}

  {#if cssPointer && session.confirm}
    <circle
      class="ring"
      cx={cssPointer.x}
      cy={cssPointer.y}
      r="26"
      pathLength="1"
      stroke-dasharray="1"
      stroke-dashoffset={1 - confirmLeft}
    />
  {/if}
</svg>

{#each drawings as d (d.id)}
  {#if d.label}
    {@const b = shapeBox(d)}
    <div
      class="label"
      class:fading={fading(d.until)}
      class:plain={d.shape === 'text'}
      use:place={{
        anchor: b,
        screen: screenOf(b.x + b.w / 2, b.y + b.h / 2),
        prefer: d.shape === 'text' ? ['at', 'below', 'above'] : ['below', 'above', 'right', 'left'],
        free,
      }}
    >
      {d.label}
    </div>
  {/if}
{/each}

{#if cssPulse}
  {#key cssPulse.id}
    <div class="pulse" style:transform={`translate(${cssPulse.x}px, ${cssPulse.y}px)`}></div>
  {/key}
{/if}

{#if cssPointer}
  <div class="ghost" style:transform={`translate(${cssPointer.x}px, ${cssPointer.y}px)`}>
    <svg width="26" height="30" viewBox="0 0 26 30" aria-hidden="true">
      <path d="M2 2 L2 24 L8.5 18.5 L13 28 L17 26 L12.6 16.8 L21 16.5 Z" />
    </svg>
    {#if session.confirm}
      <span class="tag">Waiting for your OK</span>
    {:else if thinking}
      <span class="dots" aria-label="Thinking"><i></i><i></i><i></i></span>
    {/if}
  </div>
{/if}

{#if bubbles.length}
  <div class="bubbles" use:place={bubbleArgs}>
    {#each bubbles as b (b.id)}
      <p class="bubble" class:fading={fading(b.until)}>{b.text}</p>
    {/each}
  </div>
{/if}

<style>
  :global(body.overlay) {
    pointer-events: none;
    user-select: none;
  }
  .layer {
    position: fixed;
    inset: 0;
    width: 100vw;
    height: 100vh;
    overflow: visible;
  }
  .draw {
    fill: none;
    stroke: var(--accent);
    stroke-width: 3.5;
    stroke-linecap: round;
    stroke-linejoin: round;
    filter: drop-shadow(0 0 5px rgb(255 99 99 / 0.5)) drop-shadow(0 1px 1px rgb(0 0 0 / 0.5));
    animation: draw-in 0.3s ease-out;
    transition: opacity 0.4s;
  }
  .stroke {
    stroke-dasharray: 1;
    animation: stroke-in 0.55s cubic-bezier(0.3, 0.7, 0.3, 1) both;
  }
  .soft {
    fill: rgb(255 99 99 / 0.08);
  }
  @keyframes stroke-in {
    from {
      stroke-dashoffset: 1;
    }
    to {
      stroke-dashoffset: 0;
    }
  }
  @keyframes draw-in {
    from {
      opacity: 0;
    }
  }
  .ring {
    fill: none;
    stroke: var(--danger);
    stroke-width: 4;
    stroke-linecap: round;
    transform-box: fill-box;
    transform-origin: center;
    transform: rotate(-90deg);
    transition: stroke-dashoffset 0.2s linear;
    filter: drop-shadow(0 0 5px rgb(255 181 71 / 0.6));
  }
  .ghost {
    position: fixed;
    left: 0;
    top: 0;
    /* About as fast as the real mouse glides, so the two move together. */
    transition: transform 0.14s cubic-bezier(0.2, 0.8, 0.2, 1);
    will-change: transform;
  }
  .pulse {
    position: fixed;
    left: -18px;
    top: -18px;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    border: 3px solid var(--accent);
    animation: ripple 0.6s ease-out 0.1s both;
  }
  @keyframes ripple {
    from {
      opacity: 0.9;
      scale: 0.3;
    }
    to {
      opacity: 0;
      scale: 1.6;
    }
  }
  .dots {
    position: absolute;
    left: 24px;
    top: 18px;
    display: flex;
    gap: 3px;
    padding: 4px 6px;
    border-radius: 999px;
    background: rgb(10 10 10 / 0.85);
  }
  .dots i {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent);
    animation: blink 1s ease-in-out infinite;
  }
  .dots i:nth-child(2) {
    animation-delay: 0.15s;
  }
  .dots i:nth-child(3) {
    animation-delay: 0.3s;
  }
  @keyframes blink {
    0%,
    100% {
      opacity: 0.25;
    }
    50% {
      opacity: 1;
    }
  }
  .ghost svg {
    display: block;
    margin: -2px 0 0 -2px;
    filter: drop-shadow(0 2px 6px rgb(0 0 0 / 0.45));
  }
  .ghost path {
    fill: var(--accent);
    stroke: #fff;
    stroke-width: 1.6;
    stroke-linejoin: round;
  }
  .tag {
    position: absolute;
    left: 30px;
    top: -4px;
    white-space: nowrap;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--danger);
    color: #1a1200;
    font-size: var(--fs-xs);
    font-weight: 650;
  }
  .label {
    position: fixed;
    left: 0;
    top: 0;
    max-width: 280px;
    padding: 7px 12px;
    border-radius: 10px;
    background: rgb(12 10 11 / 0.94);
    border: 1px solid rgb(255 99 99 / 0.55);
    color: var(--text);
    font-size: var(--fs-base);
    font-weight: 550;
    line-height: 1.35;
    box-shadow: 0 8px 24px rgb(0 0 0 / 0.4);
    transition: opacity 0.4s;
    animation: pop 0.22s ease-out 0.25s both;
  }
  .label.plain {
    border-color: transparent;
  }
  .bubbles {
    position: fixed;
    left: 0;
    top: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-width: 440px;
    transition:
      left 0.28s cubic-bezier(0.2, 0.8, 0.2, 1),
      top 0.28s cubic-bezier(0.2, 0.8, 0.2, 1);
  }
  .bubble {
    margin: 0;
    padding: 10px 14px;
    border-radius: 14px;
    background: rgb(10 10 10 / 0.94);
    border: 1px solid rgb(255 255 255 / 0.08);
    color: #fff;
    font-size: var(--fs-md);
    line-height: 1.45;
    overflow-wrap: anywhere;
    box-shadow: 0 8px 28px rgb(0 0 0 / 0.4);
    animation: pop 0.22s ease-out;
    transition: opacity 0.4s;
    white-space: pre-wrap;
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.97);
    }
  }
  .fading {
    opacity: 0;
  }
  @media (prefers-reduced-motion: reduce) {
    .ghost,
    .bubbles {
      transition: none;
    }
    .draw,
    .stroke,
    .label,
    .bubble,
    .dots i {
      animation: none;
    }
    .pulse {
      display: none;
    }
  }
</style>
