/**
 * Pure-logic tests for the AbTest tab's callTone helper: the noise-band
 * call token maps to the pill tone shown next to each arm.
 */
import { describe, expect, it } from 'vitest';

import { callTone } from './abtest/meta';

describe('callTone', () => {
  it('LikelyReal gets the accent tone', () => {
    expect(callTone('LikelyReal')).toBe('accent');
  });

  it('InsufficientData gets the warn tone', () => {
    expect(callTone('InsufficientData')).toBe('warn');
  });

  it('every other call falls back to the default tone', () => {
    expect(callTone('Control')).toBe('default');
    expect(callTone('WithinNoise')).toBe('default');
  });
});
