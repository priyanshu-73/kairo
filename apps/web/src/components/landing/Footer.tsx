import { Logo } from './Logo';
import { DOCS, GITHUB, RELEASES } from './constants/links';

export function Footer() {
  const cols: [string, [string, string][]][] = [
    [
      'Product',
      [
        ['Download', RELEASES],
        ['How it works', '#how'],
        ['Safety', '#safety'],
        ['Pricing', '#pricing'],
      ],
    ],
    [
      'Developers',
      [
        ['GitHub', GITHUB],
        ['Docs', DOCS],
        ['Tech stack', `${DOCS}/TECH_STACK.md`],
        ['Contributing', `${GITHUB}/blob/main/CONTRIBUTING.md`],
      ],
    ],
    [
      'Project',
      [
        ['License', `${GITHUB}/blob/main/LICENSE`],
        ['Security', `${GITHUB}/blob/main/SECURITY.md`],
        ['Trademark', `${GITHUB}/blob/main/TRADEMARK.md`],
        ['Changelog', `${GITHUB}/blob/main/CHANGELOG.md`],
      ],
    ],
  ];
  return (
    <footer className="footer">
      <div className="footer__inner">
        <div className="footer__brand">
          <Logo size={30} />
          <p>Tell your computer what to do. Watch it happen.</p>
          <small>
            Kairo is an independent open-source project, not affiliated with any AI provider.
          </small>
        </div>
        {cols.map(([title, links]) => (
          <div key={title} className="footer__col">
            <h4>{title}</h4>
            {links.map(([label, href]) => (
              <a key={label} href={href}>
                {label}
              </a>
            ))}
          </div>
        ))}
      </div>
      <div className="footer__base">
        © {new Date().getFullYear()} Kairo contributors · Apache-2.0
      </div>
    </footer>
  );
}
