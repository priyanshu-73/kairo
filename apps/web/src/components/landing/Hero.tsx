import { HeroBackground } from './HeroBackground';
import { HeroDemo } from './HeroDemo';
import { GITHUB, RELEASES } from './constants/links';

export function Hero() {
  return (
    <section className="hero" id="top">
      <HeroBackground />

      <div className="hero__content">
        <div className="rise">
          <a className="pill" href={GITHUB}>
            <span className="pill__tag">New</span> Open source &amp; bring-your-own-key
            <span className="pill__arrow">→</span>
          </a>
        </div>
        <div className="rise" style={{ animationDelay: '80ms' }}>
          <h1 className="hero__title">
            Tell your computer
            <br />
            <span className="shimmer">what to do.</span>
          </h1>
        </div>
        <div className="rise" style={{ animationDelay: '160ms' }}>
          <p className="hero__sub">
            Kairo sees your screen and uses your mouse and keyboard for you. Just say it or type it,
            and watch it happen on <b>Linux</b> and <b>Windows</b>.
          </p>
        </div>
        <div className="rise hero__ctas" style={{ animationDelay: '240ms' }}>
          <a className="btn btn--primary btn--lg" href={RELEASES}>
            <LinuxIcon /> Download for Linux
          </a>
          <a className="btn btn--glass btn--lg" href={RELEASES}>
            <WindowsIcon /> Download for Windows
          </a>
        </div>
        <div className="rise" style={{ animationDelay: '300ms' }}>
          <p className="hero__fine">
            Free forever with your own API key · X11 &amp; Wayland · Windows 10/11
          </p>
        </div>
      </div>

      <div className="rise hero__demo-wrap" style={{ animationDelay: '200ms' }}>
        <HeroDemo />
      </div>
    </section>
  );
}

function LinuxIcon() {
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" aria-hidden="true" fill="currentColor">
      <path d="M12 2c-2.2 0-3.6 1.9-3.6 4.6 0 1.3.3 2.3-.5 3.6C6.6 12.3 5 14.4 5 17c0 .6.1 1.1.3 1.6-.6.4-1.3.6-1.3 1.4 0 1 1.2 1.2 2.6 1.6 1 .3 1.6.9 2.5.9.8 0 1.3-.5 1.8-.9h2.2c.5.4 1 .9 1.8.9.9 0 1.5-.6 2.5-.9 1.4-.4 2.6-.6 2.6-1.6 0-.8-.7-1-1.3-1.4.2-.5.3-1 .3-1.6 0-2.6-1.6-4.7-2.9-6.8-.8-1.3-.5-2.3-.5-3.6C15.6 3.9 14.2 2 12 2Zm-1.6 4.3c.4 0 .7.5.7 1.1s-.3 1.1-.7 1.1-.7-.5-.7-1.1.3-1.1.7-1.1Zm3.2 0c.4 0 .7.5.7 1.1s-.3 1.1-.7 1.1-.7-.5-.7-1.1.3-1.1.7-1.1ZM12 9.4c.9 0 2 .6 2 1s-1.1 1.2-2 1.2-2-.8-2-1.2.9-1 2-1Z" />
    </svg>
  );
}

function WindowsIcon() {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" aria-hidden="true" fill="currentColor">
      <path d="M2 4.3 10 3v8.2H2V4.3Zm9-1.4L22 1v10.2H11V2.9ZM2 12.8h8V21l-8-1.2v-7Zm9 0h11V23l-11-1.6v-8.6Z" />
    </svg>
  );
}
