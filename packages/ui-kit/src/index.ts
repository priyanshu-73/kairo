/**
 * Kairo design tokens for TypeScript code (charts, canvas drawing on the overlay…).
 * Keep in sync with `tokens.css`.
 */
export const colors = {
  bg: '#11131c',
  bgRaised: '#1a1d29',
  border: '#2a2e3d',
  text: '#f5f6fa',
  textDim: '#9aa0b4',
  accent: '#ff6363',
  danger: '#ffb547',
  ok: '#3ddc97',
} as const;

export const radius = 14;

export type ColorName = keyof typeof colors;
