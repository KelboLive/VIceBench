/**
 * Parity guard for the A/B verdict. The same shared vectors
 * (src/test-vectors/verdict-vectors.json) that the Rust side asserts in
 * src-tauri/src/ab_test.rs (`verdict_matches_shared_frontend_vectors`, via
 * `include_str!`) are asserted here against `computeVerdict` — if one side
 * drifts, one of the two suites fails. That disagreement is the point.
 *
 * Only language-independent fields are compared: the call token per arm,
 * per-arm run counts and medians, delta values (small float tolerance), and
 * the fairness ok booleans. Presentation strings (summary/detail) are
 * deliberately not compared.
 */
import { describe, expect, it } from 'vitest';

import type { AbTest, RunRecord } from './api';
import {
  computeVerdict,
  sceneIdentitiesMatch,
  median,
  noiseBand,
  settingsDiff,
  stdDev,
  tTwoTailedP,
  WELCH_CONFIDENCE,
  welchTTest,
} from './verdict';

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
  /** Checklist order: [Scene, Settings, Hardware, Driver, Background]. */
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

      // Fairness checklist (order: Scene, Settings, Hardware, Driver, Background).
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

  it('stdDev: Bessel-corrected sample std dev; <2 values → 0', () => {
    expect(stdDev([])).toBe(0);
    expect(stdDev([60])).toBe(0);
    // [60, 62, 64]: mean 62, Σ(x-mean)² = 8, /(3-1) = 4 → sqrt(4) = 2.
    expect(Math.abs(stdDev([60, 62, 64]) - 2)).toBeLessThan(1e-12);
    // [60, 64]: mean 62, Σ = 8, /(2-1) = 8 → sqrt(8).
    expect(Math.abs(stdDev([60, 64]) - Math.sqrt(8))).toBeLessThan(1e-12);
  });

  it('noiseBand: std devs combined in quadrature', () => {
    expect(noiseBand(3, 4)).toBe(5);
    expect(noiseBand(0, 0)).toBe(0);
  });
});

