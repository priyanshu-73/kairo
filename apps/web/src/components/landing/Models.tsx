import { Reveal } from './Reveal';
import { PROVIDERS } from './constants/models';

/** Bring-your-own-key strip: provider chips on an infinite marquee. */
export function Models() {
  return (
    <section className="section models" id="models">
      <Reveal className="section__head section__head--center">
        <h2 className="h2">
          Your models. <span className="grad">Your keys.</span>
        </h2>
        <p className="lead">
          Plug in the AI you already pay for, or run one on your own machine. Keys live in your
          system keyring, never in a file.
        </p>
      </Reveal>
      <div className="marquee" aria-label="Supported providers">
        <div className="marquee__track">
          {[...PROVIDERS, ...PROVIDERS].map((p, i) => (
            <span className="chip" key={i} aria-hidden={i >= PROVIDERS.length}>
              <span className="chip__dot" />
              {p}
            </span>
          ))}
        </div>
      </div>
    </section>
  );
}
