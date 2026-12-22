<script lang="ts">
  /**
   * Settings window: AI providers & API keys, shortcuts, safety, privacy.
   * API keys go straight to the OS keyring through `set_api_key`; this page
   * never keeps them after saving and only ever shows a hint like "…a1b2".
   */
  import { onMount } from 'svelte';
  import LocalSpeech from '../../lib/components/LocalSpeech.svelte';
  import ModelPicker from '../../lib/components/ModelPicker.svelte';
  import CloudSpeech from '../../lib/components/CloudSpeech.svelte';
  import { PLATFORMS, platformOf, profileFor } from '../../lib/catalog';
  import {
    api,
    errorText,
    type ProviderProfile,
    type Settings as SettingsData,
  } from '../../lib/ipc';

  let settings = $state<SettingsData | null>(null);
  let selectedId = $state<string | null>(null);
  let keyDraft = $state('');
  let keyHint = $state<string | null>(null);
  let models = $state<string[]>([]);
  let status = $state<{ kind: 'ok' | 'error' | 'info'; text: string } | null>(null);
  let testing = $state(false);

  const selected = $derived(settings?.profiles.find((p) => p.id === selectedId) ?? null);
  const selectedPlatform = $derived(selected ? platformOf(selected) : null);

  // Save automatically shortly after any change, so nothing picked here is ever lost.
  let loaded = false;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let pending = false;
  let savedNote = $state<string | null>(null);
  $effect(() => {
    const snapshot = settings ? JSON.stringify($state.snapshot(settings)) : null;
    if (!snapshot || !loaded) return;
    pending = true;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(async () => {
      pending = false;
      try {
        await api.saveSettings(JSON.parse(snapshot));
        savedNote = 'Saved';
        setTimeout(() => (savedNote = null), 1500);
      } catch (e) {
        status = { kind: 'error', text: errorText(e) };
      }
    }, 500);
  });

  /** Save now (cloud voice asks the server, which reads the saved profile). */
  async function flush() {
    clearTimeout(saveTimer);
    pending = false;
    if (settings) await api.saveSettings($state.snapshot(settings));
  }

  /** Fresh settings: setup may have changed them while this window was hidden. */
  async function reload() {
    if (pending) return;
    loaded = false;
    settings = await api.getSettings();
    if (!settings.profiles.some((p) => p.id === selectedId))
      selectedId = settings.active_profile ?? settings.profiles[0]?.id ?? null;
    setTimeout(() => (loaded = true), 0);
  }

  onMount(() => {
    reload().catch((e) => (status = { kind: 'error', text: errorText(e) }));
    const onFocus = () => void reload().catch(() => {});
    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  });

  // Load the key hint whenever the selected profile changes.
  $effect(() => {
    const id = selectedId;
    keyHint = null;
    models = [];
    keyDraft = '';
    if (id)
      api
        .hasApiKey(id)
        .then((h) => (keyHint = h))
        .catch(() => {});
  });

  function addPlatform(id: string) {
    const pl = PLATFORMS.find((x) => x.id === id);
    if (!settings || !pl) return;
    const p = profileFor(pl, new Set(settings.profiles.map((x) => x.id)));
    settings.profiles.push(p);
    settings.active_profile ??= p.id;
    selectedId = p.id;
  }

  function removeSelected() {
    if (!settings || !selected) return;
    const id = selected.id;
    api.deleteApiKey(id).catch(() => {});
    settings.profiles = settings.profiles.filter((p) => p.id !== id);
    if (settings.active_profile === id) settings.active_profile = settings.profiles[0]?.id ?? null;
    selectedId = settings.profiles[0]?.id ?? null;
  }

  async function save() {
    if (!settings) return;
    try {
      await api.saveSettings($state.snapshot(settings));
      status = { kind: 'ok', text: 'Saved.' };
    } catch (e) {
      status = { kind: 'error', text: errorText(e) };
    }
  }

  let shortcutNote = $state<{ kind: 'ok' | 'error'; text: string } | null>(null);

  /** Save a shortcut once it is fully typed. Kairo refuses one it can't use: put the old one back. */
  async function setShortcut(which: 'hotkey' | 'kill_switch', box: HTMLInputElement) {
    if (!settings) return;
    const old = settings[which];
    const keys = box.value.trim().toLowerCase();
    if (keys === old) return void (box.value = old);
    try {
      await api.saveSettings({ ...$state.snapshot(settings), [which]: keys });
      settings[which] = keys;
      box.value = keys;
      shortcutNote = { kind: 'ok', text: `Saved. ${keys} works now.` };
    } catch (e) {
      box.value = old;
      shortcutNote = { kind: 'error', text: errorText(e) };
    }
  }

  async function saveKey() {
    if (!selected || !keyDraft.trim()) return;
    try {
      await api.setApiKey(selected.id, keyDraft);
      keyDraft = '';
      keyHint = await api.hasApiKey(selected.id);
      status = { kind: 'ok', text: 'Key saved in your system keyring.' };
    } catch (e) {
      status = { kind: 'error', text: errorText(e) };
    }
  }

  async function test() {
    if (!selected) return;
    testing = true;
    status = { kind: 'info', text: 'Checking…' };
    try {
      await save(); // the backend reads the saved profile
      const result = await api.testConnection(selected.id);
      models = result.models;
      status = result.warning
        ? { kind: 'error', text: result.warning }
        : { kind: 'ok', text: `Connected. ${models.length} models available.` };
    } catch (e) {
      status = { kind: 'error', text: errorText(e) };
    } finally {
      testing = false;
    }
  }

  const lines = (xs: string[]) => xs.join('\n');
  const unlines = (s: string) =>
    s
      .split('\n')
      .map((x) => x.trim())
      .filter(Boolean);
