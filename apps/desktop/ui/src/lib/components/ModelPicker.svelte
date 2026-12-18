<script lang="ts">
  /**
   * Pick a model from a long list by typing part of its name: "qwen vl",
   * "sonnet", "llama 90b". Every word typed must appear in the name, in any
   * order. Enter picks the first match, or the exact text typed when nothing
   * matches (for a model the server doesn't list).
   */
  let {
    models,
    value,
    onpick,
  }: { models: string[]; value: string; onpick: (m: string) => void } = $props();

  let query = $state('');

  const shown = $derived.by(() => {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length) return models;
    return models.filter((m) => {
      const name = m.toLowerCase();
      return words.every((w) => name.includes(w));
    });
  });

  function pick(m: string) {
    onpick(m);
    query = '';
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'Enter') return;
    e.preventDefault();
    const first = shown[0];
    if (first) pick(first);
    else if (query.trim()) pick(query.trim());
  }
</script>

<div class="picker">
  <input
    type="search"
    bind:value={query}
    {onkeydown}
    placeholder={`Search ${models.length} models…`}
    aria-label="Search models"
  />
  {#if value}<p class="current">In use: <b>{value}</b></p>{/if}
  <div class="list" role="listbox" aria-label="Models">
    {#each shown as m (m)}
      <button
        type="button"
        role="option"
        aria-selected={m === value}
        class:on={m === value}
        onclick={() => pick(m)}>{m}</button
      >
    {:else}
      <p class="none">No model matches. Press Enter to use “{query.trim()}” as typed.</p>
    {/each}
  </div>
</div>

<style>
  .picker {
    display: grid;
    gap: var(--sp-2, 8px);
    flex: 1;
    min-width: 0;
  }
  .current {
    margin: 0;
    font-size: var(--fs-sm, 13px);
    color: var(--text-dim);
    overflow-wrap: anywhere;
  }
  .list {
    max-height: 220px;
    overflow-y: auto;
    border: 1px solid var(--border);
    border-radius: var(--radius, 8px);
  }
  .list button {
    display: block;
    width: 100%;
    text-align: left;
    padding: 6px 10px;
    border: 0;
    border-radius: 0;
    background: transparent;
    font: inherit;
    font-size: var(--fs-sm, 13px);
    overflow-wrap: anywhere;
    cursor: pointer;
  }
  .list button + button {
    border-top: 1px solid var(--border);
  }
  .list button:hover,
  .list button:focus-visible {
    background: var(--accent-soft);
  }
  .list button.on {
    background: var(--accent-soft);
    font-weight: 600;
  }
  .none {
    margin: 0;
    padding: 8px 10px;
    font-size: var(--fs-sm, 13px);
    color: var(--text-dim);
  }
</style>
