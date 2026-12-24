/** Pure-logic tests for the Scenes tab's helpers. */
import { describe, expect, it } from 'vitest';

import { sceneLine } from './scenes/helpers';
import { vehicleKeyHex } from './Scenes';

describe('sceneLine', () => {
  it('says what a run of the scene will do, and for how long', () => {
    const none = { event_count: 0, cam_waypoint_count: 0, waypoint_count: 0, on_foot: false, duration_s: 0 };
    expect(sceneLine({ ...none, event_count: 1284, waypoint_count: 40, duration_s: 78 })).toBe('Replays what you recorded, 1:18');
    expect(sceneLine({ ...none, cam_waypoint_count: 12 })).toBe('Camera flight, 12 stops');
    expect(sceneLine({ ...none, waypoint_count: 40 })).toBe('The game drives a route');
    expect(sceneLine({ ...none, waypoint_count: 40, on_foot: true })).toBe('The game walks a route');
    expect(sceneLine(none)).toBe('Stands still');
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
