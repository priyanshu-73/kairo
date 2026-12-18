/**
 * Every AI platform Kairo knows how to reach, so nobody has to look up an
 * address. Anthropic and OpenAI have their own adapters; everything else
 * speaks OpenAI's Chat Completions format ("OpenAI-compatible"), so one
 * adapter covers them all: pick the platform, paste the key, pick a model.
 * A platform missing here still works through "Other server".
 */
import { presetProfile, type ProviderKind, type ProviderProfile } from './ipc';

export interface Platform {
  /** Profile id prefix and stable key. */
  id: string;
  name: string;
  kind: ProviderKind;
  /** API address (OpenAI-compatible platforms). */
  base_url?: string;
  /** One line for the card. */
  note: string;
  /** Where to get a key; absent: no key needed. */
  keyAt?: string;
  /** Shown first in setup. */
  featured?: boolean;
  /** Runs on this computer (or your network). */
  local?: boolean;
}

export const PLATFORMS: Platform[] = [
  { id: 'anthropic', name: 'Anthropic', kind: 'anthropic', note: 'Claude with computer use. Best results.', keyAt: 'console.anthropic.com', featured: true },
  { id: 'openai', name: 'OpenAI', kind: 'open_ai', note: 'Computer use, plus speech to text for Cloud voice.', keyAt: 'platform.openai.com', featured: true },
  {
    id: 'gemini',
    name: 'Google Gemini',
    kind: 'open_ai_compatible',
    base_url: 'https://generativelanguage.googleapis.com/v1beta/openai',
    note: 'Gemini 2.5 and newer see the screen well. Free tier available.',
    keyAt: 'aistudio.google.com/apikey',
    featured: true,
  },
  {
    id: 'openrouter',
    name: 'OpenRouter',
    kind: 'open_ai_compatible',
    base_url: 'https://openrouter.ai/api/v1',
    note: 'One key for hundreds of models (Claude, Gemini, Qwen, Llama…).',
    keyAt: 'openrouter.ai/keys',
    featured: true,
  },
  { id: 'groq', name: 'Groq', kind: 'open_ai_compatible', base_url: 'https://api.groq.com/openai/v1', note: 'Very fast. Its Whisper models work for Cloud voice.', keyAt: 'console.groq.com/keys' },
  { id: 'xai', name: 'xAI Grok', kind: 'open_ai_compatible', base_url: 'https://api.x.ai/v1', note: 'Grok models with vision.', keyAt: 'console.x.ai' },
  { id: 'mistral', name: 'Mistral', kind: 'open_ai_compatible', base_url: 'https://api.mistral.ai/v1', note: 'Pixtral and Mistral models with vision.', keyAt: 'console.mistral.ai/api-keys' },
  { id: 'deepseek', name: 'DeepSeek', kind: 'open_ai_compatible', base_url: 'https://api.deepseek.com/v1', note: 'Text only today: it cannot see the screen.', keyAt: 'platform.deepseek.com/api_keys' },
  { id: 'together', name: 'Together AI', kind: 'open_ai_compatible', base_url: 'https://api.together.xyz/v1', note: 'Open models such as Qwen-VL and Llama vision.', keyAt: 'api.together.ai/settings/api-keys' },
  { id: 'fireworks', name: 'Fireworks', kind: 'open_ai_compatible', base_url: 'https://api.fireworks.ai/inference/v1', note: 'Fast open models with vision.', keyAt: 'fireworks.ai/account/api-keys' },
  { id: 'ollama', name: 'Ollama', kind: 'open_ai_compatible', base_url: 'http://localhost:11434/v1', note: 'Runs on this computer. Try qwen2.5vl. No key.', local: true },
  { id: 'lmstudio', name: 'LM Studio', kind: 'open_ai_compatible', base_url: 'http://localhost:1234/v1', note: 'Runs on this computer. No key.', local: true },
  { id: 'vllm', name: 'vLLM', kind: 'open_ai_compatible', base_url: 'http://localhost:8000/v1', note: 'Your own GPU server.', local: true },
  { id: 'custom', name: 'Other server', kind: 'open_ai_compatible', base_url: '', note: 'Any OpenAI-compatible address, such as a company gateway.' },
];

/** Which platform a saved profile is (by its address), for highlighting. */
export function platformOf(p: ProviderProfile): Platform {
  if (p.kind === 'anthropic') return PLATFORMS[0]!;
  if (p.kind === 'open_ai') return PLATFORMS[1]!;
  const url = (p.base_url ?? '').replace(/\/+$/, '');
  return (
    PLATFORMS.find((x) => x.base_url && x.id !== 'custom' && url === x.base_url) ??
    PLATFORMS.find((x) => x.id === 'custom')!
  );
}

/** A new profile for a platform, with an id not in `taken`. */
export function profileFor(pl: Platform, taken: Set<string>): ProviderProfile {
  const p = presetProfile(pl.kind);
  p.name = pl.name;
  if (pl.kind === 'open_ai_compatible') p.base_url = pl.base_url ?? '';
  p.id = pl.id;
  for (let i = 2; taken.has(p.id); i++) p.id = `${pl.id}-${i}`;
  return p;
}
