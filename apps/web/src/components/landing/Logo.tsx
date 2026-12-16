/** Kairo mark: a rounded tile with a "K" and a volt-green dot (matches the app icon). */
export function Logo({ size = 28 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 64 64" aria-hidden="true">
      <defs>
        <linearGradient id="kairo-logo" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#ff7a7a" />
          <stop offset="1" stopColor="#e5484d" />
        </linearGradient>
      </defs>
      <rect width="64" height="64" rx="15" fill="url(#kairo-logo)" />
      <path
        d="M21 16v32M23 34l19-18M29 28l14 20"
        stroke="#fff"
        strokeWidth="6.5"
        strokeLinecap="round"
        fill="none"
      />
      <circle cx="47" cy="17" r="5" fill="#ffffff" />
    </svg>
  );
}
