'use client';

import { useEffect, useState } from 'react';
import { Reveal, useInView } from './Reveal';
import { RELEASES } from './constants/links';
import { ROWS, CHORD } from './constants/keyboard';

/**
 * "It's not about clicking faster" — a full keyboard whose keys ripple in a
 * wave when it scrolls into view, then periodically press Kairo's real
 * hotkey (Ctrl + Alt + K). Feature tiles float over the keys.
 */

export function Keyboard() {
  const { ref, inView } = useInView<HTMLDivElement>(0.25);
  const [wave, setWave] = useState(false);
  const [chord, setChord] = useState(0); // how many chord keys are held

  useEffect(() => {
    if (!inView) return;
    setWave(true);
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    let alive = true;
    const loop = async () => {
      await new Promise((r) => setTimeout(r, 1800));
      while (alive) {
        for (let i = 1; i <= 3 && alive; i++) {
          setChord(i);
          await new Promise((r) => setTimeout(r, 220));
        }
        await new Promise((r) => setTimeout(r, 700));
        setChord(0);
        await new Promise((r) => setTimeout(r, 3200));
      }
    };
    void loop();
    return () => {
      alive = false;
    };
  }, [inView]);

  return (
    <section className="section kb-section" id="how">
      <Reveal className="section__head">
        <h2 className="h2">
          It’s not about clicking faster.
          <br />
          <span className="dim">It’s about not having to click at all.</span>
        </h2>
        <a className="btn btn--light" href={RELEASES}>
          Download
        </a>
      </Reveal>

      <div ref={ref} className={`kb ${wave ? 'kb--wave' : ''}`}>
        <div className="kb__board">
          {ROWS.map((row, r) => (
            <div className="kb__row" key={r}>
              {row.map((k, c) => {
                const held = k.id
                  ? CHORD.indexOf(k.id) !== -1 && CHORD.indexOf(k.id) < chord
                  : false;
                return (
                  <span
                    key={`${r}-${c}`}
                    className={`key ${k.id ? 'key--chord' : ''} ${held ? 'is-held' : ''}`}
                    style={{
                      flexGrow: k.w ?? 1,
                      ['--d' as string]: `${(r * 14 + c) * 18}ms`,
                    }}
                  >
                    <span className="key__cap">
                      {k.label}
                      {k.sub && <small>{k.sub}</small>}
                    </span>
                  </span>
                );
              })}
            </div>
          ))}
        </div>

        <div className={`kb__hud ${chord === 3 ? 'is-on' : ''}`} aria-hidden="true">
          <span className="cbar__logo">K</span> Tell your computer what to do…
        </div>

        <div className="tile tile--a">
          <b>Fast.</b> Only sends what changed on screen.
        </div>
        <div className="tile tile--b">
          <b>Hands-free.</b>
          <br />
          Talk or type.
        </div>
        <div className="tile tile--c">
          <b>Yours.</b> Your models, your keys.
        </div>
        <div className="tile tile--d">
          <b>Interruptible.</b> Touch the mouse, it stops.
        </div>
      </div>
    </section>
  );
}