describe('computeVerdict — sample-size gate', () => {
  // Minimal eligible session: control + one arm, repetitions=2. Legacy record
  // (empty fingerprint) — the identity rule falls back to the content hash,
  // so every run here is eligible by name + hash + checkpoint.
  const test = {
    id: '2026-12-17_120000_build-compare',
    axis: 'Build',
    scene_name: 'Downtown Drive',
    scene_macro_hash: '9f2c7ab1',
    scene_fingerprint: '',
    scene_starting_checkpoint: 'Downtown bookmark',
    settings_snapshot: { resolution: '1920x1080' },
    hardware: {
      cpu_name: 'Test CPU',
      logical_cores: 16,
      physical_cores: 8,
      ram_total_mb: 32768,
      os: 'Windows 11',
      gpu_name: 'Test GPU',
      gpu_vram_total_mb: 16384,
      tool_version: '1.0',
    },
    driver_version: 'GeForce 566.36',
    arms: [
      { arm_id: 'a', label: 'Build A', value: null },
      { arm_id: 'b', label: 'Build B', value: null },
    ],
    control_arm_id: 'a',
    repetitions: 2,
    created_at: '2026-12-17T12:00:00-05:00',
    target_setting: null,
    weather: null,
  } as AbTest;

  const run = (id: string, armId: string, avgFps: number): RunRecord =>
    ({
      id,
      scene_name: 'Downtown Drive',
      scene_starting_checkpoint: 'Downtown bookmark',
      scene_requires_mods: [],
      scene_macro_hash: '9f2c7ab1',
      scene_fingerprint: '',
      runner: 'vodka',
      started_at: '2026-12-17T12:00:00-05:00',
      duration_s: 60,
      frame_source: 'PresentMon',
      target_exe: 'game_scarlett_master.exe',
      build: {
        git_describe: null,
        git_commit: null,
        git_dirty: false,
        exe_blake3: null,
        exe_size_bytes: null,
        exe_modified: null,
        label: null,
      },
      hardware: test.hardware,
      driver_version: 'GeForce 566.36',
      settings_snapshot: { resolution: '1920x1080' },
      effective_settings: null,
      ran_with_creator_settings: false,
      launch_summary: null,
      ab_test_id: test.id,
      arm_id: armId,
      matrix_weather: null,
      contaminated: false,
      background_stats: null,
      low_pct_history: [],
      stats: {
        sample_count: 600,
        duration_s: 60,
        avg_fps: avgFps,
        min_fps: 50,
        max_fps: 80,
        low_1pct_fps: 42,
        low_0_1pct_fps: 35,
        frame_ms_p50: 14,
        frame_ms_p95: 16,
        frame_ms_p99: 20,
        avg_cpu_process_percent: 30,
        peak_cpu_process_percent: 55,
        avg_cpu_system_percent: 10,
        avg_vram_mb: 8000,
        peak_vram_mb: 9000,
        vram_budget_mb: 8192,
        vram_available: true,
        avg_ram_process_mb: 4000,
        peak_ram_process_mb: 5000,
        hitch_count: 2,
        hitch_total_extra_ms: 30,
        worst_hitch_ms: 15,
        gpu: {
          avg_util_percent: null, peak_util_percent: null, avg_power_watts: null, peak_power_watts: null,
          avg_core_clock_mhz: null, peak_core_clock_mhz: null, avg_mem_clock_mhz: null, peak_mem_clock_mhz: null,
          avg_temp_c: null, peak_temp_c: null,
        },
        bottleneck: { gpu_bound_percent: null, cpu_bound_percent: null, balanced_percent: null },
      },
    }) as RunRecord;

  it('a delta that exceeds the band is still InsufficientData below 3 runs per arm', () => {
    // a: [56, 64] median 60, b: [68, 76] median 72 → delta +12, band ≈ 8.
    // The gate (max(repetitions, 3) = 3) blocks the call on 2 runs each.
    const runs = [run('r1', 'a', 56), run('r2', 'a', 64), run('r3', 'b', 68), run('r4', 'b', 76)];
    const verdict = computeVerdict(test, runs);
    const deltaB = verdict.deltas.find((d) => d.arm_id === 'b');
    expect(deltaB?.call).toBe('InsufficientData');
    expect(deltaB?.summary).toContain('2 of 3');
    expect(deltaB?.summary).toContain('keep collecting');
  });

  it('the session repetitions gate applies above the floor', () => {
    const strict = { ...test, repetitions: 4 } as AbTest;
    const runs = [
      run('r1', 'a', 56),
      run('r2', 'a', 60),
      run('r3', 'a', 64),
      run('r4', 'b', 68),
      run('r5', 'b', 72),
      run('r6', 'b', 76),
    ];
    const verdict = computeVerdict(strict, runs);
    const deltaB = verdict.deltas.find((d) => d.arm_id === 'b');
    expect(deltaB?.call).toBe('InsufficientData');
    expect(deltaB?.summary).toContain('3 of 4');
  });

  it('with enough runs the same data calls LikelyReal', () => {
    const runs = [
      run('r1', 'a', 56),
      run('r2', 'a', 60),
      run('r3', 'a', 64),
      run('r4', 'b', 68),
      run('r5', 'b', 72),
      run('r6', 'b', 76),
    ];
    const verdict = computeVerdict(test, runs);
    const deltaB = verdict.deltas.find((d) => d.arm_id === 'b');
    expect(deltaB?.call).toBe('LikelyReal');
    expect(deltaB?.summary).toContain('likely real');
  });
});

