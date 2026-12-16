'use client';

import { useState } from 'react';
import { Reveal } from './Reveal';
import { type Card, TABS } from './constants/anyApp';

/**
 * "There's no integration for that. There doesn't need to be." — Kairo works
 * through the screen, so every app works. Tabs swap a row of task cards with a
 * staggered entrance; each card has a tiny animated preview.
 */

export function AnyApp() {
  const names = Object.keys(TABS);
  const [tab, setTab] = useState(names[0] ?? 'Productivity');
  return (
    <section className="section" id="apps">
      <Reveal className="section__head section__head--center">
        <h2 className="h2">
          There’s no integration for that.
          <br />
          <span className="dim">There doesn’t need to be.</span>
        </h2>
        <p className="lead">
          Kairo works through your screen, like you do. If you can use an app, Kairo can too: no
          plugins, no APIs.
        </p>
      </Reveal>

      <Reveal className="tabs" delay={100}>
        {names.map((n) => (
          <button
            key={n}
            className={`tab ${n === tab ? 'is-on' : ''}`}
            onClick={() => setTab(n)}
            aria-pressed={n === tab}
          >
            {n}
          </button>
        ))}
      </Reveal>

      <div className="cards" key={tab}>
        {(TABS[tab] ?? []).map((c, i) => (
          <article className="card" key={c.task} style={{ animationDelay: `${i * 70}ms` }}>
            <div className="card__app">
              <span className="card__icon">{c.app.slice(0, 1)}</span>
              {c.app}
            </div>
            <p className="card__task">“{c.task}”</p>
            <Preview kind={c.preview} />
          </article>
        ))}
      </div>
    </section>
  );
}

function Preview({ kind }: { kind: Card['preview'] }) {
  return (
    <div className={`pv pv--${kind}`} aria-hidden="true">
      {kind === 'sheet' &&
        Array.from({ length: 12 }, (_, i) => <span key={i} style={{ ['--i' as string]: i }} />)}
      {kind === 'code' && (
        <>
          <span className="ln w70" />
          <span className="ln w45 hl" />
          <span className="ln w85" />
          <span className="ln w30" />
          <span className="ln w60" />
        </>
      )}
      {kind === 'term' && (
        <>
          <span className="tline">$ rm -rf build/</span>
          <span className="tline ok">✓ asked first</span>
          <span className="tline">$ ./release.sh</span>
        </>
      )}
      {kind === 'canvas' && (
        <>
          <span className="blob" />
          <span className="sel" />
        </>
      )}
      {(kind === 'doc' || kind === 'mail') && (
        <>
          <span className="ln w40 bold" />
          <span className="ln w90" />
          <span className="ln w75" />
          <span className="ln w85" />
          {kind === 'mail' && <span className="send">Send</span>}
        </>
      )}
      {kind === 'browser' && (
        <>
          <span className="url" />
          <span className="tile-row">
            <span />
            <span />
            <span />
          </span>
        </>
      )}
      {kind === 'files' &&
        Array.from({ length: 8 }, (_, i) => (
          <span key={i} className="file" style={{ ['--i' as string]: i }} />
        ))}
      <span className="pv__cursor" />
    </div>
  );
}
