'use client';

import { useEffect, useRef, useState } from 'react';
import { useInView } from './Reveal';
import { COMMAND, ITEMS } from './constants/heroDemo';

/**
 * The hero's live product demo: a scripted loop showing Kairo doing a real task
 * on a mock desktop app. Every animation step mirrors a real Kairo feature:
 * command bar → "Thinking…" → overlay frame → ghost cursor acting →
 * on-screen annotation → safety confirmation countdown → done.
 */

type Phase = 'idle' | 'bar' | 'typing' | 'thinking' | 'acting' | 'annotate' | 'confirm' | 'done';

interface Pt {
  x: number;
  y: number;
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export function HeroDemo() {
  const { ref: viewRef, inView } = useInView<HTMLDivElement>(0.25);
  const stage = useRef<HTMLDivElement | null>(null);
  const listRef = useRef<HTMLUListElement | null>(null);
  const checklistBtn = useRef<HTMLButtonElement | null>(null);
  const shareBtn = useRef<HTMLButtonElement | null>(null);

  const [phase, setPhase] = useState<Phase>('idle');
  const [typed, setTyped] = useState('');
  const [cursor, setCursor] = useState<Pt>({ x: 82, y: 86 });
  const [clicking, setClicking] = useState(false);
  const [selected, setSelected] = useState(0); // how many list items are highlighted
  const [checklist, setChecklist] = useState(false);
  const [checked, setChecked] = useState(0);
  const [countdown, setCountdown] = useState(3);

  // Position (in % of the stage) of the centre of an element.
  const centerOf = (el: Element | null, dx = 0.5, dy = 0.5): Pt => {
    const s = stage.current?.getBoundingClientRect();
    const r = el?.getBoundingClientRect();
    if (!s || !r) return { x: 50, y: 50 };
    return {
      x: ((r.left + r.width * dx - s.left) / s.width) * 100,
      y: ((r.top + r.height * dy - s.top) / s.height) * 100,
    };
  };

  useEffect(() => {
    if (!inView) return;
    const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (reduced) {
      setPhase('done');
      setTyped(COMMAND);
      setChecklist(true);
      setChecked(2);
      return;
    }

    let alive = true;
    const go = async () => {
      while (alive) {
        // reset
        setPhase('idle');
        setTyped('');
        setSelected(0);
        setChecklist(false);
        setChecked(0);
        setCountdown(3);
        setCursor({ x: 82, y: 86 });
        await sleep(900);
        if (!alive) return;

        // 1. You ask
        setPhase('bar');
        await sleep(450);
        setPhase('typing');
        for (let i = 1; i <= COMMAND.length && alive; i++) {
          setTyped(COMMAND.slice(0, i));
          await sleep(i % 9 === 0 ? 70 : 28);
        }
        await sleep(350);

        // 2. Kairo thinks
        setPhase('thinking');
        await sleep(1100);
        if (!alive) return;

        // 3. Kairo acts: select the list
        setPhase('acting');
        const items = listRef.current?.querySelectorAll('li');
        const first = items?.[0] ?? null;
        const last = items?.[items.length - 1] ?? null;
        setCursor(centerOf(first, 0.02, 0.5));
        await sleep(700);
        setClicking(true);
        for (let i = 1; i <= ITEMS.length && alive; i++) {
          setSelected(i);
          setCursor(centerOf(items?.[i - 1] ?? null, i === ITEMS.length ? 0.9 : 0.6, 0.5));
          await sleep(170);
        }
        setCursor(centerOf(last, 0.9, 0.6));
        setClicking(false);
        await sleep(350);

        // click "Checklist"
        setCursor(centerOf(checklistBtn.current));
        await sleep(650);
        setClicking(true);
        await sleep(160);
        setClicking(false);
        setChecklist(true);
        setSelected(0);
        await sleep(500);

        // tick the things already in the cart
        for (let i = 1; i <= 2 && alive; i++) {
          setCursor(centerOf(items?.[i - 1] ?? null, 0.035, 0.5));
          await sleep(450);
          setClicking(true);
          await sleep(140);
          setClicking(false);
          setChecked(i);
          await sleep(220);
        }

        // 4. Kairo shows you what it's about to do
        setPhase('annotate');
        setCursor(centerOf(shareBtn.current, 0.3, 0.55));
        await sleep(1300);

        // 5. Safety: sending needs your OK
        setPhase('confirm');
        for (let c = 3; c >= 1 && alive; c--) {
          setCountdown(c);
          await sleep(650);
        }
        setClicking(true);
        await sleep(150);
        setClicking(false);

        // 6. Done
        setPhase('done');
        await sleep(2600);
      }
    };
    void go();
    return () => {
      alive = false;
    };
  }, [inView]);

  const working =
    phase === 'thinking' || phase === 'acting' || phase === 'annotate' || phase === 'confirm';
  const barVisible = phase !== 'idle';
  const status =
    phase === 'thinking'
      ? 'Thinking…'
      : phase === 'acting' || phase === 'annotate'
        ? 'Working…'
        : phase === 'confirm'
          ? 'Waiting for your OK'
          : phase === 'done'
            ? 'Done'
            : 'Ready';

  return (
    <div ref={viewRef} className="demo">
      <div className="demo__chrome">
        <span className="dot dot--r" />
        <span className="dot dot--y" />
        <span className="dot dot--g" />
        <span className="demo__title">Notes — Shopping list</span>
      </div>

      <div ref={stage} className="demo__stage">
        {/* the "app" Kairo is controlling */}
        <div className="app">
          <div className="app__toolbar">
            <button className="tb" tabIndex={-1}>
              <b>B</b>
            </button>
            <button className="tb" tabIndex={-1}>
              <i>I</i>
            </button>
            <button className="tb" tabIndex={-1}>
              ≡
            </button>
            <button
              ref={checklistBtn}
              className={`tb tb--wide ${checklist ? 'tb--on' : ''}`}
              tabIndex={-1}
            >
              ☑ Checklist
            </button>
            <span className="tb__spacer" />
            <button ref={shareBtn} className="tb tb--share" tabIndex={-1}>
              Share
            </button>
          </div>
          <div className="app__doc">
            <h4>Shopping list</h4>
            <ul ref={listRef} className={checklist ? 'is-checklist' : ''}>
              {ITEMS.map((item, i) => (
                <li
                  key={item}
                  className={`${i < selected ? 'is-sel' : ''} ${i < checked ? 'is-done' : ''}`}
                >
                  <span className="box" aria-hidden="true" />
                  {item}
                </li>
              ))}
            </ul>
          </div>
        </div>

        {/* Kairo's overlay: glowing frame while in control */}
        <div className={`ov-frame ${working ? 'is-on' : ''}`} aria-hidden="true" />
        <div className={`ov-badge ${working ? 'is-on' : ''}`}>
          Kairo is working · move your mouse to take over
        </div>

        {/* annotation: circle around Share */}
        <Annotation
          on={phase === 'annotate' || phase === 'confirm'}
          at={centerOf(shareBtn.current)}
          label="Sharing with Sam"
        />

        {/* safety confirmation */}
        <div className={`confirm ${phase === 'confirm' ? 'is-on' : ''}`} role="status">
          <svg className="confirm__ring" viewBox="0 0 36 36" aria-hidden="true">
            <circle cx="18" cy="18" r="15" className="track" />
            <circle
              cx="18"
              cy="18"
              r="15"
              className="bar"
              style={{ strokeDashoffset: `${94 - (countdown / 3) * 94}` }}
            />
            <text x="18" y="22" textAnchor="middle">
              {countdown}
            </text>
          </svg>
          <div>
            <b>Send to Sam?</b>
            <small>Kairo asks before sending, deleting or paying.</small>
          </div>
          <span className="confirm__yes">Yes</span>
        </div>

        <div className={`toast ${phase === 'done' ? 'is-on' : ''}`}>✓ Shared with Sam</div>

        {/* command bar */}
        <div
          className={`cbar ${barVisible ? 'is-on' : ''} ${working || phase === 'done' ? 'is-docked' : ''}`}
        >
          <span className="cbar__logo">K</span>
          <span className="cbar__text">
            {typed || <span className="cbar__ph">Tell your computer what to do…</span>}
            {phase === 'typing' && <span className="caret" />}
          </span>
          <span
            className={`cbar__pill ${working ? 'is-busy' : ''} ${phase === 'done' ? 'is-done' : ''}`}
          >
            {status}
          </span>
        </div>

        {/* ghost cursor */}
        <div
          className={`ghost ${working ? 'is-on' : ''} ${clicking ? 'is-click' : ''}`}
          style={{ left: `${cursor.x}%`, top: `${cursor.y}%` }}
          aria-hidden="true"
        >
          <svg width="22" height="22" viewBox="0 0 24 24">
            <path d="M4 2l15 9-6.5 1.6L9.2 19z" fill="#ffffff" stroke="#0b0a0a" strokeWidth="1.5" />
          </svg>
          <span className="ghost__ring" />
        </div>
      </div>
    </div>
  );
}

function Annotation({ on, at, label }: { on: boolean; at: Pt; label: string }) {
  return (
    <div
      className={`annot ${on ? 'is-on' : ''}`}
      style={{ left: `${at.x}%`, top: `${at.y}%` }}
      aria-hidden="true"
    >
      <svg viewBox="0 0 120 60" className="annot__svg">
        <ellipse cx="60" cy="30" rx="54" ry="24" pathLength={100} />
      </svg>
      <span className="annot__label">{label}</span>
    </div>
  );
}
