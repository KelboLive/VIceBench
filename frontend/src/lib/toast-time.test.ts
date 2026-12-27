import { describe, expect, it } from 'vitest';

import { toastTime } from './toast-time';

const LONG =
  "PresentMon is running but isn't reporting any frames, so the frame rate comes from the game's window title instead. It's less detailed.";

describe('toastTime', () => {
  it('keeps a short note short', () => {
    expect(toastTime('Saved.', 'Info')).toBe(3500);
  });
  it('gives a long message time to be read', () => {
    expect(toastTime(LONG, 'Warn')).toBeGreaterThan(10000);
    expect(toastTime(LONG, 'Info')).toBe(9000);
  });
  it('keeps warnings and errors longer, but not for ever', () => {
    expect(toastTime('No.', 'Warn')).toBe(8000);
    expect(toastTime('No.', 'Error')).toBe(15000);
    expect(toastTime('x'.repeat(2000), 'Error')).toBe(30000);
  });
  it('leaves time to press what is on it', () => {
    expect(toastTime('Saved.', 'Info', true)).toBe(8000);
  });
});
