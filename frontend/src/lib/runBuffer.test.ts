/**
 * Unit tests for the rolling-buffer lifecycle (lib/runBuffer.ts) — the pure
 * decision logic extracted from the store provider in state.tsx. Mirrors the
 * lifecycle rules documented in the module header: fresh/restart clear,
 * finished keeps, and both buffers are capped at GRAPH_WINDOW entries.
 */
import { describe, expect, it } from 'vitest';

import type { RunStatus } from './api';
import { appendCapped, seedCapped, shouldClearBuffers } from './runBuffer';

/** A RunStatus with sensible defaults; override only what a case cares about. */
function run(overrides: Partial<RunStatus> = {}): RunStatus {
  return {
    scene_name: 'test',
    scene_starting_checkpoint: 'main',
    scene_requires_mods: [],
    low_1pct_fps: 0,
    low_0_1pct_fps: 0,
    elapsed_s: 0,
    target_s: 60,
    progress: 0,
    sample_count: 0,
    hitch_count: 0,
    ...overrides,
  };
}

describe('shouldClearBuffers', () => {
  it('clears on a fresh run (null → some)', () => {
    expect(shouldClearBuffers(null, run({ sample_count: 1, elapsed_s: 0.1 }))).toBe(true);
  });

  it('clears on a restart detected via sample_count decrease', () => {
    const prev = run({ sample_count: 100, elapsed_s: 10 });
    const next = run({ sample_count: 50, elapsed_s: 10.1 });
    expect(shouldClearBuffers(prev, next)).toBe(true);
  });

  it('clears on a restart detected via elapsed_s regression at equal sample counts (0 → 0)', () => {
    // A restart landing between telemetry batches at equal counts would
    // otherwise look like a continuation — old samples would bleed into the
    // new run's graph.
    const prev = run({ sample_count: 0, elapsed_s: 12 });
    const next = run({ sample_count: 0, elapsed_s: 0 });
    expect(shouldClearBuffers(prev, next)).toBe(true);
  });

  it('does not clear when the run finishes (some → null)', () => {
    // Data stays on screen until the next run starts.
    expect(shouldClearBuffers(run({ sample_count: 100, elapsed_s: 30 }), null)).toBe(false);
  });

  it('does not clear while no run is active (null → null)', () => {
    expect(shouldClearBuffers(null, null)).toBe(false);
  });

  it('does not clear during steady progression (counts and elapsed increase)', () => {
    const prev = run({ sample_count: 10, elapsed_s: 1 });
    const next = run({ sample_count: 20, elapsed_s: 2 });
    expect(shouldClearBuffers(prev, next)).toBe(false);
  });

  it('does not clear when a batch carries the same run unchanged', () => {
    // Equal counts and equal elapsed are a continuation, not a restart.
    const same = run({ sample_count: 5, elapsed_s: 3 });
    expect(shouldClearBuffers(same, run({ sample_count: 5, elapsed_s: 3 }))).toBe(false);
  });
});

describe('appendCapped', () => {
  it('keeps only the last `cap` entries when over cap', () => {
    expect(appendCapped([1, 2, 3], [4, 5], 4)).toEqual([2, 3, 4, 5]);
  });

  it('returns the concatenation untouched when under cap', () => {
    expect(appendCapped([1, 2], [3], 10)).toEqual([1, 2, 3]);
  });

  it('trims when the result lands exactly at the cap', () => {
    expect(appendCapped([1, 2, 3], [4], 3)).toEqual([2, 3, 4]);
  });

  it('never mutates the previous buffer', () => {
    const prev = [1, 2, 3];
    appendCapped(prev, [4], 2);
    expect(prev).toEqual([1, 2, 3]);
  });
});

describe('seedCapped', () => {
  it('caps an over-long tail to the last `cap` entries', () => {
    expect(seedCapped([1, 2, 3, 4, 5], 3)).toEqual([3, 4, 5]);
  });

  it('leaves an under-cap tail untouched', () => {
    expect(seedCapped([1, 2], 10)).toEqual([1, 2]);
  });
});