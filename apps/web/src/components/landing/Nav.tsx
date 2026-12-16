'use client';

import { useEffect, useState } from 'react';
import { GITHUB, RELEASES } from './constants/links';
import { Logo } from './Logo';
import { LINKS } from './constants/nav';

export function Nav() {
  const [scrolled, setScrolled] = useState(false);
  const [open, setOpen] = useState(false);

  useEffect(() => {
    const on = () => setScrolled(window.scrollY > 8);
    on();
    window.addEventListener('scroll', on, { passive: true });
    return () => window.removeEventListener('scroll', on);
  }, []);

  // Lock page scroll while the mobile menu is open; close it with Escape.
  useEffect(() => {
    document.body.style.overflow = open ? 'hidden' : '';
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && setOpen(false);
    window.addEventListener('keydown', onKey);
    return () => {
      document.body.style.overflow = '';
      window.removeEventListener('keydown', onKey);
    };
  }, [open]);

  return (
    <header className={`nav ${scrolled || open ? 'nav--scrolled' : ''} ${open ? 'nav--open' : ''}`}>
      <div className="nav__inner">
        <a
          href="#top"
          className="nav__brand"
          aria-label="Kairo home"
          onClick={() => setOpen(false)}
        >
          <Logo size={26} />
          <span>Kairo</span>
        </a>
        <nav className="nav__links" aria-label="Main">
          {LINKS.map(([label, href]) => (
            <a key={label} href={href}>
              {label}
            </a>
          ))}
        </nav>
        <div className="nav__cta">
          <a className="btn btn--ghost btn--sm nav__star" href={GITHUB}>
            ★ Star
          </a>
          <a className="btn btn--light btn--sm" href={RELEASES}>
            Download
          </a>
          <button
            className="nav__burger"
            aria-label={open ? 'Close menu' : 'Open menu'}
            aria-expanded={open}
            aria-controls="mobile-menu"
            onClick={() => setOpen((o) => !o)}
          >
            <span />
            <span />
          </button>
        </div>
      </div>
      <nav id="mobile-menu" className="nav__sheet" aria-label="Mobile" hidden={!open}>
        {LINKS.map(([label, href], i) => (
          <a
            key={label}
            href={href}
            onClick={() => setOpen(false)}
            style={{ animationDelay: `${i * 40}ms` }}
          >
            {label}
          </a>
        ))}
      </nav>
    </header>
  );
}
