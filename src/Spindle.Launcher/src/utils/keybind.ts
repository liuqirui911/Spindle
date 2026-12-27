const MODIFIER_CODES = new Set([
  'ShiftLeft',
  'ShiftRight',
  'ControlLeft',
  'ControlRight',
  'AltLeft',
  'AltRight',
  'MetaLeft',
  'MetaRight',
]);

const CODE_NAME_MAP: Record<string, string> = {
  Pause: 'PAUSE',
  ScrollLock: 'SCROLLLOCK',
  Insert: 'INSERT',
  Delete: 'DELETE',
  Home: 'HOME',
  End: 'END',
  PageUp: 'PAGEUP',
  PageDown: 'PAGEDOWN',
  Tab: 'TAB',
  CapsLock: 'CAPSLOCK',
  Backspace: 'BACKSPACE',
};

export function captureSpindleKey(event: KeyboardEvent): string | null {
  if (MODIFIER_CODES.has(event.code)) return null;
  if (event.code in CODE_NAME_MAP) return CODE_NAME_MAP[event.code];
  if (/^F([1-9]|1[0-2])$/.test(event.code)) return event.code;
  if (/^Key([A-Z])$/.test(event.code)) return event.code.slice(3);
  if (/^Digit([0-9])$/.test(event.code)) return event.code.slice(5);
  return null;
}
