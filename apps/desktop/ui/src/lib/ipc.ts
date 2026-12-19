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
  /** 'live': tap the shortcut once, then just talk. 'hold': hold it while talking. */
  voice_mode: 'live' | 'hold';
  /** 'local': speech to text on this computer. 'provider': a provider's API. */
  voice_engine: 'local' | 'provider';
  /** Local Whisper model id: 'base' | 'small' | 'turbo'. */
  voice_local_model: string;
  /** Read replies aloud with the computer's own voice. */
  speak_replies: boolean;
  /** Take background noise out of the microphone. */
  noise_reduction: boolean;
  /** Live listening ignores voices far quieter than yours. */
  voice_near_only: boolean;
  /** Remember the last 30 minutes of tasks (in memory only) for follow-ups. */
  session_memory: boolean;
  /** Profile that turns speech into text; null = automatic. */
  voice_profile: string | null;
  /** Speech-to-text model; empty = the provider's usual one. */
  voice_model: string;
  /** Two-letter language codes ("en, hi"); empty = the default, "auto" = any. */
  voice_language: string;
  cursor_speed: number;
  confirm_timeout_secs: number;
  policy: Policy;
  telemetry: boolean;
  read_screen_elements: boolean;
  /** Setup was finished (written only by `finishOnboarding`). */
  onboarded: boolean;
  /** Setup page to resume on (written only by `setOnboardingStep`). */
  onboarding_step: string | null;
  /** Companies the user agreed may receive data (written only by `acceptConsent`). */
  consent: string[];
}

/** Mirrors `commands::onboarding::OnboardingInfo`. */
export interface OnboardingInfo {
  onboarded: boolean;
  step: string | null;
  /** Who would receive data with the current settings. */
  recipients: string[];
  /** Of those, who isn't agreed to yet. */
  unaccepted: string[];
  /** The "what is sent" text, word for word. */
  disclosure: string;
  display: 'x11' | 'wayland' | 'windows' | 'headless';
}

/** Mirrors `commands::onboarding::KeyCheck`. */
export interface KeyCheck {
  verdict: 'valid' | 'refused' | 'unreachable';
  message: string;
  models: string[];
}

/** One permission row; `ok` null = can't know without asking. */
export interface Check {
  ok: boolean | null;
  note: string;
}

/** Mirrors `commands::onboarding::SetupChecks`. */
export interface SetupChecks {
  display: string;
  screen: Check;
  control: Check;
  microphone: Check;
  elements: Check;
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
  /** Voice is on: the question was read out, and saying "yes" or "no" answers it. */
  by_voice: boolean;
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
  /** How many commands wait for the running task to finish. */
  queuedCount: () => invoke<number>('queued_count'),
  /** Speech models for voice on this computer, and which are downloaded. */
  speechModels: () => invoke<SpeechModel[]>('speech_models'),
  /** Download one (progress: `onModelProgress`). */
  downloadSpeechModel: (id: string) => invoke<void>('download_speech_model', { id }),
  /** Microphone button: start or stop listening. */
  voiceStart: () => invoke<void>('voice_start'),
  /** Stop listening now and run what was said. */
  voiceStop: () => invoke<void>('voice_stop'),
  /** Stop listening and throw the recording away. */
  voiceCancel: () => invoke<void>('voice_cancel'),
  /** Open or close the badge's type-in panel (`focus` puts the cursor in the text box). */
  badgeSetOpen: (open: boolean, focus: boolean) => invoke<void>('badge_set_open', { open, focus }),
  /** The window size doesn't match the panel state: ask Kairo to fix it. */
  badgeSync: () => invoke<void>('badge_sync'),
  /** The open panel needs this much height (CSS pixels): size the window to it. */
  badgeFit: (height: number) => invoke<void>('badge_fit', { height }),
  /** A drag starts: returns false where the system must move the window (Wayland). */
  badgeDragStart: () => invoke<boolean>('badge_drag_start'),
  /** Move the badge to follow the pointer (Rust reads the real cursor position). */
  badgeDragMove: () => invoke<void>('badge_drag_move'),
  /** Let clicks pass through the badge (while Kairo works) or not. */
  badgePassthrough: (on: boolean) => invoke<void>('badge_passthrough', { on }),
  openSettings: () => invoke<void>('open_settings'),
  /** Open a known API key page (setup guide) in the default browser. */
  openKeyPage: (url: string) => invoke<void>('open_key_page', { url }),

