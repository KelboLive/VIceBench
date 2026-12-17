/**
 * Pure-logic tests for the Scenes tab's densBars helper: a deterministic
 * FNV-1a-seeded pseudo-random bar chart used as a density fingerprint.
 */
import { describe, expect, it } from 'vitest';

import { densBars } from './Scenes';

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
