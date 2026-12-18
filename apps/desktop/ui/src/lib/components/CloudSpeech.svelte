<script lang="ts">
  /**
   * "Cloud" speech to text: a provider's transcription API. Kairo asks that
   * server which speech models it has and offers **only those**, so voice
   * never asks for a model the server doesn't serve. A provider without any
   * (Anthropic, a chat-only gateway) can't be picked for voice.
   */
  import { untrack } from 'svelte';
  import {
    api,
    canTranscribe,
    errorText,
    preferredSpeechModel,
    presetProfile,
    voiceProfile,
    type Settings,
  } from '../ipc';

  let {
    settings = $bindable(),
    flush,
  }: {
    settings: Settings;
    /** Save the settings now (the backend reads the saved profile). */
    flush: () => Promise<void>;
  } = $props();

  const capable = $derived(settings.profiles.filter(canTranscribe));
  const profile = $derived(voiceProfile(settings));

  let models = $state<string[] | null>(null);
  let loading = $state(false);
  let problem = $state<string | null>(null);
  let keyDraft = $state('');
  let adding = $state(false);

  async function load(id: string) {
    loading = true;
    problem = null;
    models = null;
    try {
      await flush();
      const found = await api.cloudSpeechModels(id);
      if (profile?.id !== id) return; // changed meanwhile
      models = found;
      if (!found.includes(settings.voice_model)) settings.voice_model = preferredSpeechModel(found);
    } catch (e) {
      problem = errorText(e);
    } finally {
      loading = false;
    }
  }

  // Ask again whenever the profile changes (only then: `load` reads all settings).
  $effect(() => {
    const id = profile?.id;
    untrack(() => {
      if (id) void load(id);
      else models = null;
    });
  });

  /** No provider can transcribe: add an OpenAI key just for voice. */
  async function addOpenAi() {
    if (!keyDraft.trim()) return;
    adding = true;
    problem = null;
    try {
      const p = presetProfile('open_ai');
      p.id = 'openai-voice';
      for (let i = 2; settings.profiles.some((x) => x.id === p.id); i++) p.id = `openai-voice-${i}`;
      p.name = 'OpenAI (voice)';
      settings.profiles.push(p);
      settings.voice_profile = p.id;
      await flush();
      const check = await api.checkAndSaveKey(p.id, keyDraft);
      if (check.verdict === 'valid') {
        keyDraft = '';
        await load(p.id);
      } else {
        problem = check.message;
        settings.profiles = settings.profiles.filter((x) => x.id !== p.id);
        settings.voice_profile = null;
      }
    } catch (e) {
      problem = errorText(e);
    } finally {
      adding = false;
    }
  }
</script>

{#if !profile}
  <div class="box">
    <p>
      Cloud voice needs a provider with speech to text, such as OpenAI.
      {#if settings.profiles.some((p) => p.kind === 'anthropic')}Anthropic has none.{/if}
      Add an OpenAI key just for voice, or use <b>On this PC</b>.
    </p>
    <span class="row">
      <input
        type="password"
        placeholder="Paste an OpenAI key"
        autocomplete="off"
        bind:value={keyDraft}
        onkeydown={(e) => e.key === 'Enter' && addOpenAi()}
      />
      <button type="button" disabled={!keyDraft.trim() || adding} onclick={addOpenAi}
        >{adding ? 'Checking…' : 'Check and save'}</button
      >
    </span>
  </div>
{:else}
  <div class="box">
    {#if capable.length > 1}
      <label>
        Speech to text from
        <select bind:value={settings.voice_profile}>
          <option value={null}>Automatic ({profile.name})</option>
          {#each capable as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
        </select>
      </label>
    {:else}
      <p>Speech to text from <b>{profile.name}</b>.</p>
    {/if}

    {#if loading}
      <p class="dim">Asking {profile.name} which speech models it has…</p>
    {:else if models && models.length}
      <div class="list" role="radiogroup" aria-label="Cloud speech model">
        {#each models as m (m)}
          <label class="choice">
            <input type="radio" value={m} bind:group={settings.voice_model} />
            <code>{m}</code>
            {#if m === preferredSpeechModel(models)}<span class="dim">recommended</span>{/if}
          </label>
        {/each}
      </div>
      <p class="dim">Only the speech models {profile.name} has are offered.</p>
    {:else if models}
      <p class="warn" role="alert">
        {profile.name} has no speech-to-text models, so Cloud voice can't use it. Pick another provider,
        or use <b>On this PC</b>.
      </p>
    {/if}
    {#if !loading}
      <button type="button" class="link" onclick={() => profile && load(profile.id)}>Check again</button>
    {/if}
  </div>
{/if}
{#if problem}<p class="warn" role="alert">{problem}</p>{/if}

<style>
  .box {
    display: grid;
    gap: 8px;
    font-size: var(--fs-sm);
  }
  p {
    margin: 0;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 6px;
    color: var(--text-dim);
  }
  .list {
    display: grid;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 4px 0;
  }
  .choice {
    flex-direction: row;
    align-items: center;
    gap: var(--sp-3);
    padding: var(--sp-2) var(--sp-4);
    color: var(--text);
  }
  .choice input {
    width: auto;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  .dim {
    color: var(--text-dim);
    font-size: var(--fs-xs);
  }
  .warn {
    color: var(--danger);
    font-size: var(--fs-sm);
  }
  .link {
    justify-self: start;
    background: none;
    border: none;
    min-height: 0;
    padding: 0;
    color: var(--accent);
    font-size: var(--fs-xs);
  }
</style>
