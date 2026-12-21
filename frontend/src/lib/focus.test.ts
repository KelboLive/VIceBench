import { describe, expect, it } from 'vitest';

import { FOCUS_ROWS, layerRow } from './focus';

describe('layerRow', () => {
  it('maps the built-in layers to their dedicated folder rows', () => {
    expect(layerRow('vodka')).toBe(FOCUS_ROWS.vodka);
    expect(layerRow('larpmorebetter')).toBe(FOCUS_ROWS.larpMoreBetter);
    expect(layerRow('larpcity')).toBe(FOCUS_ROWS.larpCity);
  });

  it('gives a runtime layer a stable dynamic row id', () => {
    expect(layerRow('runtime_generic')).toBe('layer:runtime_generic');
  });
});
