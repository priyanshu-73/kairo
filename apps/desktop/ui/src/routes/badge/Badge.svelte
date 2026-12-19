<script lang="ts">
  /**
   * The badge: a jelly blob that floats above your apps.
   *
   * - Drag it anywhere. It squishes and wobbles as it moves, like jelly.
   * - Click it to open a small panel and type what you want. Enter runs it,
   *   Escape closes it.
   * - While Kairo works, the panel folds away and the blob shows what's
   *   happening: it ripples while thinking and spins a ring while acting.
   *   Clicks pass through it then, so it never blocks anything.
   * - When Kairo needs your OK, the panel opens with a Yes/No countdown.
   * - With voice on, the blob glows and swells with your voice while it
   *   listens (hold the shortcut, or click the microphone in the panel).
   *
   * The jelly is a tiny spring simulation: drag speed stretches the blob
   * along the direction it moves, and when you let go the spring wobbles it
   * back to round.
   */
  import { onMount, tick } from 'svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { api, errorText, onBadgeOpen, type SessionState } from '../../lib/ipc';
  import { connectSession, session, stateLabel, voice } from '../../stores/session.svelte';

  const BUSY: SessionState[] = ['planning', 'acting', 'observing'];

  let open = $state(false);
  let towardLeft = $state(false);
  let towardUp = $state(false);
  let text = $state('');
  let error = $state<string | null>(null);
  let model = $state<string | null>(null);
  let now = $state(Date.now());
  let input: HTMLInputElement | undefined = $state();
  let blob: HTMLDivElement | undefined = $state();
  let panelHeight = $state(0);
  let flash = $state<'done' | 'bad' | null>(null);

  const busy = $derived(BUSY.includes(session.state) || session.state === 'awaiting_confirm');
  const listening = $derived(voice.state === 'listening');
  const mood = $derived(
    listening
      ? 'listen'
      : voice.state === 'transcribing'
        ? 'think'
        : session.state === 'awaiting_confirm'
      ? 'ask'
      : session.state === 'planning' || session.state === 'observing'
        ? 'think'
        : session.state === 'acting'
          ? 'act'
          : 'idle',
  );
  const remaining = $derived(
    session.confirm ? Math.max(0, session.confirm.deadline - now) / session.confirm.timeout_ms : 0,
  );

  // ---- Jelly physics -------------------------------------------------------
  // `s` is the stretch (a 2-D vector: direction and amount), `p` the press squish.
  let sx = 0,
    sy = 0,
    svx = 0,
    svy = 0,
    tx = 0,
    ty = 0;
  let p = 0,
    pv = 0,
    pt = 0;
  let raf = 0;

  function frame() {
    // Spring toward the target, with damping, so it overshoots and wobbles.
    svx = (svx + (tx - sx) * 0.2) * 0.78;
    svy = (svy + (ty - sy) * 0.2) * 0.78;
    sx += svx;
    sy += svy;
    tx *= 0.82; // the pull fades when the badge stops moving
    ty *= 0.82;
    pv = (pv + (pt - p) * 0.28) * 0.72;
    p += pv;

    const m = Math.min(Math.hypot(sx, sy), 0.26);
    const a = Math.atan2(sy, sx);
    if (blob) {
      // Lag a little behind the motion, stretched along it and thinner across it.
      blob.style.transform =
        `translate(${(-sx * 7).toFixed(2)}px, ${(-sy * 7).toFixed(2)}px) ` +
        `rotate(${a}rad) scale(${(1 + m).toFixed(4)}, ${(1 - m * 0.55).toFixed(4)}) rotate(${-a}rad) ` +
        `scale(${(1 - p).toFixed(4)})`;
    }
    const still =
      Math.abs(sx) + Math.abs(sy) + Math.abs(svx) + Math.abs(svy) + Math.abs(tx) + Math.abs(ty) <
        0.0015 && Math.abs(p - pt) + Math.abs(pv) < 0.0015;
    raf = still ? 0 : requestAnimationFrame(frame);
  }
  const wake = () => {
    if (!raf) raf = requestAnimationFrame(frame);
  };
  /** Squish (positive) or puff (negative). */
  const poke = (impulse: number) => {
    pv += impulse;
    wake();
  };

  // Window movement → velocity → stretch target.
  let last: { x: number; y: number; t: number } | null = null;
  let ignoreMovesUntil = 0;

  function onWindowMoved(x: number, y: number) {
    const t = performance.now();
    const prev = last;
    last = { x, y, t };
    if (t < ignoreMovesUntil || !prev) return; // our own resizes, not a drag
    const dt = t - prev.t;
    if (dt <= 0 || dt > 90) return;
    const dpr = window.devicePixelRatio || 1;
    const vx = (x - prev.x) / dpr / dt; // logical px per ms
    const vy = (y - prev.y) / dpr / dt;
    tx = Math.max(-0.45, Math.min(0.45, vx * 0.09));
    ty = Math.max(-0.45, Math.min(0.45, vy * 0.09));
    wake(); // (Rust remembers the new spot by itself.)
  }

  // ---- Click vs drag on the blob ------------------------------------------
  // On X11 and Windows Kairo moves the window itself, following the pointer
  // (the page keeps the pointer captured, so it never loses the release).
  // On Wayland apps can't place windows, so the system drag is used instead.
  let down: { x: number; y: number } | null = null;
  let dragging = false;
  let manual: Promise<boolean> = Promise.resolve(false);
  let sendRaf = 0;

  function onPointerDown(e: PointerEvent) {
    if (e.button !== 0) return;
    // While Kairo works, a press on the blob is Kairo's own mouse passing
    // over it, not you: it must never drag the blob across the screen (or
    // open the panel over what Kairo is doing). The kill switch still stops it.
    if (BUSY.includes(session.state)) return;
    down = { x: e.screenX, y: e.screenY };
    dragging = false;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    manual = api.badgeDragStart().catch(() => false);
    pt = 0.1; // squish under the finger
    wake();
  }
  function onPointerMove(e: PointerEvent) {
    if (!down || !(e.buttons & 1)) return;
    const dx = e.screenX - down.x;
    const dy = e.screenY - down.y;
    if (!dragging && Math.hypot(dx, dy) < 4) return;
    if (!dragging) {
      dragging = true;
      pt = 0;
    }
    void manual.then((ok) => {
      if (!ok) {
        // Wayland: hand the drag to the system once.
        if (down) {
          down = null;
          void getCurrentWindow().startDragging();
        }
        return;
      }
      if (!sendRaf)
        sendRaf = requestAnimationFrame(() => {
          sendRaf = 0;
          void api.badgeDragMove();
        });
    });
  }
  function onPointerUp(e: PointerEvent) {
    pt = 0;
    const el = e.currentTarget as HTMLElement;
    if (el.hasPointerCapture(e.pointerId)) el.releasePointerCapture(e.pointerId);
    if (!down) return;
    down = null;
    if (dragging) {
      dragging = false;
      void manual.then((ok) => {
        if (ok) void api.badgeDragMove();
      }); // land exactly under the pointer
      return; // a drag, not a click (Rust saves the new spot)
    }
    poke(-0.09); // puff, then settle
    void api.badgeSetOpen(!open, true);
  }

  // ---- Keep the drawing and the window size in step ------------------------
  // Kairo sizes the window and then says "open" or "closed". If the two ever
  // disagree (the open panel squeezed into the small blob window), ask Kairo
  // to size it again and resend.
  let seq = 0;
  let checkTimer: ReturnType<typeof setTimeout> | undefined;
  let repairs = 0; // in a row; give up after a few so it can never loop
  function checkSize() {
    clearTimeout(checkTimer);
    checkTimer = setTimeout(async () => {
      if (down) return; // mid-drag: not now
      const win = getCurrentWindow();
      const [size, scale] = await Promise.all([win.innerSize(), win.scaleFactor()]);
      const wide = size.width / scale > 200; // blob 80, panel 500
      if (wide === open) repairs = 0;
      else if (repairs++ < 3) void api.badgeSync();
    }, 300);
  }

  // The window is only as tall as the panel (plus 10 px above and below, the
  // panel's offset in the styles): empty window space would block clicks.
  $effect(() => {
    if (!open || !panelHeight) return;
    ignoreMovesUntil = performance.now() + 250; // our own resize, not a drag
    void api.badgeFit(panelHeight + 20);
  });

  // The countdown of an "are you sure?" question. No clock runs otherwise.
  $effect(() => {
    if (!session.confirm) return;
    now = Date.now();
    const clock = setInterval(() => (now = Date.now()), 100);
    return () => clearInterval(clock);
  });

  // ---- Panel ---------------------------------------------------------------
  const refreshModel = () =>
    api
      .getActiveModel()
      .then((m) => (model = m))
      .catch(() => {});

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    session.message = null;
    session.heard = null;
    session.spentUsd = 0;
    try {
      await api.submitCommand(text);
      text = '';
    } catch (err) {
      error = errorText(err);
    }
  }

  function answer(yes: boolean) {
    if (session.confirm) void api.answerConfirm(session.confirm.id, yes);
    session.confirm = null;
  }

  function mic() {
    error = null;
    if (listening) void api.voiceStop();
    else api.voiceStart().catch((err) => (error = errorText(err)));
  }

  function onKey(e: KeyboardEvent) {
    // While Kairo works, an Escape here may be Kairo's own key press (closing a
    // popup), not you: never let it end live listening. "Stop" and the kill
    // switch still do.
    if (listening && e.key === 'Escape' && !busy) {
      void api.voiceCancel();
      return;
    }
    if (session.confirm) {
      if (e.key === 'Escape') answer(false);
      if (e.key === 'Enter') {
        e.preventDefault();
        answer(true);
      }
      return;
    }
    if (e.key === 'Escape' && open) void api.badgeSetOpen(false, false);
  }

  // React to what Kairo is doing.
  let prevState: SessionState = 'idle';
  $effect(() => {
    const s = session.state;
    const was = prevState;
    if (s === was) return;
    prevState = s;
    if (BUSY.includes(s)) {
      // Fold away and let clicks through while Kairo works.
      if (open && !session.confirm) void api.badgeSetOpen(false, false);
      void api.badgePassthrough(true);
      if (!BUSY.includes(was)) poke(0.12);
    } else if (s === 'awaiting_confirm') {
      void api.badgePassthrough(false);
    } else {
      void api.badgePassthrough(false);
      if (BUSY.includes(was) || was === 'awaiting_confirm') {
        flash = s === 'done' ? 'done' : 'bad';
        setTimeout(() => (flash = null), 1400);
        poke(-0.14);
        // Answers are written on the screen itself, next to what they are
        // about (the overlay), so the panel stays shut after a task that
        // worked. Only a failure opens it (without stealing your keyboard),
        // and not while you talk to Kairo, nor when the next command is
        // about to start.
        setTimeout(() => {
          const talking = voice.live || voice.state !== 'idle';
          if (s === 'failed' && (session.message || error) && !talking && session.queued === 0)
            void api.badgeSetOpen(true, false);
        }, 200);
      }
    }
  });

  onMount(() => {
    void connectSession();
    refreshModel();
    const win = getCurrentWindow();
    const unlisten = [
      win.onMoved(({ payload }) => onWindowMoved(payload.x, payload.y)),
      win.onResized(checkSize),
      onBadgeOpen(async (o) => {
        if (o.seq < seq) return; // an old message that arrived late
        seq = o.seq;
        checkSize();
        ignoreMovesUntil = performance.now() + 250;
        towardLeft = o.toward_left;
        towardUp = o.toward_up;
        open = o.open;
        if (o.open) {
          refreshModel();
          await tick();
          input?.focus();
        }
      }),
    ];
    return () => {
      clearTimeout(checkTimer);
      cancelAnimationFrame(raf);
      for (const u of unlisten) void u.then((f) => f()).catch(() => {});
    };
  });
