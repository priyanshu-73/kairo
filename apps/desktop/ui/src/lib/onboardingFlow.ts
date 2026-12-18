/**
 * The first-run flow as plain rules (after freefall's `OnboardingFlow`).
 *
 * Three steps on screen (AI, Permissions, Voice), then an optional practice
 * run. The AI tab has two pages: pick the AI, then what is sent and to whom.
 *
 * Two pages are gates that Skip never passes:
 * - `share`: nothing moves past it until the consent covers everyone who
 *   would receive data;
 * - `permissions`: Continue works without every grant (some can only be
 *   given later), but the page is always shown, unless all are already
 *   allowed, then it is passed over.
 */
export type Step = 'agent' | 'share' | 'permissions' | 'voice' | 'practice';
export type Tab = 'agent' | 'permissions' | 'voice';

export const STEPS: Step[] = ['agent', 'share', 'permissions', 'voice', 'practice'];
export const TABS: { id: Tab; name: string }[] = [
  { id: 'agent', name: 'AI' },
  { id: 'permissions', name: 'Permissions' },
  { id: 'voice', name: 'Voice' },
];

const index = (s: Step) => STEPS.indexOf(s);

/** The tab a page belongs to; practice has none. */
export function tabOf(s: Step): Tab | null {
  if (s === 'agent' || s === 'share') return 'agent';
  if (s === 'permissions' || s === 'voice') return s;
  return null;
}

export const isGate = (s: Step) => s === 'share' || s === 'permissions';

export interface Facts {
  /** The consent covers everyone who would receive data now. */
  consentCovered: boolean;
  /** Every permission is already allowed. */
  permissionsGranted: boolean;
}

export interface Flow {
  step: Step;
  seen: Step[];
}

export const start = (): Flow => ({ step: 'agent', seen: ['agent'] });

const go = (f: Flow, s: Step): Flow => ({ step: s, seen: f.seen.includes(s) ? f.seen : [...f.seen, s] });

/** Everything after the share page needs the consent. */
export const canEnter = (f: Flow, s: Step, x: Facts) =>
  index(s) <= index('share') || (x.consentCovered && f.seen.includes('share'));

export const canGoBack = (f: Flow) => f.step !== 'agent';

/** Skip: on the AI page (lands on the disclosure) and on Voice (lands on practice). */
export const canSkip = (f: Flow) => f.step === 'agent' || f.step === 'voice';

/** Done needs the consent, and the share and permissions pages shown. */
export const canFinish = (f: Flow, x: Facts) =>
  x.consentCovered && f.seen.includes('share') && f.seen.includes('permissions');

/** Continue. `null` when refused; `'done'` on the last page. */
export function next(f: Flow, x: Facts): Flow | 'done' | null {
  if (f.step === 'share' && !x.consentCovered) return null;
  if (f.step === 'practice') return canFinish(f, x) ? 'done' : null;
  let n = STEPS[index(f.step) + 1];
  if (!n) return 'done';
  if (!canEnter(f, n, x)) return null;
  if (n === 'permissions' && x.permissionsGranted) {
    f = go(f, 'permissions');
    n = 'voice';
  }
  return go(f, n);
}

export function back(f: Flow): Flow | null {
  const p = STEPS[index(f.step) - 1];
  return p && canGoBack(f) ? go(f, p) : null;
}

/** Where Skip goes: the next gate, else practice. Never past a gate. */
export function skip(f: Flow, x: Facts): Flow | null {
  if (!canSkip(f)) return null;
  const target = STEPS.find((s) => index(s) > index(f.step) && isGate(s)) ?? 'practice';
  return canEnter(f, target, x) ? go(f, target) : null;
}

/** Jump to a page the window was asked to show, through the same gates. */
export function jump(f: Flow, s: Step, x: Facts): Flow {
  let flow = f;
  if (index(s) <= index(flow.step)) return go(flow, s);
  while (index(flow.step) < index(s)) {
    const n = next(flow, x);
    if (n === null || n === 'done') break;
    flow = n;
  }
  return flow;
}

/** Where a first run left off, reached through the same moves and gates. */
export function resume(saved: string | null, x: Facts): Flow {
  const target = STEPS.find((s) => s === saved);
  return target ? jump(start(), target, x) : start();
}
