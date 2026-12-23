/**
 * Parity guard for the regression-watch drift verdict. The same shared vectors
 * (src/test-vectors/drift-vectors.json) that the Rust side asserts in
 * src-tauri/src/watch.rs (`drift_matches_shared_frontend_vectors`, via
 * `include_str!`) are asserted here against `computeDrift` — if one side
 * drifts, one of the two suites fails. That disagreement is the point.
 *
 * Only language-independent fields are compared: the call token, the
 * comparison run count, the contaminated-run exclusion count, and the float
 * fields (small float tolerance). Presentation strings (summary) are
 * deliberately not compared.
 */
import { describe, expect, it } from 'vitest';

import type { RunRecord, Watch } from './api';
import { computeDrift } from './drift';

interface Expected {
  call: string;
  comparison_run_count: number;
  /** Contaminated comparison runs excluded from the set. */
  excluded_contaminated: number;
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
      expect(verdict.excluded_contaminated, `${c.name}: excluded_contaminated`).toBe(
        c.expected.excluded_contaminated,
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

describe('computeDrift — scene identity strictness (Rust mirror: watch.rs)', () => {
  /** A legacy watch (empty fingerprint) — the content-hash fallback path. */
  const legacyWatch = {
    id: '2026-12-17_120000_watch',
    scene_name: 'Downtown Drive',
    scene_macro_hash: '9f2c7ab1',
    scene_fingerprint: '',
    baseline_run_id: '2026-12-17_120000_baseline',
    created_at: '2026-12-17T12:00:00-05:00',
    note: null,
  };

  const run = (id: string, hash: string, fingerprint: string, avgFps: number): RunRecord =>
    ({
      id,
      scene_name: 'Downtown Drive',
      scene_starting_checkpoint: 'Downtown bookmark',
      scene_requires_mods: [],
      scene_macro_hash: hash,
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
      settings_snapshot: {},
      effective_settings: null,
      ran_with_creator_settings: false,
      launch_summary: null,
      ab_test_id: null,
      arm_id: null,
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
        bottleneck: {
          gpu_bound_percent: null, cpu_bound_percent: null, balanced_percent: null,
        },
      },
    }) as RunRecord;

  it('legacy watch falls back to the content hash', () => {
    const runs = [
      run('2026-12-17_120000_baseline', '9f2c7ab1', '', 60),
      run('2026-12-18_120000_a', '9f2c7ab1', '', 58),
    ];
    const verdict = computeDrift(legacyWatch, runs);
    expect(verdict.comparison_run_count).toBe(1);
  });

  it('fingerprinted watch excludes same input with a different start state', () => {
    // The whole point of the fingerprint: a run with identical input (same
    // name, same content hash, same checkpoint) but a different start state
    // is NOT the same scene once both sides carry a fingerprint.
    const watch = { ...legacyWatch, scene_fingerprint: 'fp-pinned' };
    const runs = [
      run('2026-12-17_120000_baseline', '9f2c7ab1', 'fp-pinned', 60),
      run('2026-12-18_120000_a', '9f2c7ab1', 'fp-pinned', 58),
      run('2026-12-18_120000_b', '9f2c7ab1', 'fp-different-start-state', 40),
    ];
    const verdict = computeDrift(watch, runs);
    expect(verdict.comparison_run_count).toBe(1);
  });
});