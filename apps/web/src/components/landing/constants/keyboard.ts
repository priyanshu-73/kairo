export type Key = { label: string; w?: number; id?: string; sub?: string };

export const ROWS: Key[][] = [
  [
    { label: 'esc', w: 1.25 },
    ...'F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12'.split(' ').map((l) => ({ label: l })),
    { label: '⏻', w: 1.25 },
  ],
  [
    { label: '`' },
    ...'1234567890'.split('').map((l) => ({ label: l })),
    { label: '-' },
    { label: '=' },
    { label: 'backspace', w: 2 },
  ],
  [
    { label: 'tab', w: 1.5 },
    ...'QWERTYUIOP'.split('').map((l) => ({ label: l })),
    { label: '[' },
    { label: ']' },
    { label: '\\', w: 1.5 },
  ],
  [
    { label: 'caps', w: 1.75 },
    ...'ASDFGHJKL'.split('').map((l) => ({ label: l, id: l === 'K' ? 'k' : undefined })),
    { label: ';' },
    { label: "'" },
    { label: 'enter', w: 2.25 },
  ],
  [
    { label: 'shift', w: 2.25 },
    ...'ZXCVBNM'.split('').map((l) => ({ label: l })),
    { label: ',' },
    { label: '.' },
    { label: '/' },
    { label: 'shift', w: 2.75 },
  ],
  [
    { label: 'ctrl', w: 1.5, id: 'ctrl' },
    { label: '❖', w: 1.25, sub: 'super' },
    { label: 'alt', w: 1.25, id: 'alt' },
    { label: '', w: 6.25, sub: 'space' },
    { label: 'alt', w: 1.25 },
    { label: 'fn', w: 1.25 },
    { label: 'ctrl', w: 1.5 },
  ],
];

export const CHORD = ['ctrl', 'alt', 'k']; // Kairo's hotkey: Ctrl + Alt + K
