import { SLATS } from './constants/heroBackground';

/**
 * Hero background: crisp diagonal light slats (SVG) with a bloom layer,
 * a slow light sweep clipped to the slats, a fading grid and film grain.
 * Pure SVG/CSS — no images, scales to any screen, respects reduced motion.
 */

// [x offset, width, brightness] for each slat, left → right.
function Slats({ id }: { id: string }) {
  return (
    <>
      {SLATS.map(([x, w, b], i) => (
        <rect
          key={`${id}-${i}`}
          x={x}
          y={-200}
          width={w}
          height={1300}
          rx={w / 2}
          fill="url(#slat-fill)"
          opacity={b}
        />
      ))}
    </>
  );
}

export function HeroBackground() {
  return (
    <div className="hero-bg" aria-hidden="true">
      <div className="hero-bg__grid" />
      <svg className="hero-bg__rays" viewBox="0 0 1600 1000" preserveAspectRatio="xMidYMid slice">
        <defs>
          {/* Along each slat: dark → red → hot coral core → red → dark */}
          <linearGradient id="slat-fill" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0.12" stopColor="#ff6363" stopOpacity="0" />
            <stop offset="0.36" stopColor="#ff6363" stopOpacity="0.55" />
            <stop offset="0.47" stopColor="#ffb4a2" stopOpacity="1" />
            <stop offset="0.53" stopColor="#ff7a6b" stopOpacity="0.9" />
            <stop offset="0.7" stopColor="#e5484d" stopOpacity="0.25" />
            <stop offset="0.86" stopColor="#e5484d" stopOpacity="0" />
          </linearGradient>
          {/* The sweep: a soft white band */}
          <linearGradient id="sweep" x1="0" y1="0" x2="1" y2="0">
            <stop offset="0" stopColor="#fff" stopOpacity="0" />
            <stop offset="0.5" stopColor="#fff" stopOpacity="0.55" />
            <stop offset="1" stopColor="#fff" stopOpacity="0" />
          </linearGradient>
          <radialGradient id="ray-fade" cx="0.66" cy="0.34" r="0.6">
            <stop offset="0.25" stopColor="#fff" />
            <stop offset="1" stopColor="#fff" stopOpacity="0" />
          </radialGradient>
          <mask id="ray-mask">
            <rect width="1600" height="1000" fill="url(#ray-fade)" />
          </mask>
          <clipPath id="slat-clip">
            <Slats id="clip" />
          </clipPath>
          <filter id="bloom" x="-50%" y="-50%" width="200%" height="200%">
            <feGaussianBlur stdDeviation="26" />
          </filter>
        </defs>

        <g mask="url(#ray-mask)">
          {/* slats laid out as a fan, tilted like light through blinds */}
          <g className="hero-bg__fan" transform="translate(900 -60) rotate(34 280 500)">
            <g filter="url(#bloom)" opacity="0.75">
              <Slats id="bloom" />
            </g>
            <Slats id="crisp" />
            {/* fine highlight on each slat's left edge */}
            {SLATS.map(([x, , b], i) => (
              <rect
                key={`edge-${i}`}
                x={x}
                y={-200}
                width={1}
                height={1300}
                fill="#fff"
                opacity={0.1 * b}
              />
            ))}
            <g clipPath="url(#slat-clip)">
              <rect
                className="hero-bg__sweep"
                x={-300}
                y={-200}
                width={260}
                height={1300}
                fill="url(#sweep)"
              />
            </g>
          </g>
        </g>
      </svg>
      <div className="hero-bg__pocket" />
      <div className="hero-bg__grain" />
    </div>
  );
}
