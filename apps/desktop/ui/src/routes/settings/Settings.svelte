<script lang="ts">
  /**
   * Settings window: AI providers & API keys, shortcuts, safety, privacy.
   * API keys go straight to the OS keyring through `set_api_key`; this page
   * never keeps them after saving and only ever shows a hint like "…a1b2".
   */
  import { onMount } from 'svelte';
  import {
    api,
    errorText,
    presetProfile,
    type ProviderKind,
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

  const kinds: { kind: ProviderKind; label: string; note: string }[] = [
    { kind: 'anthropic', label: 'Anthropic', note: 'Claude with computer use' },
    { kind: 'open_ai', label: 'OpenAI', note: 'Computer use, or Realtime for voice' },
    {
      kind: 'open_ai_compatible',
      label: 'Local / compatible',
      note: 'Ollama, vLLM, LM Studio, OpenRouter…',
    },
  ];

  // Save automatically shortly after any change, so nothing picked here is ever lost.
  let loaded = false;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let savedNote = $state<string | null>(null);
  $effect(() => {
    const snapshot = settings ? JSON.stringify($state.snapshot(settings)) : null;
    if (!snapshot || !loaded) return;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(async () => {
      try {
        await api.saveSettings(JSON.parse(snapshot));
        savedNote = 'Saved';
        setTimeout(() => (savedNote = null), 1500);
      } catch (e) {
        status = { kind: 'error', text: errorText(e) };
      }
    }, 500);
  });

  onMount(async () => {
    try {
      settings = await api.getSettings();
      setTimeout(() => (loaded = true), 0);
      selectedId = settings.active_profile ?? settings.profiles[0]?.id ?? null;
    } catch (e) {
      status = { kind: 'error', text: errorText(e) };
    }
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

  function uniqueId(base: string): string {
    const ids = new Set(settings?.profiles.map((p) => p.id));
    let id = base;
    for (let i = 2; ids.has(id); i++) id = `${base}-${i}`;
    return id;
  }

  function addProfile(kind: ProviderKind) {
    if (!settings) return;
    const p: ProviderProfile = presetProfile(kind);
    p.id = uniqueId(p.id);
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
          {#each kinds as k}
            <button title={k.note} onclick={() => addProfile(k.kind)}>+ {k.label}</button>
          {/each}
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

          {#if selected.kind === 'open_ai_compatible'}
            <label>
              Coordinates
              <select bind:value={selected.coordinates}>
                <option value="auto">Auto (Qwen3-VL → 0–1000 grid, others → pixels)</option>
                <option value="pixels">Pixels of the screenshot</option>
                <option value="grid1000">0–1000 grid</option>
              </select>
            </label>
          {/if}

          <label>
            Model
            <span class="row">
              {#if models.length}
                <select bind:value={selected.model}>
                  <option value="" disabled>Choose a model</option>
                  {#each models as m}<option value={m}>{m}</option>{/each}
                </select>
              {:else}
                <input bind:value={selected.model} placeholder="Click “Test” to list models" />
              {/if}
              <button onclick={test} disabled={testing}>Test</button>
            </span>
          </label>

          <label>
            Mode
            <select bind:value={selected.mode}>
              <option value="turn">Turn by turn (works everywhere)</option>
              <option value="streaming" disabled={selected.kind !== 'open_ai'}
                >Live streaming (OpenAI Realtime)</option
              >
            </select>
          </label>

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
        <label>Open command bar <input bind:value={settings.hotkey} /></label>
        <label>Stop Kairo (kill switch) <input bind:value={settings.kill_switch} /></label>
      </div>
      <p class="help">Shortcut changes apply the next time Kairo starts.</p>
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
        saved.
      </p>
      <label class="check">
        <input type="checkbox" bind:checked={settings.telemetry} />
        Share anonymous speed metrics to help improve Kairo
      </label>
    </section>
  {/if}
</main>

<style>
  main {
    max-width: 720px;
    margin: 0 auto;
    padding: 24px;
  }
  .saved {
    font-size: 13px;
    color: var(--text-dim);
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  h1 {
    margin: 0;
    font-size: 22px;
  }
  h2 {
    font-size: 15px;
    margin: 0 0 6px;
  }
  section {
    margin-top: 22px;
    padding: 18px;
    background: var(--bg-raised);
    border: 1px solid var(--border);
    border-radius: var(--radius);
  }
  .help {
    color: var(--text-dim);
    font-size: 13px;
    margin: 4px 0 12px;
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
    margin-top: 12px;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 13px;
    color: var(--text-dim);
  }
  label.check {
    flex-direction: row;
    align-items: center;
    margin-top: 12px;
  }
  label.check input {
    width: auto;
  }
  textarea {
    font: inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 10px;
    padding: 8px;
    resize: vertical;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  .row.end {
    justify-content: flex-end;
    margin-top: 14px;
  }
  .providers ul {
    list-style: none;
    padding: 0;
    margin: 0 0 10px;
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .providers .selected {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .add {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .tag {
    font-size: 11px;
    margin-left: 6px;
    color: var(--ok);
  }
  .status {
    margin: 12px 0 0;
    font-size: 13px;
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
</style>
