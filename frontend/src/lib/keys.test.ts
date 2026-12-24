import { describe, expect, it } from 'vitest';
import { keyCap, keyName } from './keys';

describe('keys', () => {
  it('turns a key press into the name it is saved under', () => {
    expect(['Slash', 'Period', 'Backslash', 'Digit4', 'Numpad4', 'KeyG', 'F9', 'ArrowUp'].map(keyName)).toEqual([
      'Slash', 'Dot', 'BackSlash', 'Num4', 'Kp4', 'KeyG', 'F9', 'UpArrow',
    ]);
  });

  it('refuses keys that cannot be a hotkey on their own', () => {
    expect(['ShiftLeft', 'ControlRight', 'AltLeft', 'Escape', 'F13', 'IntlBackslash'].map(keyName)).toEqual(
      Array(6).fill(null),
    );
  });

  it('shows what is printed on the key', () => {
    expect(['Slash', 'BackSlash', 'Dot', 'KeyG', 'Num4', 'NumLock', 'PageUp', 'F9'].map(keyCap)).toEqual([
      '/', '\\', '.', 'G', '4', 'NumLock', 'PgUp', 'F9',
    ]);
  });
});
