import { Reveal } from './Reveal';
import { RELEASES } from './constants/links';

/** Closing call to action with a slowly rotating 3D glass cube. */
export function FinalCta() {
  return (
    <section className="final">
      <div className="cube-scene" aria-hidden="true">
        <div className="cube">
          {['front', 'back', 'right', 'left', 'top', 'bottom'].map((f) => (
            <span key={f} className={`cube__face cube__face--${f}`}>
              {f === 'front' && 'K'}
            </span>
          ))}
        </div>
        <div className="cube-shadow" />
      </div>
      <Reveal>
        <h2 className="final__title">Let go of the mouse.</h2>
        <p className="lead">Download Kairo and use it free with your own key.</p>
        <div className="hero__ctas">
          <a className="btn btn--primary btn--lg" href={RELEASES}>
            Download for Linux
          </a>
          <a className="btn btn--glass btn--lg" href={RELEASES}>
            Download for Windows
          </a>
        </div>
      </Reveal>
    </section>
  );
}
