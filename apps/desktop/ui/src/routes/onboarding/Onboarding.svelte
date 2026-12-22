<script lang="ts">
  /**
   * First-run setup: AI → What is sent → Permissions → Voice → Practice.
   * The order and gates live in `lib/onboardingFlow.ts`; the rules for who
   * receives data in `src-tauri/src/onboarding.rs`. Nothing is sent anywhere
   * before "I understand", and the backend refuses on its own too.
   */
  import { onMount, untrack } from 'svelte';
  import * as F from '../../lib/onboardingFlow';
  import { PLATFORMS, platformOf, profileFor, type Platform } from '../../lib/catalog';
  import LocalSpeech from '../../lib/components/LocalSpeech.svelte';
  import ModelPicker from '../../lib/components/ModelPicker.svelte';
  import CloudSpeech from '../../lib/components/CloudSpeech.svelte';
  import {
    api,
    errorText,
    onOnboardingGoto,
    type Check,
    type KeyCheck,
    type OnboardingInfo,
    type ProviderProfile,
    type Settings,
    type SetupChecks,
  } from '../../lib/ipc';

  let settings = $state<Settings | null>(null);
  let info = $state<OnboardingInfo | null>(null);
  let flow = $state<F.Flow>(F.start());
  let error = $state<string | null>(null);
  let busy = $state(false);
  let checks = $state<SetupChecks | null>(null);
  let checking = $state(false);

  // ---------- saving ----------
  // Like Settings: every change is saved shortly after. `flush` saves now.
  let loaded = false;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let pending = false;

  async function flush() {
    clearTimeout(saveTimer);
    pending = false;
    if (!settings) return;
    await api.saveSettings($state.snapshot(settings));
    info = await api.onboardingInfo();
  }

  $effect(() => {
    const snapshot = settings ? JSON.stringify($state.snapshot(settings)) : null;
    if (!snapshot || !loaded) return;
    pending = true;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      flush().catch((e) => (error = errorText(e)));
    }, 400);
  });

  /** Fresh settings (Settings may have changed them while this window was hidden). */
  async function reload() {
    if (pending) return;
    loaded = false;
    settings = await api.getSettings();
    info = await api.onboardingInfo();
    setTimeout(() => (loaded = true), 0);
  }

  const facts = $derived<F.Facts>({
    consentCovered: (info?.unaccepted.length ?? 1) === 0,
    permissionsGranted: allGranted(checks),
  });

  onMount(() => {
    (async () => {
      try {
        await reload();
        if (info && !info.onboarded) flow = F.resume(info.step, facts);
      } catch (e) {
        error = errorText(e);
      }
    })();
    const offGoto = onOnboardingGoto(async (step) => {
      await reload().catch(() => {});
      if (step === 'share') {
        returnTo = flow.step === 'share' ? null : flow.step;
        flow = F.jump(flow, 'share', facts);
      }
    });
    const onFocus = () => void reload().catch(() => {});
    window.addEventListener('focus', onFocus);
    return () => {
      void offGoto.then((f) => f());
      window.removeEventListener('focus', onFocus);
    };
  });

  // Remember the page, so a restart lands back on it.
  $effect(() => {
    const step = flow.step;
    untrack(() => {
      if (info && !info.onboarded) api.setOnboardingStep(step).catch(() => {});
    });
  });

  // ---------- moves ----------
  /** After agreeing to someone new from a later page, go back there. */
  let returnTo = $state<F.Step | null>(null);

  async function primary() {
    if (!settings || busy) return;
    error = null;
    busy = true;
    try {
      await flush();
      if (flow.step === 'share') {
        settings.consent = await api.acceptConsent();
        info = await api.onboardingInfo();
        if (returnTo) {
          const target = returnTo;
          returnTo = null;
          flow = F.jump(flow, target, facts);
          return;
        }
        await runChecks(false);
      }
      if (flow.step === 'voice' && !facts.consentCovered) {
        // Cloud voice adds a company: agree to it first.
        returnTo = 'practice';
        flow = F.jump(flow, 'share', facts);
        return;
      }
      const n = F.next(flow, facts);
      if (n === 'done') {
        await api.finishOnboarding();
        flow = F.start();
      } else if (n) {
        flow = n;
      }
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  function goBack() {
    const b = F.back(flow);
    if (b) flow = b;
  }

  async function skipStep() {
    await flush().catch(() => {});
    const s = F.skip(flow, facts);
    if (s) flow = s;
  }

  const primaryTitle = $derived(
    flow.step === 'share' ? 'I understand' : flow.step === 'practice' ? 'Done' : 'Continue',
  );
  const primaryEnabled = $derived(flow.step !== 'practice' || F.canFinish(flow, facts));

  function onKey(e: KeyboardEvent) {
    const typing = (e.target as HTMLElement)?.matches?.('input, textarea, select');
    if (e.key === 'Escape' && F.canGoBack(flow)) goBack();
    else if (e.key === 'Enter' && !typing && primaryEnabled) void primary();
  }

  // ---------- 1. AI ----------
  const featured = PLATFORMS.filter((p) => p.featured);
  const more = PLATFORMS.filter((p) => !p.featured);

  const active = $derived(settings?.profiles.find((p) => p.id === settings?.active_profile) ?? null);
  let keyHint = $state<string | null>(null);
  let keyDraft = $state('');
  let replacing = $state(false);
  let keyCheck = $state<KeyCheck | null>(null);
  let models = $state<string[]>([]);
  let modelWarning = $state<string | null>(null);

  $effect(() => {
    const id = active?.id;
    untrack(() => {
      keyHint = null;
      keyDraft = '';
      replacing = false;
      keyCheck = null;
      models = [];
      modelWarning = null;
      if (id)
        api
          .hasApiKey(id)
          .then((h) => (keyHint = h))
          .catch(() => {});
    });
  });

  const activePlatform = $derived(active ? platformOf(active) : null);

  /** The setup guide for the chosen platform: its own steps, or the usual three. */
  const guide = $derived.by(() => {
    const pl = activePlatform;
    if (!pl) return [];
    if (pl.steps) return pl.steps;
    return [
      pl.keyAt ? `Open ${pl.keyAt}, sign in and create an API key.` : 'Start the server.',
      pl.keyAt ? 'Paste the key below and press Check and save.' : 'Paste a key only if your server needs one.',
      'Press Find models and pick a model that can see images (vision).',
    ];
  });
  let keyPageNote = $state<string | null>(null);
  async function openKeyPage() {
    const url = activePlatform?.keyUrl;
    if (!url) return;
    keyPageNote = null;
    try {
      await api.openKeyPage(url);
      keyPageNote = 'Opened in your browser. Come back here with the key.';
    } catch (e) {
      keyPageNote = errorText(e);
    }
  }
  async function useRecommended() {
    const m = activePlatform?.model;
    if (m) await chooseModel(m);
  }

  /** Use a platform: its saved profile if there is one, else a new one. */
  function pick(pl: Platform) {
    if (!settings) return;
    let p: ProviderProfile | undefined = settings.profiles.find((x) => platformOf(x).id === pl.id);
    if (!p) {
      p = profileFor(pl, new Set(settings.profiles.map((x) => x.id)));
      settings.profiles.push(p);
    }
    settings.active_profile = p.id;
  }

  async function checkKey() {
    if (!active || !keyDraft.trim()) return;
    busy = true;
    keyCheck = null;
    try {
      await flush();
      keyCheck = await api.checkAndSaveKey(active.id, keyDraft);
      if (keyCheck.verdict === 'valid') {
        models = keyCheck.models;
        keyDraft = '';
        replacing = false;
        keyHint = await api.hasApiKey(active.id);
      }
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  async function saveUnchecked() {
    if (!active || !keyDraft.trim()) return;
    try {
      await api.setApiKey(active.id, keyDraft);
      keyDraft = '';
      replacing = false;
      keyHint = await api.hasApiKey(active.id);
      keyCheck = { verdict: 'valid', message: 'Saved without checking.', models: [] };
    } catch (e) {
      error = errorText(e);
    }
  }

  /** List the models (and check the chosen one can see images). */
  async function findModels() {
    if (!active) return;
    busy = true;
    modelWarning = null;
    try {
      await flush();
      const r = await api.testConnection(active.id);
      models = r.models;
      modelWarning = r.warning;
      if (!active.model && models.length) active.model = models[0] ?? '';
    } catch (e) {
      modelWarning = errorText(e);
    } finally {
      busy = false;
    }
  }

  async function chooseModel(m: string) {
    if (!active) return;
    active.model = m;
    await findModels();
  }

  // ---------- 2b. Permissions ----------

  function allGranted(c: SetupChecks | null): boolean {
    return !!c && [c.screen, c.control, c.microphone, c.elements].every((x) => x.ok === true);
  }

  async function runChecks(screen: boolean) {
    checking = true;
    try {
      checks = await api.checkSetup(screen);
    } catch (e) {
      error = errorText(e);
    } finally {
      checking = false;
    }
  }

  $effect(() => {
    if (flow.step === 'permissions' && !checks) untrack(() => void runChecks(false));
  });

  const rows = $derived(
    checks
      ? ([
          { id: 'screen', icon: '▢', name: 'See your screen', why: 'So it knows where to click.', c: checks.screen },
          { id: 'control', icon: '☝', name: 'Move the mouse and type', why: 'Presses buttons and types for you. Stops the moment you touch the mouse.', c: checks.control },
          { id: 'microphone', icon: '🎙', name: 'Hear you', why: 'Only while you talk to Kairo.', c: checks.microphone },
          { id: 'elements', icon: '☰', name: 'Read buttons and labels', why: 'From the window in front, so it picks the right chat, not a guess.', c: checks.elements },
        ] as { id: string; icon: string; name: string; why: string; c: Check }[])
      : [],
  );
  const firstOpen = $derived(rows.findIndex((r) => r.c.ok !== true));
  const grantedCount = $derived(rows.filter((r) => r.c.ok === true).length);

  async function fix(id: string) {
    if (!settings) return;
    if (id === 'elements') {
      settings.read_screen_elements = true;
      await flush();
    }
    await runChecks(id === 'screen');
  }

  // ---------- 3. Voice ----------
  const shortcut = $derived(settings ? pretty(settings.hotkey) : []);
  const killKeys = $derived(settings ? pretty(settings.kill_switch) : []);

  function pretty(combo: string): string[] {
    return combo
      .split('+')
      .map((k) => k.trim())
      .filter(Boolean)
      .map((k) => (k.charAt(0).toUpperCase() + k.slice(1)))
      .map((k) => (k === 'Escape' ? 'Esc' : k));
  }

  // ---------- Practice ----------
  type Phase = 'idle' | 'asked' | 'clickField' | 'typing' | 'pressSearch' | 'done';
  const script: Phase[] = ['asked', 'clickField', 'typing', 'pressSearch', 'done'];
  const caption: Record<Phase, string> = {
    idle: 'Watch it search a practice app.',
    asked: 'You said: find Asha in the directory.',
    clickField: 'Clicking the search box',
    typing: 'Typing Asha',
    pressSearch: 'Pressing Search',
    done: 'Done. Your own pointer never moved.',
  };
  let phase = $state<Phase>('idle');
  let guideTimer: ReturnType<typeof setTimeout> | undefined;
  const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  function runGuide() {
    clearTimeout(guideTimer);
    let i = 0;
    const tick = () => {
      phase = script[i++] ?? 'done';
      if (i < script.length) guideTimer = setTimeout(tick, reduceMotion ? 700 : 1100);
    };
    tick();
  }
  const guideRunning = $derived(phase !== 'idle' && phase !== 'done');

  // ---------- copy ----------
  const copy = $derived.by(() => {
    switch (flow.step) {
      case 'agent':
        return { title: 'Pick your AI', sub: 'It plans every step. Kairo uses your own key, kept in your system keyring, never in a file.' };
      case 'share':
        return { title: 'What is sent, and to whom', sub: 'Nothing leaves your computer until you agree.' };
      case 'permissions':
        return allGranted(checks)
          ? { title: 'All allowed', sub: 'Kairo can see, hear and act. Nothing more to do here.' }
          : { title: 'Let Kairo see, hear and act', sub: 'Allowed ones fold away. Nothing found here leaves your computer.' };
      case 'voice':
        return { title: 'Talk to it', sub: 'Pick where your voice becomes text. Answers always appear on screen too.' };
      default:
        return { title: 'Try it safely', sub: 'Optional. A practice app, right here: nothing on your computer is touched.' };
    }
  });

  const position = $derived.by(() => {
    const t = F.tabOf(flow.step);
    if (!t) return 'Practice, optional';
    return `Step ${F.TABS.findIndex((x) => x.id === t) + 1} of ${F.TABS.length}`;
  });
  const tabIndex = $derived(F.TABS.findIndex((x) => x.id === F.tabOf(flow.step)));
</script>

<svelte:window onkeydown={onKey} />

<main>
  <header>
    <span class="brand">Kairo</span>
    <nav aria-label="Setup progress: {position}">
      {#each F.TABS as t, i (t.id)}
        {@const current = tabIndex === i}
        {@const done = tabIndex === -1 || i < tabIndex}
        <span class="pill" class:current aria-current={current ? 'step' : undefined}>
          {#if done && !current}✓{:else}{i + 1}{/if}
          {t.name}
        </span>
      {/each}
    </nav>
  </header>

  {#if settings && info}
    <div class="page">
      <h1>{copy.title}</h1>
      <p class="sub">{copy.sub}</p>

      {#if flow.step === 'agent'}
        <div class="cards" role="radiogroup" aria-label="AI platform">
          {#each featured as k (k.id)}
            {@const on = activePlatform?.id === k.id}
            <button
              type="button"
              class="card"
              class:on
              role="radio"
              aria-checked={on}
              onclick={() => pick(k)}
            >
              <b>{k.name}</b>
              <span>{k.note}</span>
            </button>
          {/each}
        </div>
        <label class="more">
          More platforms: OpenRouter, Groq, xAI, Mistral, DeepSeek, Together, Fireworks, LM Studio, vLLM
          <select
            value={activePlatform && !activePlatform.featured ? activePlatform.id : ''}
            onchange={(e) => {
              const pl = PLATFORMS.find((x) => x.id === e.currentTarget.value);
              if (pl) pick(pl);
            }}
          >
            <option value="" disabled>Choose a platform…</option>
            {#each more as k (k.id)}<option value={k.id}>{k.name}: {k.note}</option>{/each}
          </select>
        </label>
        <p class="dim">Kairo Cloud (no keys at all) is coming soon.</p>

        {#if active}
          <div class="panel">
            <section class="guide" aria-label="How to set up {activePlatform?.name}">
              <b>How to set up {activePlatform?.name}</b>
              <ol>
                {#each guide as step, i (i)}<li>{step}</li>{/each}
              </ol>
              {#if activePlatform?.keyUrl}
                <span class="row">
                  <button type="button" onclick={openKeyPage}>
                    Open {activePlatform.keyUrl.replace('https://', '')}
                  </button>
                  {#if keyPageNote}<span class="dim" role="status">{keyPageNote}</span>{/if}
                </span>
              {/if}
            </section>
            {#if active.kind === 'open_ai_compatible'}
              <label>
                Server address
                <input
                  bind:value={active.base_url}
                  placeholder="https://integrate.api.nvidia.com/v1 or http://localhost:11434/v1"
                />
              </label>
            {/if}

            {#if keyHint && !replacing}
              <p class="okline">
                ✓ Key saved in your keyring ({keyHint})
                <button type="button" class="link" onclick={() => (replacing = true)}>Replace</button>
              </p>
            {:else}
              <label>
                API key {activePlatform?.keyAt ? '' : '(only if your server needs one)'}
                <span class="row">
                  <input
                    type="password"
                    autocomplete="off"
                    placeholder="Paste your {active.name} key"
                    bind:value={keyDraft}
                    onkeydown={(e) => e.key === 'Enter' && checkKey()}
                  />
                  <button type="button" disabled={!keyDraft.trim() || busy} onclick={checkKey}
                    >{busy ? 'Checking…' : 'Check and save'}</button
                  >
                </span>
              </label>
            {/if}
            {#if keyCheck}
              <p class={keyCheck.verdict === 'valid' ? 'okline' : 'warn'} role="status">
                {keyCheck.message}
                {#if keyCheck.verdict === 'unreachable' && keyDraft.trim()}
                  <button type="button" class="link" onclick={saveUnchecked}>Save without checking</button>
                {/if}
              </p>
            {/if}

            <div class="model-field">
              <span>Model</span>
              <span class="row">
                {#if models.length}
                  <ModelPicker {models} value={active.model} onpick={(m) => void chooseModel(m)} />
                {:else}
                  <input bind:value={active.model} placeholder="Press Find models" aria-label="Model" />
                {/if}
                <button type="button" disabled={busy} onclick={findModels}>Find models</button>
              </span>
            </div>
            {#if activePlatform?.model && active.model !== activePlatform.model}
              <p class="dim">
                Recommended: <b>{activePlatform.model}</b>, the model Kairo is tested with.
                <button type="button" class="link" disabled={busy} onclick={useRecommended}>Use it</button>
              </p>
            {:else if activePlatform?.model}
              <p class="okline">✓ Using the recommended model.</p>
            {/if}
            {#if modelWarning}<p class="warn" role="alert">{modelWarning}</p>{/if}
            <p class="data">
              {info.recipients.length
                ? `Data goes to ${info.recipients.join(' and ')}`
                : 'Data stays on this computer'}
            </p>
          </div>
        {/if}
      {:else if flow.step === 'share'}
        {#if info.unaccepted.length && settings.consent.length}
          <p class="new" role="alert">⚠ New: Kairo would now also send to {info.unaccepted.join(' and ')}.</p>
        {/if}
        <blockquote>{info.disclosure}</blockquote>
        <label class="switch">
          <input type="checkbox" bind:checked={settings.read_screen_elements} />
          <span>
            <b>Read buttons and labels on screen</b>
            <small>Kairo clicks the right thing far more often. Password fields are never read.</small>
          </span>
        </label>
        <ul class="safety">
          <li>Risky steps (send, delete, buy, passwords) wait for your OK.</li>
          <li>Apps you block in Settings → Safety are never touched.</li>
          <li>A spending limit per task stops runaway costs.</li>
        </ul>
      {:else if flow.step === 'permissions'}
        {#if !checks}
          <p class="dim">{checking ? 'Checking what Kairo may do here…' : ''}</p>
        {:else}
          <div class="perms">
            {#each rows as r, i (r.id)}
              {#if r.c.ok === true}
                <div class="perm done">
                  <span class="icon" aria-hidden="true">{r.icon}</span>
                  <b>{r.name}</b>
                  <span class="ok">Allowed</span>
                </div>
              {:else}
                <div class="perm" class:current={i === firstOpen}>
                  <span class="icon big" aria-hidden="true">{r.icon}</span>
                  <span class="text">
                    <b>{r.name}</b>
                    <small>{r.why}</small>
                    <small class="note">{r.c.note}</small>
                  </span>
                  <span class="state">{r.c.ok === false ? 'Not yet' : i === firstOpen ? 'Next' : 'Ask later'}</span>
                  <button
                    type="button"
                    class:primary={i === firstOpen}
                    disabled={checking}
                    onclick={() => fix(r.id)}
                    >{r.id === 'elements' && r.c.ok === false ? 'Turn on' : 'Check'}</button
                  >
                </div>
              {/if}
            {/each}
          </div>
          {#if grantedCount < 4}
            <p class="dim">
              Not now? Continue, and fix these later. {info.display === 'wayland'
                ? 'On Wayland your desktop asks the first time Kairo looks or acts: choose Allow and Remember.'
                : ''}
            </p>
          {/if}
        {/if}
      {:else if flow.step === 'voice'}
        <label class="switch">
          <input type="checkbox" bind:checked={settings.voice_enabled} />
          <span><b>Talk to Kairo</b><small>Off: you type instead. You can turn it on later.</small></span>
        </label>

        {#if settings.voice_enabled}
          <div class="seg" role="radiogroup" aria-label="How you talk">
            <label class:on={settings.voice_mode === 'hold'}>
              <input type="radio" value="hold" bind:group={settings.voice_mode} />
              <b>Hold to talk</b><small>Hold {settings.hotkey} while you speak: Kairo starts as soon as you pause. Recommended: only you are heard.</small>
            </label>
            <label class:on={settings.voice_mode === 'live'}>
              <input type="radio" value="live" bind:group={settings.voice_mode} />
              <b>Live</b><small>Tap {settings.hotkey} once, then just talk. Best in a quiet room: it hears everyone.</small>
            </label>
          </div>

          <h2>Speech to text</h2>
          <div class="seg" role="radiogroup" aria-label="Where speech becomes text">
            <label class:on={settings.voice_engine === 'local'}>
              <input type="radio" value="local" bind:group={settings.voice_engine} />
              <b>On this PC</b><small>Recommended. Private and free: your voice never leaves this computer.</small>
            </label>
            <label class:on={settings.voice_engine === 'provider'}>
              <input type="radio" value="provider" bind:group={settings.voice_engine} />
              <b>Cloud</b><small>No download. Your voice goes to your provider's speech-to-text.</small>
            </label>
          </div>

          {#if settings.voice_engine === 'local'}
            <LocalSpeech bind:settings />
            <p class="dim">Nothing downloads until you press Download (you can carry on while it downloads). Small is quick and accurate on most laptops.</p>
          {:else}
            <CloudSpeech bind:settings {flush} />
          {/if}

          <label class="lang">
            Languages you speak: en, hi means English and Hindi. One code, such as en, is quickest; auto means any language
            <input bind:value={settings.voice_language} placeholder="en, hi" maxlength="24" />
          </label>

          <label class="switch">
            <input type="checkbox" bind:checked={settings.noise_reduction} />
            <span><b>Reduce background noise</b><small>Takes out fans, traffic and typing before Kairo listens. Runs on this computer.</small></span>
          </label>

          <label class="switch">
            <input type="checkbox" bind:checked={settings.voice_near_only} />
            <span><b>Ignore far-away voices</b><small>Learns how loud you are and ignores speech much quieter than you.</small></span>
          </label>

        {/if}
      {:else}
        <div class="stage" aria-hidden="true">
          <div class="app">
            <div class="bar">Directory</div>
            <div class="search">
              <span class="field" class:focus={phase !== 'idle' && phase !== 'asked'}
                >{phase === 'typing' || phase === 'pressSearch' || phase === 'done' ? 'Asha' : 'Search people'}</span
              >
              <span class="go" class:press={phase === 'pressSearch'}>Search</span>
            </div>
            <ul>
              {#each ['Arjun Mehta', 'Asha Rao', 'Dev Kapoor'] as n (n)}
                <li class:hit={phase === 'done' && n === 'Asha Rao'} class:hide={phase === 'done' && n !== 'Asha Rao'}>
                  {n}
                </li>
              {/each}
            </ul>
          </div>
          <span class="ghost {phase}"></span>
        </div>
        <div class="row">
          <button type="button" disabled={guideRunning} onclick={runGuide}
            >▶ {phase === 'idle' ? 'Show me' : 'Run again'}</button
          >
          <span class="dim" aria-live="polite">{caption[phase]}</span>
        </div>
        <ul class="safety big">
          <li>
            {#each killKeys as k, i (i)}<kbd>{k}</kbd>{/each}
            <span>stops everything, any time.</span>
          </li>
          <li>
            <span class="lead">🖐</span>
            <span
              >{info.display === 'wayland'
                ? 'It asks first before sends, deletes, purchases and passwords.'
                : 'Move your mouse to take over: Kairo stops at once. It asks first before sends, deletes, purchases and passwords.'}</span
            >
          </li>
          <li>
            {#each shortcut as k, i (i)}<kbd>{k}</kbd>{/each}
            <span>opens Kairo from any app{settings.voice_enabled ? ', and starts listening' : ''}.</span>
          </li>
        </ul>
        {#if !F.canFinish(flow, facts)}<p class="warn">Agree to what is sent first.</p>{/if}
      {/if}

      {#if error}<p class="warn" role="alert">{error}</p>{/if}
    </div>

    <footer>
      {#if F.canGoBack(flow)}<button type="button" class="text" onclick={goBack}>‹ Back</button>{/if}
      <span class="spacer"></span>
      {#if flow.step === 'permissions' && checks}<span class="dim">{grantedCount} of 4 allowed</span>{/if}
      {#if F.canSkip(flow)}<button type="button" class="text" onclick={skipStep}>Skip</button>{/if}
      <button type="button" class="primary" disabled={!primaryEnabled || busy} onclick={primary}
        >{primaryTitle}</button
      >
    </footer>
  {:else if error}
    <p class="warn page">{error}</p>
  {/if}
</main>

<style>
  main {
    height: 100vh;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--sp-5) var(--sp-8) var(--sp-2);
  }
  .brand {
    font-weight: 750;
    font-size: var(--fs-lg);
    letter-spacing: -0.02em;
  }
  nav {
    display: flex;
    gap: 2px;
    padding: 3px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--bg-raised);
  }
  .pill {
    padding: 5px 14px;
    border-radius: 999px;
    font-size: var(--fs-sm);
    font-weight: 550;
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }
  .pill.current {
    background: var(--accent);
    color: #fff;
    font-weight: 600;
  }
  .page {
    flex: 1;
    overflow-y: auto;
    padding: var(--sp-4) var(--sp-10) var(--sp-5);
    display: flex;
    flex-direction: column;
    gap: var(--sp-4);
  }
  h1 {
    margin: 0;
    font-size: var(--fs-2xl);
    font-weight: 750;
    letter-spacing: -0.025em;
  }
  h2 {
    margin: var(--sp-2) 0 0;
    font-size: var(--fs-xs);
    font-weight: 650;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-faint);
  }
  .sub {
    margin: calc(-1 * var(--sp-2)) 0 var(--sp-2);
    color: var(--text-dim);
    font-size: var(--fs-md);
    line-height: 1.5;
    max-width: 58ch;
  }
  footer {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    padding: var(--sp-4) var(--sp-10);
    border-top: 1px solid var(--border);
    background: var(--bg);
  }
  footer .primary {
    min-width: 120px;
    min-height: 40px;
    font-size: var(--fs-base);
  }
  .spacer {
    flex: 1;
  }
  .text {
    background: none;
    border: none;
    color: var(--text-dim);
  }
  .text:hover:not(:disabled) {
    background: var(--bg-raised);
    color: var(--text);
  }
  .cards {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-3);
  }
  .card {
    display: grid;
    gap: var(--sp-1);
    align-content: start;
    text-align: left;
    padding: var(--sp-4);
    border-radius: var(--radius);
    min-height: 84px;
    font-weight: 400;
  }
  .card b {
    font-size: var(--fs-md);
    font-weight: 650;
  }
  .card span {
    font-size: var(--fs-sm);
    line-height: 1.45;
    color: var(--text-dim);
  }
  .card.on {
    border: 2px solid var(--accent);
    background: var(--accent-soft);
  }
  .more select {
    color: var(--text);
  }
  .panel {
    display: grid;
    gap: var(--sp-4);
    padding: var(--sp-5);
    border-radius: var(--radius-lg);
    background: var(--bg-raised);
    border: 1px solid var(--border);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text-dim);
  }
  .row {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .row input {
    flex: 1;
  }
  .guide {
    display: grid;
    gap: var(--sp-2);
    padding: var(--sp-3) var(--sp-4);
    border-radius: var(--radius);
    background: var(--accent-soft);
    font-size: var(--fs-sm);
  }
  .guide ol {
    margin: 0;
    padding-left: 1.3em;
    display: grid;
    gap: var(--sp-1);
    line-height: 1.45;
    color: var(--text-dim);
  }
  .okline {
    margin: 0;
    color: var(--ok);
    font-size: var(--fs-sm);
  }
  .warn {
    margin: 0;
    color: var(--danger);
    font-size: var(--fs-sm);
  }
  .new {
    margin: 0;
    font-weight: 600;
  }
  .dim {
    margin: 0;
    color: var(--text-dim);
    font-size: var(--fs-sm);
  }
  .data {
    margin: 0;
    font-weight: 600;
    font-size: var(--fs-sm);
  }
  .link {
    background: none;
    border: none;
    min-height: 0;
    padding: 0 0 0 var(--sp-2);
    color: var(--accent);
  }
  blockquote {
    margin: 0;
    padding: var(--sp-5) var(--sp-5) var(--sp-5) var(--sp-6);
    border-radius: var(--radius-lg);
    background: var(--bg-raised);
    border-left: 4px solid var(--accent);
    font-size: var(--fs-lg);
    font-weight: 450;
    line-height: 1.55;
    user-select: text;
  }
  .switch {
    flex-direction: row;
    align-items: flex-start;
    gap: var(--sp-3);
    padding: var(--sp-3) var(--sp-4);
    border-radius: var(--radius);
    border: 1px solid var(--border);
    background: var(--bg-raised);
    color: var(--text);
  }
  .switch input {
    width: auto;
    margin-top: 3px;
  }
  .switch span,
  .seg label {
    display: grid;
    gap: 2px;
  }
  small {
    color: var(--text-dim);
    font-size: var(--fs-sm);
    font-weight: 400;
    line-height: 1.45;
  }
  .safety {
    margin: 0;
    padding-left: 18px;
    color: var(--text-dim);
    font-size: var(--fs-sm);
    display: grid;
    gap: 4px;
  }
  .safety.big {
    list-style: none;
    padding: 0;
    color: var(--text);
    font-weight: 600;
    gap: 8px;
  }
  .safety.big li {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .lead {
    width: 24px;
  }
  kbd {
    font: inherit;
    font-size: var(--fs-xs);
    padding: 2px 8px;
    border: 1px solid var(--border);
    border-bottom-width: 2px;
    border-radius: 6px;
    background: var(--bg-raised);
  }
  .perms {
    display: grid;
    gap: 8px;
  }
  .perm {
    display: flex;
    align-items: center;
    gap: var(--sp-4);
    padding: var(--sp-4);
    border-radius: var(--radius-lg);
    background: var(--bg-raised);
    border: 1px solid var(--border);
  }
  .perm.current {
    border: 2px solid var(--accent);
  }
  .perm.done {
    padding: 8px 14px;
    border-color: var(--ok);
  }
  .perm .text {
    flex: 1;
    display: grid;
    gap: 2px;
  }
  .note {
    color: var(--text);
  }
  .icon {
    width: 28px;
    text-align: center;
  }
  .icon.big {
    font-size: 18px;
  }
  .perm.done b {
    flex: 1;
  }
  .ok {
    color: var(--ok);
    font-size: var(--fs-xs);
  }
  .state {
    font-size: var(--fs-xs);
    color: var(--text-dim);
  }
  .seg {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-3);
  }
  .seg b,
  .switch b {
    font-size: var(--fs-base);
    font-weight: 600;
    color: var(--text);
  }
  .seg label {
    padding: var(--sp-3) var(--sp-4);
    border-radius: var(--radius);
    font-weight: 400;
    border: 1px solid var(--border);
    background: var(--bg-raised);
    color: var(--text);
    cursor: pointer;
  }
  .seg label.on {
    border: 2px solid var(--accent);
    background: var(--accent-soft);
  }
  .seg input {
    position: absolute;
    opacity: 0;
    pointer-events: none;
  }
  .lang {
    margin-top: 4px;
  }
  /* Practice stage: a pretend app, a pretend pointer. Nothing real moves. */
  .stage {
    position: relative;
    height: 170px;
    border-radius: 14px;
    background: linear-gradient(160deg, #2a1d22, #141113);
    overflow: hidden;
  }
  .app {
    position: absolute;
    left: 40px;
    top: 16px;
    width: 300px;
    border-radius: 10px;
    background: #f4f1ee;
    color: #222;
    font-size: var(--fs-xs);
    overflow: hidden;
  }
  .app .bar {
    padding: 5px 10px;
    background: #e4dfdb;
    font-weight: 600;
  }
  .search {
    display: flex;
    gap: 6px;
    padding: 8px 10px;
  }
  .field {
    flex: 1;
    padding: 3px 6px;
    border: 1px solid #ccc;
    border-radius: 5px;
    color: #888;
  }
  .field.focus {
    border-color: var(--accent);
    color: #222;
  }
  .go {
    padding: 3px 8px;
    border-radius: 5px;
    background: #ddd;
  }
  .go.press {
    background: var(--accent);
    color: #fff;
  }
  .app ul {
    margin: 0;
    padding: 0 10px 8px;
    list-style: none;
  }
  .app li {
    padding: 3px 0;
    transition: opacity 0.3s;
  }
  .app li.hide {
    opacity: 0.2;
  }
  .app li.hit {
    font-weight: 700;
    color: var(--accent);
  }
  .ghost {
    position: absolute;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    border: 3px solid var(--accent);
    box-shadow: 0 0 12px var(--accent);
    left: 420px;
    top: 120px;
    transition:
      left 0.8s cubic-bezier(0.2, 0.8, 0.2, 1),
      top 0.8s cubic-bezier(0.2, 0.8, 0.2, 1);
  }
  .ghost.clickField,
  .ghost.typing {
    left: 140px;
    top: 52px;
  }
  .ghost.pressSearch {
    left: 300px;
    top: 52px;
  }
  .ghost.done {
    left: 110px;
    top: 105px;
  }
  @media (prefers-reduced-motion: reduce) {
    .ghost {
      transition: none;
    }
  }
  .model-field {
    display: grid;
    gap: 6px;
  }
  .model-field .row {
    align-items: flex-start;
  }
</style>
