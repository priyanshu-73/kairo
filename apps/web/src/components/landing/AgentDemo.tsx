'use client';

import { useEffect, useState } from 'react';
import { Reveal, useInView } from './Reveal';
import { TASKS, STEPS, ANSWER } from './constants/agentDemo';

/**
 * "Meet your new pair of hands" — an agent window. Left: recent tasks.
 * Right: the selected task streams its steps one by one (spinner → check),
 * including a real safety pause, then the final answer types in.
 */

export function AgentDemo() {
  const { ref, inView } = useInView<HTMLDivElement>(0.3);
  const [shown, setShown] = useState(0);
  const [answer, setAnswer] = useState('');

  useEffect(() => {
    if (!inView) return;
    if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
      setShown(STEPS.length);
      setAnswer(ANSWER);
      return;
    }
    let alive = true;
    void (async () => {
      while (alive) {
        setShown(0);
        setAnswer('');
        await new Promise((r) => setTimeout(r, 600));
        for (let i = 1; i <= STEPS.length && alive; i++) {
          setShown(i);
          await new Promise((r) => setTimeout(r, STEPS[i - 1]?.warn ? 1700 : 850));
        }
        for (let i = 1; i <= ANSWER.length && alive; i++) {
          setAnswer(ANSWER.slice(0, i));
          await new Promise((r) => setTimeout(r, 18));
        }
        await new Promise((r) => setTimeout(r, 4000));
      }
    })();
    return () => {
      alive = false;
    };
  }, [inView]);

  return (
    <section className="section agent">
      <Reveal className="section__head section__head--center">
        <h2 className="h2">
          Meet your new <span className="grad">pair of hands.</span>
        </h2>
        <p className="lead">
          Describe the outcome. Kairo plans the steps, does them in your apps, and shows its work as
          it goes.
        </p>
      </Reveal>

      <Reveal delay={120}>
        <div ref={ref} className="win">
          <aside className="win__side">
            <div className="win__search">⌕ Search tasks</div>
            <small>Today</small>
            {TASKS.map((t, i) => (
              <div key={t} className={`win__item ${i === 0 ? 'is-on' : ''}`}>
                {t}
              </div>
            ))}
          </aside>
          <div className="win__main">
            <div className="win__head">
              <span>Expense report from receipts</span>
              <span className="model">Your model · BYOK</span>
            </div>
            <div className="bubble bubble--you">
              Turn the receipts in my Downloads into an expense report and submit it to Finance.
            </div>
            <ol className="steps">
              {STEPS.map((s, i) => {
                const state = i < shown - 1 ? 'done' : i === shown - 1 ? 'run' : 'wait';
                return (
                  <li key={s.text} className={`step step--${state} ${s.warn ? 'step--warn' : ''}`}>
                    <span className="step__icon">
                      {state === 'run' ? <span className="spin" /> : s.icon}
                    </span>
                    <span className="step__text">{s.text}</span>
                    {s.note && <span className="step__note">{s.note}</span>}
                  </li>
                );
              })}
            </ol>
            {answer && <div className="bubble bubble--kairo">{answer}</div>}
          </div>
        </div>
      </Reveal>
    </section>
  );
}