</script>

<svelte:window onkeydown={onKey} />

<div class="stage" class:left={towardLeft} class:up={towardUp}>
  <div class="cell">
    <div
      bind:this={blob}
      class="blob {mood}"
      class:flash-done={flash === 'done'}
      class:flash-bad={flash === 'bad'}
      style:--level={voice.level.toFixed(3)}
      role="button"
      tabindex="0"
      aria-label="Kairo: {stateLabel[session.state]}. Click to type, drag to move."
      title="Kairo · {stateLabel[session.state]}{busy ? ' · move your mouse to take over' : ''}{session.queued ? ` · ${session.queued} waiting` : ''}"
      onpointerdown={onPointerDown}
      onpointermove={onPointerMove}
      onpointerup={onPointerUp}
      onpointercancel={() => {
        down = null;
        dragging = false;
        pt = 0;
      }}
      onpointerenter={() => {
        pt = -0.06;
        wake();
      }}
      onpointerleave={() => {
        pt = 0;
        wake();
      }}
      onkeydown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') void api.badgeSetOpen(!open, true);
      }}
    >
      <span class="halo" aria-hidden="true"></span>
      <span class="body" aria-hidden="true"><span class="k">K</span></span>
      {#if session.queued > 0}
        <span class="queued" aria-label="{session.queued} waiting">{session.queued}</span>
      {/if}
    </div>
  </div>

  {#if open}
    <div class="panel" bind:offsetHeight={panelHeight}>
      <form class="entry" onsubmit={submit}>
        <input
          bind:this={input}
          bind:value={text}
          placeholder={listening
            ? 'Listening… just talk'
            : voice.state === 'transcribing'
              ? 'Writing down what you said…'
              : busy
                ? `${stateLabel[session.state]} Type what to do next…`
                : 'Tell your computer what to do…'}
          aria-label="Command"
          autocomplete="off"
          spellcheck="false"
        />
        {#if busy}
          <button type="button" class="icon danger" title="Stop" onclick={() => api.killSwitch()}
            >■</button
          >
        {:else}
          <button
            type="button"
            class="icon"
            class:live={listening}
            title={listening ? 'Stop and run what I said' : 'Talk instead of typing'}
            aria-label={listening ? 'Stop listening' : 'Talk'}
            onclick={mic}
          >
            {#if listening}■{:else}
              <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden="true">
                <rect x="8" y="2" width="8" height="13" rx="4" fill="currentColor" />
                <path d="M5 11a7 7 0 0 0 14 0M12 18v4" stroke="currentColor" stroke-width="2" fill="none" stroke-linecap="round" />
              </svg>
            {/if}
          </button>
          <button type="button" class="icon" title="Settings" onclick={() => api.openSettings()}
            >⚙</button
          >
        {/if}
      </form>

      {#if session.confirm}
        <div class="card confirm" role="alertdialog" aria-labelledby="confirm-what">
          <svg class="ring" viewBox="0 0 36 36" aria-hidden="true">
            <circle cx="18" cy="18" r="15" class="track" />
            <circle
              cx="18"
              cy="18"
              r="15"
              class="bar"
              style="stroke-dashoffset: {94 - remaining * 94}"
            />
          </svg>
          <div class="confirm__text">
            <b id="confirm-what">Allow: {session.confirm.what}?</b>
            <small>{session.confirm.why}</small>
            {#if session.confirm.by_voice}<small>Say “yes” or “no”.</small>{/if}
          </div>
          <button type="button" onclick={() => answer(false)}>No</button>
          <button type="button" class="primary" onclick={() => answer(true)}>Yes</button>
        </div>
      {/if}

      {#if error || session.heard || session.message}
        <p class="card note" class:error={!!error}>
          {error ?? session.heard ?? session.message}
          {#if session.spentUsd > 0}<span class="cost">· ${session.spentUsd.toFixed(3)}</span>{/if}
        </p>
      {:else if busy && session.acting}
        <p class="card note">→ {session.acting}</p>
      {/if}

      {#if model}
        <p class="model" title="The AI model Kairo will use. Change it in Settings.">
          Using {model}
        </p>
      {/if}
    </div>
  {/if}
</div>

<style>
  /* The window is either just the blob's square (80×80) or the open panel.
     `.left` / `.up` say which corner the blob sits in, so the panel opens
     toward the middle of the screen. */
  .stage {
    position: fixed;
    inset: 0;
    user-select: none;
  }
  .cell {
    position: absolute;
    top: 0;
    left: 0;
    width: 80px;
    height: 80px;
    display: grid;
    place-items: center;
  }
  .left .cell {
    left: auto;
    right: 0;
  }
  .up .cell {
    top: auto;
    bottom: 0;
  }

  /* ---- The blob ---- */
  .blob {
    position: relative;
    width: 58px;
    height: 58px;
    cursor: grab;
    outline: none;
    will-change: transform;
  }
  .blob:active {
    cursor: grabbing;
  }
  .body {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background:
      radial-gradient(circle at 32% 28%, rgb(255 255 255 / 0.55), transparent 34%),
      radial-gradient(circle at 70% 80%, rgb(120 0 20 / 0.45), transparent 55%),
      linear-gradient(145deg, #ff8a7a, #ff6363 45%, #e0243f);
    box-shadow:
      inset 0 -6px 12px rgb(120 0 25 / 0.45),
      inset 0 4px 8px rgb(255 255 255 / 0.35),
      0 3px 8px rgb(224 36 63 / 0.45),
      0 2px 4px rgb(0 0 0 / 0.35);
    border-radius: 48% 52% 50% 50% / 52% 48% 52% 48%;
    transition:
      background 0.4s,
      box-shadow 0.4s;
  }
  .k {
    font-weight: 800;
    font-size: 22px;
    color: #fff;
    text-shadow: 0 1px 2px rgb(120 0 25 / 0.6);
    letter-spacing: -0.5px;
  }
  .blob:focus-visible .body {
    outline: 2px solid #fff;
    outline-offset: 3px;
  }

  /* The blob rests when idle: the badge is on screen all day, and an endless
     animation here once kept a whole processor core busy. While it works it
     moves with `transform` only, which the graphics card does without
     drawing the blob again (animating its outline redraws every frame). */
  @keyframes wobble {
    0%,
    100% {
      transform: scale(1);
    }
    30% {
      transform: scale(1.05, 0.96);
    }
    70% {
      transform: scale(0.96, 1.05);
    }
  }
  .think .body {
    animation: wobble 1.4s ease-in-out infinite;
  }
  .act .body {
    animation: wobble 2.2s ease-in-out infinite;
  }

  /* The halo: a ripple while thinking, a spinning ring while acting. */
  .halo {
    position: absolute;
    inset: -7px;
    border-radius: 50%;
    opacity: 0;
    pointer-events: none;
  }
  .think .halo {
    opacity: 1;
    border: 2px solid rgb(255 99 99 / 0.7);
    animation: ripple 1.3s ease-out infinite;
  }
  .act .halo {
    opacity: 1;
    background: conic-gradient(from 0deg, transparent 0 55%, #ffd0c8 80%, #ff6363 100%);
    -webkit-mask: radial-gradient(circle, transparent 60%, #000 62%);
    mask: radial-gradient(circle, transparent 60%, #000 62%);
    animation: spin 0.9s linear infinite;
  }
  /* Commands waiting their turn. */
  .queued {
    position: absolute;
    top: -4px;
    right: -4px;
    min-width: 18px;
    height: 18px;
    padding: 0 5px;
    border-radius: 9px;
    background: var(--accent);
    color: #fff;
    font: 600 11px/18px var(--font-sans, sans-serif);
    text-align: center;
    pointer-events: none;
    box-shadow: 0 1px 4px rgb(0 0 0 / 0.35);
  }

  /* Listening: the blob swells and glows with your voice. */
  .listen .body {
    scale: calc(1 + var(--level, 0) * 0.22);
    transition:
      scale 0.08s linear,
      background 0.4s,
      box-shadow 0.4s;
  }
  .listen .halo {
    opacity: calc(0.35 + var(--level, 0) * 0.65);
    border: 3px solid rgb(255 99 99 / 0.8);
    scale: calc(1 + var(--level, 0) * 0.1);
    transition:
      scale 0.08s linear,
      opacity 0.08s linear;
  }
  .icon.live {
    color: #fff;
    background: var(--accent);
    border-color: transparent;
    animation: breathe 1.2s ease-in-out infinite;
  }
  @keyframes breathe {
    50% {
      box-shadow: 0 0 0 6px var(--accent-soft);
    }
  }
  .ask .body {
    background:
      radial-gradient(circle at 32% 28%, rgb(255 255 255 / 0.55), transparent 34%),
      linear-gradient(145deg, #ffd27a, #ffb547 50%, #e08a12);
    box-shadow:
      inset 0 -6px 12px rgb(120 60 0 / 0.4),
      inset 0 4px 8px rgb(255 255 255 / 0.35),
      0 0 0 6px rgb(255 181 71 / 0.25),
      0 3px 8px rgb(224 138 18 / 0.5);
    animation: wobble 0.9s ease-in-out infinite;
  }
  .flash-done .body {
    background:
      radial-gradient(circle at 32% 28%, rgb(255 255 255 / 0.55), transparent 34%),
      linear-gradient(145deg, #7af0c0, #3ddc97 50%, #13a06a);
  }
  .flash-bad .body {
    animation: shake 0.45s ease-in-out 2;
  }
  @keyframes ripple {
    from {
      transform: scale(0.85);
      opacity: 0.9;
    }
    to {
      transform: scale(1.1);
      opacity: 0;
    }
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @keyframes shake {
    0%,
    100% {
      translate: 0;
    }
    25% {
      translate: -4px 0;
    }
    75% {
      translate: 4px 0;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .body,
    .halo {
      animation: none !important;
    }
  }

  /* ---- The panel ---- */
  .panel {
    position: absolute;
    top: 10px;
    left: 76px;
    right: 6px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    animation: pop 0.28s cubic-bezier(0.2, 1.4, 0.4, 1);
    transform-origin: top left;
  }
  .left .panel {
    left: 6px;
    right: 76px;
    transform-origin: top right;
  }
  .up .panel {
    top: auto;
    bottom: 10px;
    flex-direction: column-reverse;
    transform-origin: bottom left;
  }
  .up.left .panel {
    transform-origin: bottom right;
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: scale(0.6);
    }
  }
  .entry {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 60px;
    padding: 0 8px 0 16px;
    background: rgb(15 13 14 / 0.95);
    border: 1px solid var(--border);
    border-radius: 30px;
    box-shadow: 0 3px 8px rgb(0 0 0 / 0.4);
  }
  .entry input {
    border: none;
    background: transparent;
    font-size: var(--fs-md);
    padding: 6px 2px;
  }
  .entry input:focus {
    outline: none;
    box-shadow: none;
  }
  .icon {
    flex: none;
    width: 40px;
    height: 40px;
    padding: 0;
    border-radius: 50%;
  }
  .card {
    margin: 0;
    padding: 10px 14px;
    border-radius: 16px;
    background: rgb(15 13 14 / 0.95);
    border: 1px solid var(--border);
    box-shadow: 0 3px 8px rgb(0 0 0 / 0.35);
  }
  .note {
    font-size: var(--fs-sm);
    line-height: 1.45;
    color: var(--text-dim);
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
  .note.error {
    color: var(--danger);
  }
  .cost {
    opacity: 0.7;
  }
  .confirm {
    display: flex;
    align-items: center;
    gap: 10px;
    border-color: #ffb547;
  }
  .confirm__text {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .confirm__text b,
  .confirm__text small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .confirm__text small {
    color: var(--text-dim);
  }
  .confirm button {
    min-height: 32px;
    padding: 0 var(--sp-3);
  }
  .ring {
    width: 28px;
    height: 28px;
    flex: none;
  }
  .ring circle {
    fill: none;
    stroke-width: 3;
  }
  .ring .track {
    stroke: var(--border);
  }
  .ring .bar {
    stroke: #ffb547;
    stroke-dasharray: 94;
    transform: rotate(-90deg);
    transform-origin: center;
    transition: stroke-dashoffset 0.1s linear;
  }
  .model {
    margin: 0 16px;
    font-size: 11px;
    color: var(--text-dim);
    opacity: 0.85;
    text-shadow: 0 1px 3px rgb(0 0 0 / 0.9);
  }
</style>
