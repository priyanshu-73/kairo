import { Reveal } from './Reveal';
import { DESKTOPS } from './constants/desktops';

/** Two marquees running in opposite directions: where Kairo runs. */
export function Desktops() {
  return (
    <section className="section desktops">
      <Reveal className="section__head section__head--center">
        <h2 className="h2">
          Built for <span className="grad">Linux</span> and <span className="grad">Windows</span>.
        </h2>
        <p className="lead">
          First-class Wayland support through desktop portals. Not a port, not an afterthought.
        </p>
      </Reveal>
      {[false, true].map((rev) => (
        <div className={`marquee ${rev ? 'marquee--rev' : ''}`} key={String(rev)} aria-hidden={rev}>
          <div className="marquee__track">
            {[...DESKTOPS, ...DESKTOPS].map((d, i) => (
              <span className="chip chip--big" key={i}>
                {d}
              </span>
            ))}
          </div>
        </div>
      ))}
    </section>
  );
}
