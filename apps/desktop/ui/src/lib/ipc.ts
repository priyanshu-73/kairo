/**
 * Typed wrappers around Tauri `invoke` and events.
 *
 * Every Rust command in `src-tauri/src/commands/` has exactly one function here,
 * and the types below mirror the Rust structs. If you change one side, change the other.
 */
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';

export type ProviderKind = 'open_ai' | 'anthropic' | 'open_ai_compatible' | 'kairo_cloud';
export type ProviderMode = 'turn' | 'streaming';

export interface Size {
  width: number;
  height: number;
}

/** Mirrors `kairo_providers::ProviderProfile`. The API key is NOT part of it. */
export interface ProviderProfile {
  id: string;
  name: string;
  kind: ProviderKind;
  base_url?: string;
  model: string;
  mode: ProviderMode;
  max_image: Size;
  session_budget_usd: number;
  /** How the model writes positions (local/compatible models). */
  coordinates?: 'auto' | 'pixels' | 'grid1000';
}

/** Mirrors `kairo_safety::Policy`. */
export interface Policy {
  confirm_words: string[];
  confirm_text_patterns: string[];
  confirm_keys: string[];
  blocked_apps: string[];
  allowed_apps: string[];
  allow_password_typing: boolean;
  /** Messaging/mail apps: a click or Enter after typing there needs your OK. */
  message_apps: string[];
}

/** Mirrors `settings::Settings` in the desktop crate. */
export interface Settings {
  profiles: ProviderProfile[];
  active_profile: string | null;
  hotkey: string;
  kill_switch: string;
  voice_enabled: boolean;
  cursor_speed: number;
  confirm_timeout_secs: number;
  policy: Policy;
  telemetry: boolean;
  read_screen_elements: boolean;
}

/** Mirrors `kairo_core::session::State`. */
export type SessionState =
  | 'idle'
  | 'listening'
  | 'planning'
  | 'acting'
  | 'observing'
  | 'awaiting_confirm'
  | 'done'
  | 'interrupted'
  | 'failed';

export interface StatePayload {
  state: SessionState;
  message: string | null;
}

/** An "are you sure?" question from the agent (mirrors `confirm::ConfirmPayload`). */
export interface ConfirmRequest {
  id: number;
  what: string;
  why: string;
  timeout_ms: number;
}

export const api = {
  getSettings: () => invoke<Settings>('get_settings'),
  saveSettings: (settings: Settings) => invoke<void>('save_settings', { settings }),
  setApiKey: (profileId: string, key: string) => invoke<void>('set_api_key', { profileId, key }),
  deleteApiKey: (profileId: string) => invoke<void>('delete_api_key', { profileId }),
  /** Returns a hint like "…a1b2", or null if no key is saved. Never the key itself. */
  hasApiKey: (profileId: string) => invoke<string | null>('has_api_key', { profileId }),
  /** Checks the key, lists the models it can use, and checks the chosen model (can it see images?). */
  testConnection: (profileId: string) =>
    invoke<{ models: string[]; warning: string | null }>('test_connection', { profileId }),
  /** e.g. "Qwen3-VL-32B-Instruct · 10.10.110.24", or null if no provider is active. */
  getActiveModel: () => invoke<string | null>('get_active_model'),
  submitCommand: (text: string) => invoke<void>('submit_command', { text }),
  killSwitch: () => invoke<void>('kill_switch'),
  /** Answer an "are you sure?" question. */
  answerConfirm: (id: number, yes: boolean) => invoke<void>('answer_confirm', { id, yes }),
  getSessionState: () => invoke<SessionState>('get_session_state'),
  /** Open or close the badge's type-in panel (`focus` puts the cursor in the text box). */
  badgeSetOpen: (open: boolean, focus: boolean) => invoke<void>('badge_set_open', { open, focus }),
  /** The window size doesn't match the panel state: ask Kairo to fix it. */
  badgeSync: () => invoke<void>('badge_sync'),
  /** A drag starts: returns false where the system must move the window (Wayland). */
  badgeDragStart: () => invoke<boolean>('badge_drag_start'),
  /** Move the badge to follow the pointer (Rust reads the real cursor position). */
  badgeDragMove: () => invoke<void>('badge_drag_move'),
  /** Let clicks pass through the badge (while Kairo works) or not. */
  badgePassthrough: (on: boolean) => invoke<void>('badge_passthrough', { on }),
  openSettings: () => invoke<void>('open_settings'),
};

/** Subscribe to session state changes. Returns a function that unsubscribes. */
export function onSessionState(cb: (p: StatePayload) => void): Promise<UnlistenFn> {
  return listen<StatePayload>('session://state', (e) => cb(e.payload));
}

/** Messages for the user: model text, results, errors. */
export function onMessage(cb: (text: string) => void): Promise<UnlistenFn> {
  return listen<string>('session://message', (e) => cb(e.payload));
}

/** The action Kairo is performing right now (never contains typed text). */
export function onActing(cb: (description: string) => void): Promise<UnlistenFn> {
  return listen<string>('session://acting', (e) => cb(e.payload));
}

/** Money spent this session, in micro-USD. */
export function onSpent(cb: (microUsd: number) => void): Promise<UnlistenFn> {
  return listen<number>('session://spent', (e) => cb(e.payload));
}

/** A question that needs a yes/no. */
export function onConfirm(cb: (req: ConfirmRequest) => void): Promise<UnlistenFn> {
  return listen<ConfirmRequest>('session://confirm', (e) => cb(e.payload));
}

/** A question was answered or timed out. */
export function onConfirmDone(cb: (id: number) => void): Promise<UnlistenFn> {
  return listen<number>('session://confirm-done', (e) => cb(e.payload));
}

/** Whether the badge's panel is open, and which way it opens (mirrors `badge::OpenPayload`). */
export interface BadgeOpen {
  open: boolean;
  toward_left: boolean;
  toward_up: boolean;
  /** Grows with every change; an older one arriving late is ignored. */
  seq: number;
}

/** The badge's panel opened or closed. */
export function onBadgeOpen(cb: (p: BadgeOpen) => void): Promise<UnlistenFn> {
  return listen<BadgeOpen>('badge://open', (e) => cb(e.payload));
}

/** Presets matching `ProviderProfile::preset` in Rust. */
export function presetProfile(kind: ProviderKind): ProviderProfile {
  const names: Record<ProviderKind, [string, string]> = {
    open_ai: ['openai', 'OpenAI'],
    anthropic: ['anthropic', 'Anthropic'],
    open_ai_compatible: ['local', 'Local / OpenAI-compatible'],
    kairo_cloud: ['kairo-cloud', 'Kairo Cloud'],
  };
  const [id, name] = names[kind];
  return {
    id,
    name,
    kind,
    model: '',
    mode: 'turn',
    max_image: { width: 1280, height: 800 },
    session_budget_usd: 2,
    coordinates: 'auto',
    ...(kind === 'open_ai_compatible' ? { base_url: 'http://localhost:11434/v1' } : {}),
  };
}

/** Turn any thrown value from `invoke` into a readable message. */
export function errorText(e: unknown): string {
  return typeof e === 'string' ? e : e instanceof Error ? e.message : JSON.stringify(e);
}
