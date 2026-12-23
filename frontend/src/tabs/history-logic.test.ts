/**
 * Pure-logic tests for the History tab's display helpers (buildLabel,
 * settingsDiffer, driftCallTone, driftCallLabel). Fixtures mirror the
 * lib/api wire types.
 */
import { describe, expect, it } from 'vitest';

import type { DriftVerdict, RunRecord } from '../lib/api';
import { buildLabel, driftCallLabel, driftCallTone, settingsDiffer } from './History';

/** Full RunRecord with neutral defaults; override only what a test cares about. */
function runRecord(overrides: Partial<RunRecord> = {}): RunRecord {
  return {
    id: 'run-1',
    scene_name: 'Downtown Cruise',
    scene_starting_checkpoint: '',
    scene_requires_mods: [],
    scene_macro_hash: 'abc123',
    scene_fingerprint: '',
    runner: 'vodka',
    started_at: '2026-12-10T14:30:00Z',
    duration_s: 30,
    frame_source: 'WindowCaption',
    target_exe: 'GTAVA.exe',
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
      cpu_name: 'CPU',
      logical_cores: 8,
      physical_cores: 8,
      ram_total_mb: 32768,
      os: 'Windows',
      gpu_name: 'GPU',
      gpu_vram_total_mb: 8192,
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
      sample_count: 0,
      duration_s: 30,
      avg_fps: 0,
      min_fps: 0,
      max_fps: 0,
      low_1pct_fps: 0,
      low_0_1pct_fps: 0,
      frame_ms_p50: 0,
      frame_ms_p95: 0,
      frame_ms_p99: 0,
      avg_cpu_process_percent: 0,
      peak_cpu_process_percent: 0,
      avg_cpu_system_percent: 0,
      avg_vram_mb: 0,
      peak_vram_mb: 0,
      vram_budget_mb: 8192,
      vram_available: true,
      avg_ram_process_mb: 0,
      peak_ram_process_mb: 0,
      hitch_count: 0,
      hitch_total_extra_ms: 0,
      worst_hitch_ms: 0,
      gpu: {
        avg_util_percent: null, peak_util_percent: null, avg_power_watts: null, peak_power_watts: null,
        avg_core_clock_mhz: null, peak_core_clock_mhz: null, avg_mem_clock_mhz: null, peak_mem_clock_mhz: null,
        avg_temp_c: null, peak_temp_c: null,
      },
      bottleneck: {
        gpu_bound_percent: null, cpu_bound_percent: null, balanced_percent: null,
      },
    },
    ...overrides,
  };
}

describe('buildLabel', () => {
  it('prefers the user label over git describe', () => {
    const record = runRecord({
      build: {
        git_describe: 'v0.3.1-42-gabc1234',
        git_commit: 'abc1234',
        git_dirty: false,
        exe_blake3: null,
        exe_size_bytes: null,
        exe_modified: null,
        label: 'Nightly build',
      },
    });
    expect(buildLabel(record)).toBe('Nightly build');
  });

  it('falls back to git describe when no label is set', () => {
    const record = runRecord({
      build: {
        git_describe: 'v0.3.1-42-gabc1234',
        git_commit: 'abc1234',
        git_dirty: false,
        exe_blake3: null,
        exe_size_bytes: null,
        exe_modified: null,
        label: null,
      },
    });
    expect(buildLabel(record)).toBe('v0.3.1-42-gabc1234');
  });

  it('falls back to an em dash when neither label nor git describe exists', () => {
    expect(buildLabel(runRecord())).toBe('—');
  });
});

describe('settingsDiffer', () => {
  it('two identical snapshots do not differ', () => {
    expect(settingsDiffer({ vsync: 'off', dlss: 'quality' }, { vsync: 'off', dlss: 'quality' })).toBe(false);
  });

  it('two empty snapshots do not differ', () => {
    expect(settingsDiffer({}, {})).toBe(false);
  });

  it('a changed value differs', () => {
    expect(settingsDiffer({ vsync: 'off' }, { vsync: 'on' })).toBe(true);
  });

  it('a key present in only one snapshot differs', () => {
    expect(settingsDiffer({ vsync: 'off' }, { vsync: 'off', hdr: 'on' })).toBe(true);
    expect(settingsDiffer({ vsync: 'off', hdr: 'on' }, { vsync: 'off' })).toBe(true);
  });

  it('key order does not matter', () => {
    expect(settingsDiffer({ a: '1', b: '2' }, { b: '2', a: '1' })).toBe(false);
  });
});

/** Full DriftVerdict with neutral defaults; override only what a test cares about. */
function driftVerdict(overrides: Partial<DriftVerdict> = {}): DriftVerdict {
  return {
    watch_id: 'watch-1',
    scene_name: 'Downtown Cruise',
    scene_macro_hash: 'abc123',
    baseline_run_id: 'run-1',
    baseline_avg_fps: 60,
    comparison_run_count: 3,
    excluded_contaminated: 0,
    comparison_avg_fps_median: 58,
    avg_fps_delta: -2,
    avg_fps_delta_pct: -3.3,
    noise_band: 1.5,
    call: 'WithinNoise',
    summary: 'avg-FPS held within the run-to-run noise band of the baseline.',
    ...overrides,
  };
}

describe('driftCallLabel', () => {
  it('every call has Title Case pill text', () => {
    expect(driftCallLabel('BaselineMissing')).toBe('Baseline missing');
    expect(driftCallLabel('NoComparison')).toBe('No comparison yet');
    expect(driftCallLabel('InsufficientData')).toBe('No call yet');
    expect(driftCallLabel('WithinNoise')).toBe('Within noise');
    expect(driftCallLabel('LikelyReal')).toBe('Likely real');
  });
});

describe('driftCallTone', () => {
  it('a missing baseline or insufficient data warns', () => {
    expect(driftCallTone(driftVerdict({ call: 'BaselineMissing' }))).toBe('warn');
    expect(driftCallTone(driftVerdict({ call: 'InsufficientData' }))).toBe('warn');
  });

  it('a likely-real drop is bad and a likely-real gain is good', () => {
    expect(driftCallTone(driftVerdict({ call: 'LikelyReal', avg_fps_delta: -8 }))).toBe('bad');
    expect(driftCallTone(driftVerdict({ call: 'LikelyReal', avg_fps_delta: 8 }))).toBe('good');
  });

  it('no-comparison and within-noise carry no direction', () => {
    expect(driftCallTone(driftVerdict({ call: 'NoComparison' }))).toBe('default');
    expect(driftCallTone(driftVerdict({ call: 'WithinNoise' }))).toBe('default');
  });
});