describe('computeVerdict — scene identity strictness (Rust mirror: ab_test.rs)', () => {
  /** A fingerprinted session — the strict identity path. Legacy records
   * (empty fingerprint) fall back to the content hash; the shared vectors
   * cover that path. */
  const pinned: AbTest = {
    id: '2026-12-17_120000_build-compare',
    axis: 'Build',
    scene_name: 'Downtown Drive',
    scene_macro_hash: '9f2c7ab1',
    scene_fingerprint: 'fp-pinned',
    scene_starting_checkpoint: 'Downtown bookmark',
    settings_snapshot: {},
    hardware: {
      cpu_name: 'Test CPU',
      logical_cores: 16,
      physical_cores: 8,
      ram_total_mb: 32768,
      os: 'Windows 11',
      gpu_name: 'Test GPU',
      gpu_vram_total_mb: 16384,
      tool_version: '1.0',
    },
    driver_version: null,
    arms: [
      { arm_id: 'a', label: 'Build A', value: null },
      { arm_id: 'b', label: 'Build B', value: null },
    ],
    control_arm_id: 'a',
    repetitions: 1,
    created_at: '2026-12-17T12:00:00-05:00',
    target_setting: null,
    weather: null,
  };

  const run = (id: string, armId: string, fingerprint: string): RunRecord =>
    ({
      id,
      scene_name: 'Downtown Drive',
      scene_starting_checkpoint: 'Downtown bookmark',
      scene_requires_mods: [],
      scene_macro_hash: '9f2c7ab1',
      scene_fingerprint: fingerprint,
      runner: 'vodka',
      started_at: '2026-12-17T12:00:00-05:00',
      duration_s: 60,
      frame_source: 'PresentMon',
      target_exe: 'game_scarlett_master.exe',
      build: {
        git_describe: null,
        git_commit: null,
        git_dirty: false,
        exe_blake3: null,
        exe_size_bytes: null,
        exe_modified: null,
        label: null,
      },
      hardware: pinned.hardware,
      driver_version: null,
      settings_snapshot: {},
      effective_settings: null,
      ran_with_creator_settings: false,
      launch_summary: null,
      ab_test_id: pinned.id,
      arm_id: armId,
      matrix_weather: null,
      contaminated: false,
      background_stats: null,
      low_pct_history: [],
      stats: {
        sample_count: 600,
        duration_s: 60,
        avg_fps: 60,
        min_fps: 50,
        max_fps: 80,
        low_1pct_fps: 42,
        low_0_1pct_fps: 35,
        frame_ms_p50: 14,
        frame_ms_p95: 16,
        frame_ms_p99: 20,
        avg_cpu_process_percent: 30,
        peak_cpu_process_percent: 55,
        avg_cpu_system_percent: 10,
        avg_vram_mb: 8000,
        peak_vram_mb: 9000,
        vram_budget_mb: 8192,
        vram_available: true,
        avg_ram_process_mb: 4000,
        peak_ram_process_mb: 5000,
        hitch_count: 2,
        hitch_total_extra_ms: 30,
        worst_hitch_ms: 15,
        gpu: {
          avg_util_percent: null, peak_util_percent: null, avg_power_watts: null, peak_power_watts: null,
          avg_core_clock_mhz: null, peak_core_clock_mhz: null, avg_mem_clock_mhz: null, peak_mem_clock_mhz: null,
          avg_temp_c: null, peak_temp_c: null,
        },
        bottleneck: { gpu_bound_percent: null, cpu_bound_percent: null, balanced_percent: null },
      },
    }) as RunRecord;

  it('fingerprint strictness excludes same input with a different start state', () => {
    // The whole point of the fingerprint: two runs with identical input (same
    // name, same content hash, same checkpoint) but a different start state
    // are NOT the same scene once both sides carry a fingerprint.
    const runs = [
      run('r1', 'a', 'fp-pinned'),
      run('r2', 'a', 'fp-pinned'),
      run('r3', 'b', 'fp-pinned'),
      run('r4', 'b', 'fp-different-start-state'),
    ];
    const verdict = computeVerdict(pinned, runs);
    const scene = verdict.fairness.find((f) => f.label === 'Scene');
    expect(scene?.ok).toBe(false);
    expect(scene?.detail).toContain('excluded');
    // Only the same-state run counts toward arm B; the different-start-state
    // run is excluded despite the matching name/hash/checkpoint.
    const armB = verdict.arms.find((a) => a.arm_id === 'b');
    expect(armB?.run_count).toBe(1);
  });
});

