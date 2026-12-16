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
  onSessionState,
  onSpent,
  type ConfirmRequest,
  type SessionState,
} from '../lib/ipc';

export const session = $state<{
  state: SessionState;
  message: string | null;
  acting: string | null;
  spentUsd: number;
  confirm: (ConfirmRequest & { deadline: number }) | null;
}>({
  state: 'idle',
  message: null,
  acting: null,
  spentUsd: 0,
  confirm: null,
});

/** Start listening. Call once per window. */
export async function connectSession(): Promise<void> {
  try {
    session.state = await api.getSessionState();
  } catch {
    /* not running inside Tauri (e.g. plain `vite` in a browser) */
    return;
  }
  await Promise.all([
    onSessionState((p) => {
      session.state = p.state;
      if (p.message) session.message = p.message;
      if (p.state !== 'acting') session.acting = null;
    }),
    onMessage((m) => (session.message = m)),
    onActing((d) => (session.acting = d)),
    onSpent((u) => (session.spentUsd = u / 1_000_000)),
    onConfirm((c) => (session.confirm = { ...c, deadline: Date.now() + c.timeout_ms })),
    onConfirmDone((id) => {
      if (session.confirm?.id === id) session.confirm = null;
    }),
  ]).catch(() => {});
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