</script>

<main>
  <header>
    <h1>Settings</h1>
    <span class="saved" aria-live="polite">{savedNote ?? 'Changes save automatically'}</span>
    <button type="button" onclick={() => api.openOnboarding()}>Run setup again</button>
  </header>

  {#if status}
    <p class="status {status.kind}" role="status">{status.text}</p>
  {/if}

  {#if settings}
    <section>
      <h2>AI provider</h2>
      <p class="help">
        Kairo uses <b>your own</b> API key. It's stored in your system keyring, never in a file.
      </p>

      <div class="providers">
        <ul>
          {#each settings.profiles as p (p.id)}
            <li>
              <button class:selected={p.id === selectedId} onclick={() => (selectedId = p.id)}>
                {p.name}
                {#if p.id === settings.active_profile}<span class="tag">active</span>{/if}
              </button>
            </li>
          {/each}
        </ul>
        <div class="add">
          <select
            value=""
            aria-label="Add an AI platform"
            onchange={(e) => {
              addPlatform(e.currentTarget.value);
              e.currentTarget.value = '';
            }}
          >
            <option value="" disabled>+ Add an AI platform…</option>
            {#each PLATFORMS as k (k.id)}<option value={k.id}>{k.name}: {k.note}</option>{/each}
          </select>
        </div>
      </div>

      {#if selected}
        <div class="grid">
          <label>Name <input bind:value={selected.name} /></label>

          {#if selected.kind !== 'anthropic' && selected.kind !== 'open_ai'}
            <label
              >Base URL <input
                bind:value={selected.base_url}
                placeholder="http://localhost:11434/v1"
              /></label
            >
          {/if}

          <label>
            API key {keyHint ? `(saved ${keyHint})` : '(none saved)'}
            <span class="row">
              <input
                type="password"
                bind:value={keyDraft}
                placeholder="Paste a new key"
                autocomplete="off"
              />
              <button onclick={saveKey} disabled={!keyDraft.trim()}>Save key</button>
            </span>
          </label>
          {#if selectedPlatform?.keyUrl}
            <p class="hint">
              Get a key:
              <button type="button" class="link" onclick={() => selectedPlatform?.keyUrl && api.openKeyPage(selectedPlatform.keyUrl).catch(() => {})}>
                {selectedPlatform.keyUrl.replace('https://', '')}
              </button>
              {#if selectedPlatform.model}· Recommended model: <b>{selectedPlatform.model}</b>{/if}
            </p>
          {/if}

          {#if selected.kind === 'open_ai_compatible'}
            <label>
              Coordinates
              <select bind:value={selected.coordinates}>
                <option value="auto">Auto (Qwen3-VL and Gemini → 0–1000 grid, others → pixels)</option>
                <option value="pixels">Pixels of the screenshot</option>
                <option value="grid1000">0–1000 grid</option>
              </select>
            </label>
          {/if}

          <div class="model-field">
            <span>Model</span>
            <span class="row">
              {#if models.length}
                <ModelPicker {models} value={selected.model} onpick={(m) => { if (selected) selected.model = m; }} />
              {:else}
                <input
                  bind:value={selected.model}
                  placeholder="Click “Test” to list models"
                  aria-label="Model"
                />
              {/if}
              <button onclick={test} disabled={testing}>Test</button>
            </span>
          </div>

          <label>
            Mode
            <select bind:value={selected.mode}>
              <option value="turn">Turn by turn (works everywhere)</option>
              <option value="streaming" disabled={selected.kind !== 'open_ai'}
                >Live streaming (OpenAI Realtime)</option
              >
            </select>
          </label>
          {#if selected.mode === 'streaming'}
            <p class="help">
              Keeps one live connection open for the whole task, so each step starts faster. Pick
              a Realtime model such as gpt-realtime (Test lists them).
            </p>
          {/if}

          <label>
            Spending limit per session (USD)
            <input type="number" min="0" step="0.5" bind:value={selected.session_budget_usd} />
          </label>
        </div>

        <div class="row end">
          {#if selected.id !== settings.active_profile}
            <button onclick={() => settings && (settings.active_profile = selected.id)}
              >Use this provider</button
            >
          {/if}
          <button class="danger" onclick={removeSelected}>Remove</button>
        </div>
      {/if}
    </section>

    <section>
      <h2>Shortcuts</h2>
      <div class="grid">
        <label>Open Kairo <input value={settings.hotkey} onchange={(e) => setShortcut('hotkey', e.currentTarget)} /></label>
        <label>Stop Kairo (kill switch) <input value={settings.kill_switch} onchange={(e) => setShortcut('kill_switch', e.currentTarget)} /></label>
      </div>
      {#if shortcutNote}<p class="status {shortcutNote.kind}" role="status">{shortcutNote.text}</p>{/if}
      <p class="help">Write it like alt+space or ctrl+alt+k, then press Enter. It works right away.</p>
    </section>

    <section>
      <h2>Voice</h2>
      <label class="check">
        <input type="checkbox" bind:checked={settings.voice_enabled} />
        Talk to Kairo
      </label>
      {#if settings.voice_enabled}
        <div class="choices">
          <label class="check">
            <input type="radio" value="hold" bind:group={settings.voice_mode} />
            <span><b>Hold to talk</b>: hold <b>{settings.hotkey}</b> while you speak: Kairo starts as soon as you pause, and keeps working after you let go. A quick tap opens the panel for typing. Recommended: only you are heard.</span>
          </label>
          <label class="check">
            <input type="radio" value="live" bind:group={settings.voice_mode} />
            <span
              ><b>Live</b>: tap <b>{settings.hotkey}</b> once, then just talk. Each sentence runs when
              you pause; talk while Kairo works to change course, or say "stop". Tap again, or say
              "stop listening", to end. Best in a quiet room: it hears everyone.</span
            >
          </label>
        </div>

        <h3>Speech to text</h3>
        <div class="choices">
          <label class="check">
            <input type="radio" value="local" bind:group={settings.voice_engine} />
            <span><b>On this PC</b> (recommended): private, free, no API key. Uses the open Whisper model.</span>
          </label>
          <label class="check">
            <input type="radio" value="provider" bind:group={settings.voice_engine} />
            <span><b>Cloud</b>: your provider's speech to text. Only the speech models it has are offered.</span>
          </label>
        </div>

        <div class="engine">
          {#if settings.voice_engine === 'local'}
            <LocalSpeech bind:settings />
          {:else}
            <CloudSpeech bind:settings {flush} />
            <p class="help">Cloud voice sends your voice to that company; Kairo asks you to agree first.</p>
          {/if}
        </div>

        <div class="grid">
          <label>
            Languages you speak: en, hi means English and Hindi. One code, such as en, is quickest; auto means any language.
            <input bind:value={settings.voice_language} placeholder="en, hi" maxlength="24" />
          </label>
        </div>
        <label class="check">
          <input type="checkbox" bind:checked={settings.noise_reduction} />
          Reduce background noise (fans, traffic, typing) before listening
        </label>
        <label class="check">
          <input type="checkbox" bind:checked={settings.voice_near_only} />
          Ignore far-away voices: Kairo learns how loud you are from your commands and ignores
          speech much quieter than that (people across the room, a video, a call on speaker)
        </label>
        <p class="help">
          Audio stays in memory and is never saved. On this computer, nothing you say leaves the
          machine; the model is downloaded once from Hugging Face and checked before use.
        </p>
      {/if}
    </section>

    <section>
      <h2>Memory</h2>
      <label class="check">
        <input type="checkbox" bind:checked={settings.session_memory} />
        Remember the last 30 minutes of tasks, so follow-ups like "send the same to Priya" work. Kept in
        memory only: never saved, gone when Kairo quits. Turning this off forgets it at the next task.
      </label>
    </section>

    <section>
      <h2>Safety</h2>
      <div class="grid">
        <label>
          Seconds to wait for your OK on risky actions
          <input type="number" min="3" max="120" bind:value={settings.confirm_timeout_secs} />
        </label>
        <label>
          Pointer speed (1 = normal)
          <input type="number" min="0.25" max="3" step="0.25" bind:value={settings.cursor_speed} />
        </label>
        <label>
          Apps Kairo must never touch (one per line)
          <textarea
            rows="4"
            value={lines(settings.policy.blocked_apps)}
            oninput={(e) =>
              settings && (settings.policy.blocked_apps = unlines(e.currentTarget.value))}
          ></textarea>
        </label>
        <label>
          Only allow these apps (one per line, empty = any app)
          <textarea
            rows="4"
            value={lines(settings.policy.allowed_apps)}
            oninput={(e) =>
              settings && (settings.policy.allowed_apps = unlines(e.currentTarget.value))}
          ></textarea>
        </label>
      </div>
      <label class="check">
        <input type="checkbox" bind:checked={settings.read_screen_elements} />
        Read buttons and labels on screen, so Kairo clicks the right thing (for example the right chat).
      </label>
      <p class="help">
        Uses the accessibility information apps publish for screen readers, from the window in front
        only. On Linux this turns on your desktop's accessibility support (GNOME keeps it on). Apps
        that were already open may need a restart to share their buttons. Password fields are never
        read.
      </p>
      <label class="check">
        <input type="checkbox" bind:checked={settings.policy.allow_password_typing} />
        Allow typing into password fields (always asks first). Not recommended.
      </label>
    </section>

    <section>
      <h2>Privacy</h2>
      <p class="help">
        Screenshots and audio stay in memory and go only to the AI provider you chose. They're never
        saved. Kairo has no telemetry: it sends nothing about you to its makers.
      </p>
    </section>
  {/if}
</main>

<style>
  main {
    max-width: 760px;
    margin: 0 auto;
    padding: var(--sp-8) var(--sp-8) var(--sp-10);
  }
  header {
    display: flex;
    gap: var(--sp-3);
    align-items: center;
    padding-bottom: var(--sp-2);
  }
  h1 {
    margin: 0;
    flex: 1;
    font-size: var(--fs-2xl);
    font-weight: 700;
    letter-spacing: -0.02em;
  }
  .saved {
    font-size: var(--fs-xs);
    color: var(--text-faint);
  }
  section {
    margin-top: var(--sp-5);
    padding: var(--sp-6);
    background: var(--bg-raised);
    border: 1px solid var(--border);
    border-radius: var(--radius-lg);
  }
  h2 {
    margin: 0 0 var(--sp-1);
    font-size: var(--fs-lg);
    font-weight: 650;
  }
  h3 {
    margin: var(--sp-5) 0 var(--sp-2);
    font-size: var(--fs-xs);
    font-weight: 650;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-faint);
  }
  .help {
    color: var(--text-dim);
    font-size: var(--fs-sm);
    line-height: 1.55;
    margin: var(--sp-1) 0 var(--sp-4);
    max-width: 62ch;
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-4) var(--sp-5);
    margin-top: var(--sp-4);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--text-dim);
  }
  label.check {
    flex-direction: row;
    align-items: flex-start;
    gap: var(--sp-3);
    margin-top: var(--sp-4);
    color: var(--text);
    font-weight: 400;
    line-height: 1.5;
  }
  label.check input {
    margin-top: 2px;
  }
  .choices {
    display: grid;
    gap: var(--sp-1);
  }
  .choices label.check {
    margin-top: var(--sp-2);
  }
  .engine {
    margin: var(--sp-3) 0 var(--sp-2) calc(16px + var(--sp-3));
  }
  .row {
    display: flex;
    gap: var(--sp-2);
  }
  .row.end {
    justify-content: flex-end;
    margin-top: var(--sp-5);
    padding-top: var(--sp-4);
    border-top: 1px solid var(--border);
  }
  .providers ul {
    list-style: none;
    padding: 0;
    margin: var(--sp-3) 0;
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-2);
  }
  .providers .selected {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .add {
    display: flex;
    gap: var(--sp-2);
    flex-wrap: wrap;
  }
  .add select {
    max-width: 360px;
    color: var(--text-dim);
    border-style: dashed;
  }
  .tag {
    font-size: var(--fs-xs);
    font-weight: 600;
    margin-left: var(--sp-2);
    color: var(--ok);
  }
  .status {
    margin: var(--sp-4) 0 0;
    padding: var(--sp-2) var(--sp-3);
    border-radius: var(--radius-sm);
    font-size: var(--fs-sm);
    background: var(--bg-raised);
  }
  .status.ok {
    color: var(--ok);
  }
  .status.error {
    color: var(--danger);
  }
  .status.info {
    color: var(--text-dim);
  }
  @media (max-width: 620px) {
    .grid {
      grid-template-columns: 1fr;
    }
    main {
      padding: var(--sp-5);
    }
  }
  .model-field {
    display: grid;
    gap: 6px;
  }
  .model-field .row {
    align-items: flex-start;
  }
  .hint {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--text-dim);
  }
  .link {
    background: none;
    border: none;
    min-height: 0;
    padding: 0 var(--sp-1);
    color: var(--accent);
  }
</style>
