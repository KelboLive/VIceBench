/**
 * Hotkeys are saved under the backend's own key names (`Slash`, `Num1`,
 * `PageUp`; see `input_macro/codec.rs`). These turn what the browser reports for
 * a key press into that name, and the name into what's printed on the key.
 */
const RENAMED: Record<string, string> = {
  Period: 'Dot',
  Semicolon: 'SemiColon',
  Backquote: 'BackQuote',
  Backslash: 'BackSlash',
  BracketLeft: 'LeftBracket',
  BracketRight: 'RightBracket',
  ArrowUp: 'UpArrow',
  ArrowDown: 'DownArrow',
  ArrowLeft: 'LeftArrow',
  ArrowRight: 'RightArrow',
  Enter: 'Return',
  NumpadAdd: 'KpPlus',
  NumpadSubtract: 'KpMinus',
  NumpadMultiply: 'KpMultiply',
  NumpadDivide: 'KpDivide',
  NumpadEnter: 'KpReturn',
  NumpadDecimal: 'KpDelete',
};

const SAME = new Set([
  'Slash', 'Comma', 'Quote', 'Minus', 'Equal', 'Insert', 'Delete', 'Home', 'End', 'PageUp',
  'PageDown', 'Space', 'Tab', 'Backspace', 'CapsLock', 'ScrollLock', 'Pause', 'PrintScreen', 'NumLock',
]);

/** The backend's name for a key press, or null for one that can't be a hotkey. */
export function keyName(code: string): string | null {
  if (code in RENAMED) return RENAMED[code];
  if (SAME.has(code) || /^Key[A-Z]$/.test(code) || /^F([1-9]|1[0-2])$/.test(code)) return code;
  if (/^Digit\d$/.test(code)) return `Num${code.slice(5)}`;
  if (/^Numpad\d$/.test(code)) return `Kp${code.slice(6)}`;
  return null;
}

const CAPS: Record<string, string> = {
  PageUp: 'PgUp',
  PageDown: 'PgDn',
  Delete: 'Del',
  Return: 'Enter',
  Escape: 'Esc',
  BackSlash: '\\',
  Slash: '/',
  Dot: '.',
  Comma: ',',
  SemiColon: ';',
  Quote: "'",
  BackQuote: '`',
  Minus: '-',
  Equal: '=',
  LeftBracket: '[',
  RightBracket: ']',
  UpArrow: 'Up',
  DownArrow: 'Down',
  LeftArrow: 'Left',
  RightArrow: 'Right',
};

/** What a key is called on the keyboard. The same as `key_cap` in the backend. */
export function keyCap(name: string): string {
  return CAPS[name] ?? name.replace(/^Key(?=[A-Z]$)|^Num(?=\d$)/, '');
}
