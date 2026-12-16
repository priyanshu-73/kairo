'use client';

import { useEffect, useRef, useState } from 'react';
import { PHRASES } from './constants/capabilities';

/** "What else can Kairo do?" — a paragraph whose phrases light up as you scroll through it. */
export function Capabilities() {
  const ref = useRef<HTMLParagraphElement | null>(null);
  const [lit, setLit] = useState(0);
  useEffect(() => {
    const on = () => {
      const el = ref.current;
      if (!el) return;
      const r = el.getBoundingClientRect();
      const vh = window.innerHeight;
      // 0 when the paragraph's top reaches 80% of the viewport, 1 when its bottom reaches 40%.
      const p = (vh * 0.8 - r.top) / (r.height + vh * 0.4);
      setLit(Math.max(0, Math.min(PHRASES.length, Math.round(p * PHRASES.length))));
    };
    on();
    window.addEventListener('scroll', on, { passive: true });
    return () => window.removeEventListener('scroll', on);
  }, []);
  return (
    <section className="section caps">
      <p ref={ref} className="caps__text">
        <span className="caps__q">What else can Kairo do? </span>
        {PHRASES.map((p, i) => (
          <span key={p} className={i < lit ? 'is-lit' : ''}>
            {p}{' '}
          </span>
        ))}
        <span className={`caps__more ${lit >= PHRASES.length ? 'is-lit' : ''}`}>
          Anything you can do with a mouse and keyboard.
        </span>
      </p>
    </section>
  );
}
