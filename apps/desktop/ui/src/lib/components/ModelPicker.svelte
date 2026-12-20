<script lang="ts">
  /**
   * Pick a model from a long list by typing part of its name: "qwen vl",
   * "sonnet", "llama 90b". Every word typed must appear in the name, in any
   * order. Enter picks the first match, or the exact text typed when nothing
   * matches (for a model the server doesn't list).
   *
   * It is a dropdown: a button shows the model in use, and the list opens
   * under it. Picking a model, Escape or a click elsewhere closes it. With
   * no model chosen yet it starts open.
   */
  let {
    models,
    value,
    onpick,
  }: { models: string[]; value: string; onpick: (m: string) => void } = $props();

  let query = $state('');
  // Open at first only if nothing is chosen yet.
  // svelte-ignore state_referenced_locally
  let open = $state(!value);
  let root: HTMLDivElement | undefined = $state();
  let search: HTMLInputElement | undefined = $state();

  function show() {
    open = true;
    // Focus the search box once it exists.
    queueMicrotask(() => search?.focus());
  }

  function close() {
    open = false;
    query = '';
  }

  // A click outside the picker closes it.
  $effect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      if (root && !root.contains(e.target as Node)) close();
    };
    document.addEventListener('pointerdown', away);
    return () => document.removeEventListener('pointerdown', away);
  });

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
    close();
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' && value) {
      e.preventDefault();
      // Close only the list, not the window it sits in.
      e.stopPropagation();
      close();
      return;
    }
    if (e.key !== 'Enter') return;
    e.preventDefault();
    const first = shown[0];
    if (first) pick(first);
    else if (query.trim()) pick(query.trim());
  }
</script>

<div class="picker" bind:this={root}>
  <button
    type="button"
    class="toggle"
    aria-haspopup="listbox"
    aria-expanded={open}
    onclick={() => (open ? close() : show())}
  >
    <span class="name">{value || 'Choose a model'}</span>
    <span class="chev" aria-hidden="true">{open ? '▴' : '▾'}</span>
  </button>
  {#if open}
  <input
    type="search"
    bind:this={search}
    bind:value={query}
    {onkeydown}
    placeholder={`Search ${models.length} models…`}
    aria-label="Search models"
  />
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
  {/if}
</div>

<style>
  .picker {
    display: grid;
    gap: var(--sp-2, 8px);
    flex: 1;
    min-width: 0;
  }
  .toggle {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2, 8px);
    width: 100%;
    padding: 8px 10px;
    text-align: left;
    font: inherit;
    font-size: var(--fs-sm, 13px);
    border: 1px solid var(--border);
    border-radius: var(--radius, 8px);
    background: transparent;
    cursor: pointer;
  }
  .toggle .name {
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .toggle .chev {
    color: var(--text-dim);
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
