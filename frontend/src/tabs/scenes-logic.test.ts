/**
 * Pure-logic tests for the Scenes tab's densBars helper: a deterministic
 * FNV-1a-seeded pseudo-random bar chart used as a density fingerprint.
 */
import { describe, expect, it } from 'vitest';

import { densBars, vehicleKeyHex } from './Scenes';

describe('densBars', () => {
  it('always produces 26 bars', () => {
    expect(densBars('Downtown Cruise')).toHaveLength(26);
    expect(densBars('')).toHaveLength(26);
  });

  it('every bar is an integer in the 16..100 range', () => {
    const bars = densBars('Mayhem Lap');
    for (const bar of bars) {
      expect(Number.isInteger(bar)).toBe(true);
      expect(bar).toBeGreaterThanOrEqual(16);
      expect(bar).toBeLessThanOrEqual(100);
    }
  });

  it('the same seed always produces the same bars', () => {
    expect(densBars('Downtown Cruise')).toEqual(densBars('Downtown Cruise'));
  });

  it('different seeds produce different bars', () => {
    expect(densBars('Downtown Cruise')).not.toEqual(densBars('Mayhem Lap'));
    expect(densBars('a')).not.toEqual(densBars('b'));
  });

  it('the empty seed still produces a valid fingerprint', () => {
    const bars = densBars('');
    expect(bars.every((b) => Number.isInteger(b) && b >= 16 && b <= 100)).toBe(true);
  });
});

describe('vehicleKeyHex', () => {
  it('formats a valid decimal key as hex', () => {
    expect(vehicleKeyHex('10887769197653048297')).toBe('0x971920663e8cbbe9');
    expect(vehicleKeyHex('10878337552373626857')).toBe('0x96f79e5e3405b7e9');
  });

  it('falls back to the raw value for a malformed key instead of throwing', () => {
    // The backend validates the key on load, but a hand-edited scene file
    // could still carry garbage — a throw inside render would take the whole
    // tab down with the ErrorBoundary, so the raw value is shown instead.
    // (Empty/whitespace strings parse as 0 rather than throwing, so they
    // render as 0x0 — harmless; only non-numeric strings throw.)
    expect(vehicleKeyHex('not-a-number')).toBe('not-a-number');
    expect(vehicleKeyHex('12abc')).toBe('12abc');
    expect(vehicleKeyHex('')).toBe('0x0');
  });
});
