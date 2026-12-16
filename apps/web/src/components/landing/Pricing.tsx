import { Reveal } from './Reveal';
import { GITHUB, RELEASES } from './constants/links';

export function Pricing() {
  return (
    <section className="section" id="pricing">
      <Reveal className="section__head section__head--center">
        <h2 className="h2">
          Free and open source.
          <br />
          <span className="dim">Cloud when you want it.</span>
        </h2>
      </Reveal>
      <div className="plans">
        <Reveal className="plan">
          <h3>Kairo</h3>
          <div className="plan__price">
            Free <small>forever</small>
          </div>
          <ul>
            <li>Every local feature</li>
            <li>Your own API keys, or local models</li>
            <li>Voice, overlay, safety engine</li>
            <li>Apache-2.0 open source</li>
          </ul>
          <a className="btn btn--light" href={RELEASES}>
            Download
          </a>
        </Reveal>
        <Reveal className="plan plan--hot" delay={100}>
          <span className="plan__badge">Coming soon</span>
          <h3>Kairo Cloud</h3>
          <div className="plan__price">
            Pro <small>&amp; Team plans</small>
          </div>
          <ul>
            <li>No API key needed: just sign in</li>
            <li>Faster “turbo” model routing</li>
            <li>Sync settings across devices</li>
            <li>Team safety policies, audit log, SSO</li>
          </ul>
          <a className="btn btn--primary" href={GITHUB}>
            Follow on GitHub
          </a>
        </Reveal>
      </div>
    </section>
  );
}
