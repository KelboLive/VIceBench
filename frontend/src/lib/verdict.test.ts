/**
 * Parity guard for the A/B verdict. The same shared vectors
 * (src/test-vectors/verdict-vectors.json) that the Rust side asserts in
 * src-tauri/src/ab_test.rs (`verdict_matches_shared_frontend_vectors`, via
 * `include_str!`) are asserted here against `computeVerdict` — if one side
 * drifts, one of the two suites fails. That disagreement is the point.
 *
 * Only language-independent fields are compared: the call token per arm,
 * per-arm run counts and medians, delta values (small float tolerance), and
 * the four fairness ok booleans. Presentation strings (summary/detail) are
 * deliberately not compared.
 */
import { describe, expect, it } from 'vitest';

import type { AbTest, RunRecord } from './api';
import { computeVerdict, median, settingsDiff, spreadsOverlap } from './verdict';

interface ExpectedArm {
  arm_id: string;
  run_count: number;
  avg_fps_median: number;
  low_1pct_median: number;
  frame_ms_p95_median: number;
  hitch_count_median: number;
}

interface ExpectedDelta {
  arm_id: string;
  call: string;
  avg_fps_delta: number;
  avg_fps_delta_pct: number;
  low_1pct_delta: number;
  frame_ms_p95_delta: number;
}

interface Expected {
  arms: ExpectedArm[];
  deltas: ExpectedDelta[];
  /** Checklist order: [Scene, Settings, Hardware, Driver]. */
  fairness_ok: boolean[];
}

interface Case {
  name: string;
  input: { test: AbTest; runs: RunRecord[] };
  expected: Expected;
}

interface Vectors {
  cases: Case[];
}

/** Small tolerance — both implementations do identical double arithmetic,
 * but the fixture round-trips through decimal literals. */
const TOL = 1e-6;

// Loaded through vite's eager glob rather than node:fs: tsconfig.app.json
// pins `types` to ["vite/client"], so @types/node isn't in the program and
// `node:` imports don't type-check. The glob is typed by vite/client itself.
const modules = import.meta.glob<{ default: Vectors }>('../test-vectors/verdict-vectors.json', {
  eager: true,
});
const vectors = Object.values(modules)[0].default;

describe('computeVerdict — shared parity vectors (Rust mirror: ab_test.rs)', () => {
  it('the vector file is not empty', () => {
    expect(vectors.cases.length).toBeGreaterThan(0);
  });

  for (const c of vectors.cases) {
    it(c.name, () => {
      const verdict = computeVerdict(c.input.test, c.input.runs);

      // Per-arm aggregation.
      expect(verdict.arms.length).toBe(c.expected.arms.length);
      for (let i = 0; i < c.expected.arms.length; i++) {
        const arm = verdict.arms[i];
        const exp = c.expected.arms[i];
        expect(arm.arm_id, `${c.name}: arm order`).toBe(exp.arm_id);
        expect(arm.run_count, `${c.name}: arm ${exp.arm_id} run_count`).toBe(exp.run_count);
        expect(Math.abs(arm.avg_fps_median - exp.avg_fps_median), `${c.name}: arm ${exp.arm_id} avg_fps_median`).toBeLessThan(TOL);
        expect(Math.abs(arm.low_1pct_median - exp.low_1pct_median), `${c.name}: arm ${exp.arm_id} low_1pct_median`).toBeLessThan(TOL);
        expect(Math.abs(arm.frame_ms_p95_median - exp.frame_ms_p95_median), `${c.name}: arm ${exp.arm_id} frame_ms_p95_median`).toBeLessThan(TOL);
        expect(Math.abs(arm.hitch_count_median - exp.hitch_count_median), `${c.name}: arm ${exp.arm_id} hitch_count_median`).toBeLessThan(TOL);
      }

      // Deltas vs the control + noise-band calls.
      expect(verdict.deltas.length).toBe(c.expected.deltas.length);
      for (let i = 0; i < c.expected.deltas.length; i++) {
        const delta = verdict.deltas[i];
        const exp = c.expected.deltas[i];
        expect(delta.arm_id, `${c.name}: delta order`).toBe(exp.arm_id);
        expect(delta.call, `${c.name}: arm ${exp.arm_id} call`).toBe(exp.call);
        expect(Math.abs(delta.avg_fps_delta - exp.avg_fps_delta), `${c.name}: arm ${exp.arm_id} avg_fps_delta`).toBeLessThan(TOL);
        expect(Math.abs(delta.avg_fps_delta_pct - exp.avg_fps_delta_pct), `${c.name}: arm ${exp.arm_id} avg_fps_delta_pct`).toBeLessThan(TOL);
        expect(Math.abs(delta.low_1pct_delta - exp.low_1pct_delta), `${c.name}: arm ${exp.arm_id} low_1pct_delta`).toBeLessThan(TOL);
        expect(Math.abs(delta.frame_ms_p95_delta - exp.frame_ms_p95_delta), `${c.name}: arm ${exp.arm_id} frame_ms_p95_delta`).toBeLessThan(TOL);
      }

      // Fairness checklist (order: Scene, Settings, Hardware, Driver).
      expect(verdict.fairness.map((f) => f.ok), `${c.name}: fairness ok`).toEqual(c.expected.fairness_ok);
    });
  }
});

describe('verdict helpers', () => {
  it('median: empty → 0, odd → middle, even → average of the middle two', () => {
    expect(median([])).toBe(0);
    expect(median([3, 1, 2])).toBe(2);
    expect(median([4, 1, 3, 2])).toBe(2.5);
  });

  it('settingsDiff: sorted, ignores the target key, one-sided keys count as diffs', () => {
    expect(settingsDiff({ a: '1', b: '2' }, { a: '1', b: '3' }, 'b')).toEqual([]);
    expect(settingsDiff({ a: '1' }, { b: '2' }, null)).toEqual(['a', 'b']);
  });

  it('spreadsOverlap: touching bands count as overlapping', () => {
    expect(spreadsOverlap(0, 10, 10, 20)).toBe(true);
    expect(spreadsOverlap(0, 9, 10, 20)).toBe(false);
  });
});