describe('sceneIdentitiesMatch — the single comparability rule (Rust mirror: run_record.rs)', () => {
  it('strict on fingerprints when both sides carry one', () => {
    expect(sceneIdentitiesMatch('h1', 'fp-a', 'h1', 'fp-a')).toBe(true);
    expect(sceneIdentitiesMatch('h1', 'fp-a', 'h1', 'fp-b')).toBe(false);
  });

  it('falls back to the content hash when either side is legacy', () => {
    expect(sceneIdentitiesMatch('h1', '', 'h1', 'fp-a')).toBe(true);
    expect(sceneIdentitiesMatch('h1', 'fp-a', 'h1', '')).toBe(true);
    expect(sceneIdentitiesMatch('h1', '', 'h1', '')).toBe(true);
    expect(sceneIdentitiesMatch('h1', '', 'h2', '')).toBe(false);
    expect(sceneIdentitiesMatch('h1', 'fp-a', 'h2', '')).toBe(false);
  });
});

describe('welchTTest (Rust mirror: ab_test.rs welch_t_test)', () => {
  /** Tolerance against values independently computed with
   * `scipy.stats.ttest_ind` (and `scipy.stats.t.ppf` for the interval) — the
   * incomplete-beta/bisection implementation here doesn't match scipy's to
   * full double precision, but should agree to several significant figures. */
  const TOL_SCIPY = 1e-3;

  it('known-significant case', () => {
    // scipy.stats.ttest_ind(a, b, equal_var=False): t=-6.0, p≈3.234e-4,
    // df=8.0, 95% CI for (mean(b) - mean(a)) ≈ [7.388, 16.612].
    const a = [56, 58, 60, 62, 64];
    const b = [68, 70, 72, 74, 76];
    const r = welchTTest(a, b, WELCH_CONFIDENCE)!;
    expect(r).not.toBeNull();
    expect(Math.abs(r.pValue - 3.233932218851489e-4)).toBeLessThan(TOL_SCIPY);
    expect(r.pValue).toBeLessThan(0.05);
    expect(Math.abs(r.ciLow - 7.387991729591668)).toBeLessThan(TOL_SCIPY);
    expect(Math.abs(r.ciHigh - 16.61200827040833)).toBeLessThan(TOL_SCIPY);
  });

  it('known-not-significant case', () => {
    // scipy: t=-0.5, p≈0.6305, df=8.0, 95% CI ≈ [-3.612, 5.612].
    const a = [56, 58, 60, 62, 64];
    const b = [57, 59, 61, 63, 65];
    const r = welchTTest(a, b, WELCH_CONFIDENCE)!;
    expect(Math.abs(r.pValue - 0.6305360755569764)).toBeLessThan(TOL_SCIPY);
    expect(r.pValue).toBeGreaterThan(0.05);
    expect(Math.abs(r.ciLow - -3.6120082704083316)).toBeLessThan(TOL_SCIPY);
    expect(Math.abs(r.ciHigh - 5.612008270408332)).toBeLessThan(TOL_SCIPY);
  });

  it('unequal-variance case where Welch and a naive pooled test disagree', () => {
    // The whole point of Welch's over a naive pooled-variance (Student's)
    // t-test: a tiny, high-variance sample vs a much larger, low-variance
    // one. A pooled test shares one variance estimate across both arms,
    // weighted toward the bigger (here, falsely tight) sample, so it
    // under-estimates the uncertainty in the small arm's mean and calls this
    // pair significant; Welch's keeps the two arms' variances separate in
    // the standard error and correctly says the tiny sample's mean is too
    // uncertain to call.
    const a = [15, 105, 60]; // n=3, mean 60, huge spread (var 2025).
    const b = [87.6, 87.6888889, 87.7777778, 87.8666667, 87.9555556, 88.0444444, 88.1333333, 88.2222222, 88.3111111, 88.4]; // n=10, mean ≈88, tiny spread.

    const welch = welchTTest(a, b, WELCH_CONFIDENCE)!;
    // scipy.stats.ttest_ind(a, b, equal_var=False): p≈0.3939.
    expect(Math.abs(welch.pValue - 0.393876913420739)).toBeLessThan(TOL_SCIPY);
    expect(welch.pValue).toBeGreaterThan(0.05);

    // A naive pooled-variance t-test on the same data, computed directly
    // here (not production code — this is the point of comparison).
    const na = a.length;
    const nb = b.length;
    const meanA = a.reduce((s, v) => s + v, 0) / na;
    const meanB = b.reduce((s, v) => s + v, 0) / nb;
    const varA = a.reduce((s, v) => s + (v - meanA) ** 2, 0) / (na - 1);
    const varB = b.reduce((s, v) => s + (v - meanB) ** 2, 0) / (nb - 1);
    const pooledDf = na + nb - 2;
    const pooledVar = ((na - 1) * varA + (nb - 1) * varB) / pooledDf;
    const pooledSe = Math.sqrt(pooledVar * (1 / na + 1 / nb));
    const pooledT = (meanB - meanA) / pooledSe;
    const pooledP = tTwoTailedP(pooledT, pooledDf);
    // scipy.stats.ttest_ind(a, b, equal_var=True): p≈0.04866 — the
    // disagreement this test exists to demonstrate: the same data calls
    // significant under a pooled test and not significant under Welch's.
    expect(Math.abs(pooledP - 0.04865667492517876)).toBeLessThan(TOL_SCIPY);
    expect(pooledP).toBeLessThan(0.05);
  });

  it('unequal-sample-size-per-arm case', () => {
    // n=7 vs n=3 — Welch's doesn't require equal n.
    // scipy: t≈-4.2426, p≈0.01221, df≈4.1538, 95% CI ≈ [2.130, 9.870].
    const a = [50, 52, 54, 51, 53, 55, 49];
    const b = [58, 60, 56];
    const r = welchTTest(a, b, WELCH_CONFIDENCE)!;
    expect(Math.abs(r.pValue - 0.012208803832464882)).toBeLessThan(TOL_SCIPY);
    expect(r.pValue).toBeLessThan(0.05);
    expect(Math.abs(r.ciLow - 2.130206934881524)).toBeLessThan(TOL_SCIPY);
    expect(Math.abs(r.ciHigh - 9.869793065118476)).toBeLessThan(TOL_SCIPY);
  });

  it('needs at least two values per arm', () => {
    expect(welchTTest([1], [1, 2], WELCH_CONFIDENCE)).toBeNull();
    expect(welchTTest([1, 2], [1], WELCH_CONFIDENCE)).toBeNull();
  });
});