  // First-run setup (see `onboarding.rs`).
  onboardingInfo: () => invoke<OnboardingInfo>('onboarding_info'),
  setOnboardingStep: (step: string) => invoke<void>('set_onboarding_step', { step }),
  /** "I understand": returns the consent as saved. */
  acceptConsent: () => invoke<string[]>('accept_consent'),
  finishOnboarding: () => invoke<void>('finish_onboarding'),
  openOnboarding: () => invoke<void>('open_onboarding'),
  /** Asks the provider whether the key works; saves it only if accepted. */
  checkAndSaveKey: (profileId: string, key: string) =>
    invoke<KeyCheck>('check_and_save_key', { profileId, key }),
  /** The speech-to-text models this profile's server has: cloud voice may use only these. */
  cloudSpeechModels: (profileId: string) =>
    invoke<string[]>('cloud_speech_models', { profileId }),
  /** What Kairo may do here. `screen`: also take a test picture on Wayland (the desktop asks). */
  checkSetup: (screen: boolean) => invoke<SetupChecks>('check_setup', { screen }),
  playTestReply: () => invoke<void>('play_test_reply'),
};

/** Kairo wants setup to show a page ("share": someone new would receive data). */
export function onOnboardingGoto(cb: (step: string | null) => void): Promise<UnlistenFn> {
  return listen<string | null>('onboarding://goto', (e) => cb(e.payload));
}

/** Profiles whose server may turn speech into text. */
export function canTranscribe(p: ProviderProfile): boolean {
  return p.kind === 'open_ai' || p.kind === 'open_ai_compatible';
}

/** The profile cloud voice uses (mirrors `Settings::voice_profile` in Rust). */
export function voiceProfile(s: Settings): ProviderProfile | null {
  const chosen = s.profiles.find((p) => p.id === s.voice_profile);
  const active = s.profiles.find((p) => p.id === s.active_profile);
  const p =
    chosen ??
    (active && canTranscribe(active) ? active : undefined) ??
    s.profiles.find(canTranscribe);
  return p && canTranscribe(p) ? p : null;
}

/** Of the speech models a server offers, the one to pick first. */
export function preferredSpeechModel(models: string[]): string {
  const order = ['gpt-4o-mini-transcribe', 'gpt-4o-transcribe', 'whisper-large-v3-turbo', 'whisper-1'];
  return order.find((m) => models.includes(m)) ?? models[0] ?? '';
}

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
/** How many commands wait their turn changed. */
export function onQueue(cb: (waiting: number) => void): Promise<UnlistenFn> {
  return listen<number>('session://queue', (e) => cb(e.payload));
}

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

/** A position in physical screen pixels (mirrors `kairo_core::geometry::Point`). */
export interface Point {
  x: number;
  y: number;
}

/** A box in physical screen pixels (mirrors `kairo_core::geometry::Rect`). */
export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Something to draw or say on the overlay (mirrors `kairo_core::action::Overlay`). */
export type OverlayCommand =
  | { type: 'annotate'; shape: 'circle' | 'rect' | 'arrow' | 'text'; rect: Rect; label?: string; ttl_ms?: number }
  | { type: 'say'; text: string }
  | { type: 'clear' };

/** The AI asked to draw or say something on the overlay. */
export function onOverlay(cb: (cmd: OverlayCommand) => void): Promise<UnlistenFn> {
  return listen<OverlayCommand>('session://overlay', (e) => cb(e.payload));
}

/** Kairo's ghost pointer is heading here. */
export function onPointer(cb: (p: Point) => void): Promise<UnlistenFn> {
  return listen<Point>('session://pointer', (e) => cb(e.payload));
}

/** Empty, plain places on the screen (desktop pixels, biggest first), where answers can go. */
export function onSpace(cb: (areas: Rect[]) => void): Promise<UnlistenFn> {
  return listen<Rect[]>('session://space', (e) => cb(e.payload));
}

/** What voice input is doing (mirrors `voice::VoiceState`). */
export type VoiceState =
  | { state: 'idle' }
  | { state: 'listening'; live: boolean }
  | { state: 'transcribing' }
  | { state: 'heard'; text: string };

/** Voice input changed state. */
export function onVoiceState(cb: (s: VoiceState) => void): Promise<UnlistenFn> {
  return listen<VoiceState>('voice://state', (e) => cb(e.payload));
}

/** A Whisper model Kairo can download (mirrors `speech_model::ModelStatus`). */
export interface SpeechModel {
  id: string;
  label: string;
  downloaded: boolean;
}

/** Download progress of a speech model. */
export interface ModelProgress {
  id: string;
  done: number;
  total: number;
  finished: boolean;
  error: string | null;
}

export function onModelProgress(cb: (p: ModelProgress) => void): Promise<UnlistenFn> {
  return listen<ModelProgress>('voice://model-progress', (e) => cb(e.payload));
}

/** Microphone loudness 0–1 while listening. */
export function onVoiceLevel(cb: (level: number) => void): Promise<UnlistenFn> {
  return listen<number>('voice://level', (e) => cb(e.payload));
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
