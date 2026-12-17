/**
 * Pure-logic tests for the GameSettings tab's groupOf helper: the old UI's
 * grouping of setting rows (experimental / hdr / picture).
 */
import { describe, expect, it } from 'vitest';

import type { SettingRow } from '../lib/api';
import { groupOf } from './GameSettings';

function row(overrides: Partial<SettingRow> = {}): SettingRow {
  return {
    key: 'vsync',
    label: 'VSync',
    about: 'Wait for the display refresh',
    page: 'picture',
    choices: [],
    when: { kind: 'now', reason: null },
    env: null,
    ...overrides,
  };
}

describe('groupOf', () => {
  it('untested rows group as experimental', () => {
    expect(groupOf(row({ page: 'untested', key: 'some_flag' }))).toBe('experimental');
  });

  it('Picture keys starting with "hdr" group as hdr', () => {
    expect(groupOf(row({ page: 'picture', key: 'hdr_brightness' }))).toBe('hdr');
    expect(groupOf(row({ page: 'picture', key: 'hdr' }))).toBe('hdr');
  });

  it('everything else groups as picture', () => {
    expect(groupOf(row({ page: 'picture', key: 'brightness' }))).toBe('picture');
    expect(groupOf(row({ page: 'picture', key: 'vsync' }))).toBe('picture');
  });

  it('the untested check wins over the hdr prefix', () => {
    // page === 'untested' is checked first, so an "hdr" key there is
    // experimental, not hdr.
    expect(groupOf(row({ page: 'untested', key: 'hdr_peak' }))).toBe('experimental');
  });
});