describe('computeVerdict — Welch fields on the delta (Rust mirror: ab_test.rs)', () => {
  const test = {
    id: '2026-12-17_120000_build-compare',
    axis: 'Build',
    scene_name: 'Downtown Drive',
    scene_macro_hash: '9f2c7ab1',
    scene_fingerprint: '',
    scene_starting_checkpoint: 'Downtown bookmark',
    settings_snapshot: { resolution: '1920x1080' },
    hardware: {
      cpu_name: 'Test CPU',
      logical_cores: 16,
      physical_cores: 8,
      ram_total_mb: 32768,
      os: 'Windows 11',
      gpu_name: 'Test GPU',
      gpu_vram_total_mb: 16384,
      tool_version: '1.0',
    },
    driver_version: 'GeForce 566.36',
    arms: [
      { arm_id: 'a', label: 'Build A', value: null },
      { arm_id: 'b', label: 'Build B', value: null },
    ],
    control_arm_id: 'a',
    repetitions: 2,
    created_at: '2026-12-17T12:00:00-05:00',
    target_setting: null,
    weather: null,
  } as AbTest;

  const run = (id: string, armId: string, avgFps: number): RunRecord =>
    ({
      id,
      scene_name: 'Downtown Drive',
      scene_starting_checkpoint: 'Downtown bookmark',
      scene_requires_mods: [],
      scene_macro_hash: '9f2c7ab1',
      scene_fingerprint: '',
      runner: 'vodka',
      started_at: '2026-12-17T12:00:00-05:00',
      duration_s: 60,
      frame_source: 'PresentMon',
      target_exe: 'game_scarlett_master.exe',
      build: {
        git_describe: null,
        git_commit: null,
        git_dirty: false,
        exe_blake3: null,
        exe_size_bytes: null,
        exe_modified: null,
        label: null,
      },
      hardware: test.hardware,
      driver_version: 'GeForce 566.36',
      settings_snapshot: { resolution: '1920x1080' },
      effective_settings: null,
      ran_with_creator_settings: false,
      launch_summary: null,
      ab_test_id: test.id,
      arm_id: armId,
      matrix_weather: null,
      contaminated: false,
      background_stats: null,
      low_pct_history: [],
      stats: {
        sample_count: 600,
        duration_s: 60,
        avg_fps: avgFps,
        min_fps: 50,
        max_fps: 80,
        low_1pct_fps: 42,
        low_0_1pct_fps: 35,
        frame_ms_p50: 14,
        frame_ms_p95: 16,
        frame_ms_p99: 20,
        avg_cpu_process_percent: 30,
        peak_cpu_process_percent: 55,
        avg_cpu_system_percent: 10,
        avg_vram_mb: 8000,
        peak_vram_mb: 9000,
        vram_budget_mb: 8192,
        vram_available: true,
        avg_ram_process_mb: 4000,
        peak_ram_process_mb: 5000,
        hitch_count: 2,
        hitch_total_extra_ms: 30,
        worst_hitch_ms: 15,
        // Neutral: no NVIDIA readings (unrelated to the Welch fields under test).
        gpu: {
          avg_util_percent: null,
          peak_util_percent: null,
          avg_power_watts: null,
          peak_power_watts: null,
          avg_core_clock_mhz: null,
          peak_core_clock_mhz: null,
          avg_mem_clock_mhz: null,
          peak_mem_clock_mhz: null,
          avg_temp_c: null,
          peak_temp_c: null,
        },
        bottleneck: { gpu_bound_percent: null, cpu_bound_percent: null, balanced_percent: null },
      },
    }) as RunRecord;

  it('populates p_value/CI once a call lands, gated the same as the noise-band call', () => {
    const runs = [
      run('r1', 'a', 56),
      run('r2', 'a', 60),
      run('r3', 'a', 64),
      run('r4', 'b', 68),
      run('r5', 'b', 72),
      run('r6', 'b', 76),
    ];
    const verdict = computeVerdict(test, runs);
    const deltaB = verdict.deltas.find((d) => d.arm_id === 'b')!;
    expect(deltaB.call).toBe('LikelyReal');
    expect(deltaB.p_value).not.toBeNull();
    expect(deltaB.p_value!).toBeLessThan(0.05);
    expect(deltaB.avg_fps_ci_low).not.toBeNull();
    expect(deltaB.avg_fps_ci_high).not.toBeNull();
    expect(deltaB.avg_fps_ci_low!).toBeLessThan(deltaB.avg_fps_ci_high!);

    // Below the 3-run floor: no call, so no Welch fields either.
    const runs2 = [run('r1', 'a', 56), run('r2', 'a', 64), run('r3', 'b', 68), run('r4', 'b', 76)];
    const verdict2 = computeVerdict(test, runs2);
    const deltaB2 = verdict2.deltas.find((d) => d.arm_id === 'b')!;
    expect(deltaB2.call).toBe('InsufficientData');
    expect(deltaB2.p_value).toBeNull();
    expect(deltaB2.avg_fps_ci_low).toBeNull();
    expect(deltaB2.avg_fps_ci_high).toBeNull();

    // The control arm never carries Welch fields.
    const deltaA = verdict.deltas.find((d) => d.arm_id === 'a')!;
    expect(deltaA.p_value).toBeNull();
  });
});