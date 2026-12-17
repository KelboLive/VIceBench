/**
 * Pure-logic tests for the display formatting helpers in lib/format.ts.
 * These shape what the screen shows; the tests pin the exact strings the UI
 * renders (acronym caps, sentence case, clock padding, date slicing).
 */
import { describe, expect, it } from 'vitest';

import { dispVal, fmtClock, fmtMmSs, fmtRecordedDate, fmtRunDate, mbToGb } from './format';

describe('dispVal', () => {
  it('empty token stays empty', () => {
    expect(dispVal('')).toBe('');
  });

  it('known acronyms keep their caps', () => {
    expect(dispVal('off')).toBe('Off');
    expect(dispVal('on')).toBe('On');
    expect(dispVal('dlss')).toBe('DLSS');
    expect(dispVal('fsr')).toBe('FSR');
    expect(dispVal('xess')).toBe('XeSS');
    expect(dispVal('cas')).toBe('CAS');
    expect(dispVal('rcas')).toBe('RCAS');
  });

  it('unknown tokens get sentence case (first char uppercased, rest untouched)', () => {
    expect(dispVal('ultra')).toBe('Ultra');
    expect(dispVal('high')).toBe('High');
    expect(dispVal('frame_gen_2')).toBe('Frame_gen_2');
  });

  it('acronym lookup is exact-lowercase only; already-cased tokens pass through sentence case', () => {
    // 'DLSS' is not a key in the acronym map, but sentence case leaves it as-is.
    expect(dispVal('DLSS')).toBe('DLSS');
    expect(dispVal('Off')).toBe('Off');
  });
});

describe('fmtClock', () => {
  it('seconds under a minute render as m:ss with zero-padded seconds', () => {
    expect(fmtClock(0)).toBe('0:00');
    expect(fmtClock(9)).toBe('0:09');
    expect(fmtClock(59)).toBe('0:59');
  });

  it('whole minutes and beyond render as m:ss', () => {
    expect(fmtClock(60)).toBe('1:00');
    expect(fmtClock(65)).toBe('1:05');
    expect(fmtClock(3599)).toBe('59:59');
    expect(fmtClock(3600)).toBe('60:00');
  });

  it('fractional seconds are floored, not rounded', () => {
    expect(fmtClock(59.9)).toBe('0:59');
    expect(fmtClock(90.7)).toBe('1:30');
  });
});

describe('fmtMmSs', () => {
  it('pads both minutes and seconds to two digits', () => {
    expect(fmtMmSs(0)).toBe('00:00');
    expect(fmtMmSs(9)).toBe('00:09');
    expect(fmtMmSs(65)).toBe('01:05');
    expect(fmtMmSs(600)).toBe('10:00');
  });

  it('does not pad minutes past 99', () => {
    expect(fmtMmSs(6001)).toBe('100:01');
  });
});

describe('mbToGb', () => {
  it('divides by 1024', () => {
    expect(mbToGb(1024)).toBe(1);
    expect(mbToGb(2048)).toBe(2);
    expect(mbToGb(0)).toBe(0);
  });

  it('keeps fractional results', () => {
    expect(mbToGb(512)).toBe(0.5);
    expect(mbToGb(8192)).toBe(8);
  });
});

describe('fmtRunDate', () => {
  it('formats a valid ISO timestamp as local YYYY-MM-DD HH:MM', () => {
    // Build the expectation from Date itself so the test holds in any TZ:
    // fmtRunDate renders in local time, so construct a local-time input.
    const d = new Date(2026, 11, 10, 14, 30, 0);
    expect(fmtRunDate(d.toISOString())).toBe('2026-12-10 14:30');
  });

  it('returns the input unchanged for an unparseable date', () => {
    expect(fmtRunDate('not-a-date')).toBe('not-a-date');
    expect(fmtRunDate('')).toBe('');
  });
});

describe('fmtRecordedDate', () => {
  it('returns null for null and empty string', () => {
    expect(fmtRecordedDate(null)).toBeNull();
    expect(fmtRecordedDate('')).toBeNull();
  });

  it('slices the date part off an RFC3339 timestamp', () => {
    expect(fmtRecordedDate('2026-12-10T14:30:00Z')).toBe('2026-12-10');
    expect(fmtRecordedDate('2026-12-10T14:30:00+02:00')).toBe('2026-12-10');
  });

  it('passes a plain date through unchanged', () => {
    expect(fmtRecordedDate('2026-12-10')).toBe('2026-12-10');
  });

  it('returns non-date input unchanged', () => {
    expect(fmtRecordedDate('yesterday-ish')).toBe('yesterday-ish');
  });
});
