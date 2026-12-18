/**
 * Reactive session state shared by components in one window.
 * Each Tauri window is its own web page, so each has its own copy, kept in
 * sync through the `session://*` events.
 */
import {
  api,
  onActing,
  onConfirm,
  onConfirmDone,
  onMessage,
  onQueue,
  onSessionState,
  onSpent,
  onVoiceLevel,
  onVoiceState,
  type ConfirmRequest,
  type SessionState,
} from '../lib/ipc';

export const session = $state<{
  state: SessionState;
  message: string | null;
  /** What live listening last heard (shown in the blob's note only, never
   * written on the screen). Cleared by the next message. */
  heard: string | null;
  acting: string | null;
  spentUsd: number;
  /** Commands waiting for the running task to finish. */
  queued: number;
  confirm: (ConfirmRequest & { deadline: number }) | null;
}>({
  state: 'idle',
  message: null,
  heard: null,
  acting: null,
  spentUsd: 0,
  queued: 0,
  confirm: null,
});

/** Voice input: is the microphone on, and how loud is it. */
export const voice = $state<{
  state: 'idle' | 'listening' | 'transcribing';
  /** Live listening: sentence after sentence until stopped. */
  live: boolean;
  level: number;
}>({
  state: 'idle',
  live: false,
  level: 0,
});

/** Start listening. Call once per window. */
export async function connectSession(): Promise<void> {
  // Listen first, then ask for the current state: nothing is missed in
  // between, and a failed question never leaves this window deaf.
  await Promise.all([
    onSessionState((p) => {
      session.state = p.state;
      if (p.message) {
        session.message = p.message;
        session.heard = null;
      }
      if (p.state !== 'acting') session.acting = null;
    }),
    onMessage((m) => {
      session.message = m;
      session.heard = null;
    }),
    onActing((d) => (session.acting = d)),
    onQueue((n) => (session.queued = n)),
    onSpent((u) => (session.spentUsd = u / 1_000_000)),
    onConfirm((c) => (session.confirm = { ...c, deadline: Date.now() + c.timeout_ms })),
    onVoiceState((v) => {
      if (v.state === 'heard') {
        session.heard = `“${v.text}”`;
        return;
      }
      voice.state = v.state;
      voice.live = v.state === 'listening' && v.live;
      voice.level = 0;
    }),
    onVoiceLevel((l) => (voice.level = l)),
    onConfirmDone((id) => {
      if (session.confirm?.id === id) session.confirm = null;
    }),
  ]).catch(() => {
    /* not running inside Tauri (e.g. plain `vite` in a browser) */
  });
  try {
    session.state = await api.getSessionState();
    session.queued = await api.queuedCount();
  } catch (e) {
    console.warn('could not read the session state', e);
  }
}

/** Words shown to the user for each state. */
export const stateLabel: Record<SessionState, string> = {
  idle: 'Ready',
  listening: 'Listening…',
  planning: 'Thinking…',
  acting: 'Working…',
  observing: 'Looking…',
  awaiting_confirm: 'Waiting for your OK',
  done: 'Done',
  interrupted: 'You took over',
  failed: 'Stopped',
};
