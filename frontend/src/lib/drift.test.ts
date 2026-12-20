/**
 * Parity guard for the regression-watch drift verdict. The same shared vectors
 * (src/test-vectors/drift-vectors.json) that the Rust side asserts in
 * src-tauri/src/watch.rs (`drift_matches_shared_frontend_vectors`, via
 * `include_str!`) are asserted here against `computeDrift` — if one side
 * drifts, one of the two suites fails. That disagreement is the point.
 *
 * Only language-independent fields are compared: the call token, the
 * comparison run count, and the float fields (small float tolerance).
 * Presentation strings (summary) are deliberately not compared.
 */
import { describe, expect, it } from 'vitest';

import type { RunRecord, Watch } from './api';
import { computeDrift } from './drift';

interface Expected {
  call: string;
  comparison_run_count: number;
  baseline_avg_fps: number;
  comparison_avg_fps_median: number;
  avg_fps_delta: number;
  avg_fps_delta_pct: number;
  noise_band: number;
}

interface Case {
  name: string;
  input: { watch: Watch; runs: RunRecord[] };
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
const modules = import.meta.glob<{ default: Vectors }>('../test-vectors/drift-vectors.json', {
  eager: true,
});
const vectors = Object.values(modules)[0].default;

describe('computeDrift — shared parity vectors (Rust mirror: watch.rs)', () => {
  it('the vector file is not empty', () => {
    expect(vectors.cases.length).toBeGreaterThan(0);
  });

  for (const c of vectors.cases) {
    it(c.name, () => {
      const verdict = computeDrift(c.input.watch, c.input.runs);

      expect(verdict.call, `${c.name}: call token`).toBe(c.expected.call);
      expect(verdict.comparison_run_count, `${c.name}: comparison_run_count`).toBe(
        c.expected.comparison_run_count,
      );
      expect(
        Math.abs(verdict.baseline_avg_fps - c.expected.baseline_avg_fps),
        `${c.name}: baseline_avg_fps`,
      ).toBeLessThan(TOL);
      expect(
        Math.abs(verdict.comparison_avg_fps_median - c.expected.comparison_avg_fps_median),
        `${c.name}: comparison_avg_fps_median`,
      ).toBeLessThan(TOL);
      expect(
        Math.abs(verdict.avg_fps_delta - c.expected.avg_fps_delta),
        `${c.name}: avg_fps_delta`,
      ).toBeLessThan(TOL);
      expect(
        Math.abs(verdict.avg_fps_delta_pct - c.expected.avg_fps_delta_pct),
        `${c.name}: avg_fps_delta_pct`,
      ).toBeLessThan(TOL);
      expect(Math.abs(verdict.noise_band - c.expected.noise_band), `${c.name}: noise_band`).toBeLessThan(
        TOL,
      );
    });
  }
});