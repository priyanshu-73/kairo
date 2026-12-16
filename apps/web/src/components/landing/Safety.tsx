'use client';

import type { MouseEvent, ReactNode } from 'react';
import { Reveal } from './Reveal';

/** Bento grid of safety features. Each card has a spotlight that follows the cursor. */
export function Safety() {
  return (
    <section className="section" id="safety">
      <Reveal className="section__head section__head--center">
        <h2 className="h2">
          Fast hands.
          <br />
          <span className="dim">Careful ones too.</span>
        </h2>
        <p className="lead">
          Kairo moves quickly, so it’s built with brakes everywhere. You’re always in charge.
        </p>
      </Reveal>

      <div className="bento">
        <Card
          className="bento--wide"
          title="Asks before anything risky."
          text="Send, delete, pay, submit, or a scary terminal command: Kairo pauses and counts down until you say yes."
        >
          <div className="viz-confirm">
            <div className="viz-confirm__chip">
              <span className="ring" />
              <span>
                <b>Delete 214 files?</b>
                <small>This can’t be undone.</small>
              </span>
              <span className="no">No</span>
              <span className="yes">Yes</span>
            </div>
          </div>
        </Card>
        <Card
          title="Touch the mouse. It stops."
          text="Your hands always win. Kairo steps aside the instant you move."
        >
          <div className="viz-takeover">
            <span className="c c--kairo" />
            <span className="c c--you" />
            <span className="stop">Stopped</span>
          </div>
        </Card>
        <Card
          title="Shows you, on your screen."
          text="Circles, arrows and labels drawn on a see-through overlay, so you can follow along or learn."
        >
          <div className="viz-draw">
            <span className="btnmock">Layer mask</span>
            <svg viewBox="0 0 200 80">
              <ellipse cx="100" cy="40" rx="86" ry="30" pathLength={100} />
            </svg>
            <span className="lbl">Click here</span>
          </div>
        </Card>
        <Card
          className="bento--wide"
          title="A kill switch that always works."
          text="Ctrl + Alt + Esc stops everything, from anywhere, in any state. Plus a spending cap per session."
        >
          <div className="viz-kill">
            <span className="k">Ctrl</span>+<span className="k">Alt</span>+
            <span className="k k--esc">Esc</span>
          </div>
        </Card>
        <Card
          className="bento--half"
          title="Screens stay in memory."
          text="Screenshots and audio are never saved. They go only to the AI you chose."
        >
          <div className="viz-mem">
            {Array.from({ length: 9 }, (_, i) => (
              <span key={i} style={{ ['--i' as string]: i }} />
            ))}
          </div>
        </Card>
        <Card
          className="bento--half"
          title="Keys stay in your keyring."
          text="Your API keys live in your system's encrypted keyring, never in a file, a log or our servers."
        >
          <div className="viz-key">
            <span className="keyval">
              <span>sk-demo-7f3a…c91e</span>
            </span>
            <span className="lock">🔒</span>
          </div>
        </Card>
      </div>
    </section>
  );
}

function Card({
  title,
  text,
  children,
  className = '',
}: {
  title: string;
  text: string;
  children: ReactNode;
  className?: string;
}) {
  const onMove = (e: MouseEvent<HTMLDivElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    e.currentTarget.style.setProperty('--mx', `${e.clientX - r.left}px`);
    e.currentTarget.style.setProperty('--my', `${e.clientY - r.top}px`);
  };
  return (
    <Reveal className={`bento__cell ${className}`}>
      <div className="spot" onMouseMove={onMove}>
        <div className="spot__viz">{children}</div>
        <h3>{title}</h3>
        <p>{text}</p>
      </div>
    </Reveal>
  );
}
