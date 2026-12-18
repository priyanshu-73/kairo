<script lang="ts">
  /**
   * "On this PC" speech to text: the Whisper models Kairo can download, with
   * size, progress and which one is in use. Nothing downloads until the user
   * presses Download; every file is checked against its SHA-256 before use.
   */
  import { onMount } from 'svelte';
  import {
    api,
    errorText,
    onModelProgress,
    type ModelProgress,
    type Settings,
    type SpeechModel,
  } from '../ipc';

  let { settings = $bindable() }: { settings: Settings } = $props();

  let models = $state<SpeechModel[]>([]);
  let progress = $state<ModelProgress | null>(null);
  let downloading = $state<string | null>(null);

  onMount(() => {
    api
      .speechModels()
      .then((m) => (models = m))
      .catch(() => {});
    const off = onModelProgress((p) => (progress = p));
    return () => void off.then((f) => f());
  });

  async function download(id: string) {
    downloading = id;
    progress = { id, done: 0, total: 1, finished: false, error: null };
    try {
      await api.downloadSpeechModel(id);
      settings.voice_local_model = id;
    } catch (e) {
      progress = { id, done: 0, total: 1, finished: false, error: errorText(e) };
    } finally {
      downloading = null;
      models = await api.speechModels().catch(() => models);
    }
  }

  const pct = (p: ModelProgress) => Math.round((p.done / Math.max(1, p.total)) * 100);

  // Nothing downloaded yet: offer the chosen (or Small) model in one click,
  // so voice works as soon as setup ends.
  const noneYet = $derived(models.length > 0 && !models.some((m) => m.downloaded));
  const suggested = $derived(
    models.find((m) => m.id === settings.voice_local_model) ??
      models.find((m) => m.id === 'small') ??
      models[0],
  );
</script>

{#if noneYet && suggested}
  <div class="first" role="status">
    <span>No voice model on this computer yet. Voice needs one to work.</span>
    {#if progress && progress.id === suggested.id && !progress.finished && !progress.error}
      <span class="tag dim">Downloading {pct(progress)}%</span>
    {:else}
      <button
        type="button"
        class="primary"
        disabled={!!downloading}
        onclick={() => download(suggested.id)}>Download {suggested.label} (recommended)</button
      >
    {/if}
  </div>
{/if}

<div class="list" role="list">
  {#each models as m (m.id)}
    {@const inUse = settings.voice_local_model === m.id && m.downloaded}
    {@const busy = progress && progress.id === m.id && !progress.finished && !progress.error}
    <div class="row" class:on={inUse} role="listitem">
      <span class="mark" aria-hidden="true">{inUse ? '✓' : '〰'}</span>
      <span class="label">
        {m.label}
        {#if busy && progress}
          <span class="bar" aria-label="Download progress {pct(progress)} percent"
            ><span style="width:{pct(progress)}%"></span></span
          >
        {/if}
      </span>
      {#if inUse}
        <span class="tag">In use</span>
      {:else if m.downloaded}
        <button type="button" onclick={() => (settings.voice_local_model = m.id)}>Use</button>
      {:else if busy && progress}
        <span class="tag dim">{pct(progress)}%</span>
      {:else}
        <button type="button" disabled={!!downloading} onclick={() => download(m.id)}
          >Download</button
        >
      {/if}
    </div>
  {/each}
</div>
{#if progress?.error}<p class="error" role="alert">{progress.error}</p>{/if}

<style>
  .first {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-3);
    padding: var(--sp-3) var(--sp-4);
    margin-bottom: var(--sp-2);
    border: 1px solid var(--accent, var(--border));
    border-radius: var(--radius);
    background: var(--accent-soft);
    font-size: var(--fs-sm);
  }
  .first span:first-child {
    flex: 1;
    min-width: 200px;
  }
  .list {
    border: 1px solid var(--border);
    border-radius: var(--radius);
    overflow: hidden;
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    min-height: 48px;
    padding: var(--sp-2) var(--sp-4);
    font-size: var(--fs-sm);
  }
  .row + .row {
    border-top: 1px solid var(--border);
  }
  .row.on {
    background: var(--accent-soft);
  }
  .mark {
    width: 18px;
    color: var(--text-dim);
  }
  .row.on .mark {
    color: var(--ok);
  }
  .label {
    flex: 1;
    display: grid;
    gap: 4px;
  }
  .bar {
    display: block;
    height: 5px;
    width: 200px;
    background: var(--border);
    border-radius: 3px;
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }
  button {
    min-height: 30px;
    padding: 0 var(--sp-3);
  }
  .tag {
    font-size: var(--fs-xs);
    color: var(--ok);
  }
  .tag.dim {
    color: var(--text-dim);
  }
  .error {
    color: var(--danger);
    font-size: var(--fs-sm);
  }
</style>
