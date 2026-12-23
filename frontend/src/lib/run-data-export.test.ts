// @vitest-environment jsdom
/**
 * run-data-export — CSV structure/escaping for the per-sample series and
 * summary-stats builders, the JSON shape for the full-detail dump, and the
 * save-dialog wiring (mocked `api`) for the two user-facing export actions.
 */
import { describe, expect, it, vi, beforeEach } from 'vitest';

import type { RunDetail, RunRecord, Snapshot } from './api';

const { exportTextFileDialogMock } = vi.hoisted(() => ({
  exportTextFileDialogMock: vi.fn(),
}));
vi.mock('./api', () => ({ api: { exportTextFileDialog: exportTextFileDialogMock } }));

import {
  buildRunDetailJson,
  buildSamplesCsv,
  buildSummaryCsv,
  exportRunCsv,
  exportRunJson,
} from './run-data-export';

beforeEach(() => {
  exportTextFileDialogMock.mockReset();
});

function snapshot(overrides: Partial<Snapshot> = {}): Snapshot {
  return {
    t_ms: 0,
    fps: 60,
    frame_ms: 16.67,
    cpu_process_percent: 10,
    cpu_system_percent: 20,
    ram_process_mb: 512,
    ram_system_used_mb: 4096,
    vram_used_mb: 1024,
    vram_budget_mb: 8192,
    vram_valid: true,
    // Neutral: no NVIDIA readings (every field unavailable).
    gpu: {
      util_percent: null,
      power_watts: null,
      core_clock_mhz: null,
      mem_clock_mhz: null,
      temp_c: null,
    },
    ...overrides,
  };
}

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
      cpu_name: 'CPU, "Fancy" Edition',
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
      sample_count: 2,
      duration_s: 30,
      avg_fps: 60,
      min_fps: 55,
      max_fps: 65,
      low_1pct_fps: 50,
      low_0_1pct_fps: 45,
      frame_ms_p50: 16,
      frame_ms_p95: 20,
      frame_ms_p99: 22,
      avg_cpu_process_percent: 10,
      peak_cpu_process_percent: 15,
      avg_cpu_system_percent: 20,
      avg_vram_mb: 1000,
      peak_vram_mb: 1200,
      vram_budget_mb: 2048,
      vram_available: true,
      avg_ram_process_mb: 500,
      peak_ram_process_mb: 600,
      hitch_count: 1,
      hitch_total_extra_ms: 5,
      worst_hitch_ms: 5,
      // Neutral: no NVIDIA readings ever recorded this run.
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
      // Neutral: no NVIDIA GPU data, so no bottleneck verdict either.
      bottleneck: {
        gpu_bound_percent: null,
        cpu_bound_percent: null,
        balanced_percent: null,
      },
    },
    ...overrides,
  };
}

function runDetail(overrides: Partial<RunDetail> = {}): RunDetail {
  return {
    record: runRecord(),
    samples: [snapshot({ t_ms: 0 }), snapshot({ t_ms: 16 })],
    hitches: [],
    segments: [],
    metrics: [],
    metrics_skipped: 0,
    ...overrides,
  };
}

describe('buildSamplesCsv', () => {
  it('writes one header row plus one row per sample, in column order', () => {
    const csv = buildSamplesCsv([
      snapshot({ t_ms: 0, fps: 60, frame_ms: 16.67 }),
      snapshot({ t_ms: 16, fps: 58, frame_ms: 17.2 }),
    ]);
    const lines = csv.trim().split('\r\n');
    expect(lines[0]).toBe(
      't_ms,fps,frame_ms,cpu_process_percent,cpu_system_percent,ram_process_mb,ram_system_used_mb,vram_used_mb,vram_budget_mb,vram_valid,gpu_util_percent,gpu_power_watts,gpu_core_clock_mhz,gpu_mem_clock_mhz,gpu_temp_c',
    );
    // Neutral fixture: no GPU readings — the gpu_* cells stay empty, never 0.
    expect(lines[1]).toBe('0,60,16.67,10,20,512,4096,1024,8192,true,,,,,');
    expect(lines[2]).toBe('16,58,17.2,10,20,512,4096,1024,8192,true,,,,,');
    expect(lines).toHaveLength(3);
  });

  it('writes real GPU readings into the gpu_* columns, per-field independently', () => {
    const csv = buildSamplesCsv([
      snapshot({
        gpu: {
          util_percent: 42,
          power_watts: 43.5,
          core_clock_mhz: 2640,
          mem_clock_mhz: 10251,
          temp_c: 44,
        },
      }),
      // One metric unsupported (power) degrades to an empty cell alone.
      snapshot({
        t_ms: 16,
        gpu: {
          util_percent: 50,
          power_watts: null,
          core_clock_mhz: 2700,
          mem_clock_mhz: 10251,
          temp_c: 46,
        },
      }),
    ]);
    const lines = csv.trim().split('\r\n');
    expect(lines[1]).toBe('0,60,16.67,10,20,512,4096,1024,8192,true,42,43.5,2640,10251,44');
    expect(lines[2]).toBe('16,60,16.67,10,20,512,4096,1024,8192,true,50,,2700,10251,46');
  });

  it('produces a header-only CSV for a run with no saved samples', () => {
    const csv = buildSamplesCsv([]);
    expect(csv.trim().split('\r\n')).toHaveLength(1);
  });
});

describe('buildSummaryCsv', () => {
  it('writes one header row and one data row carrying the run identity and every stat', () => {
    const csv = buildSummaryCsv(runRecord());
    const lines = csv.trim().split('\r\n');
    expect(lines).toHaveLength(2);
    expect(lines[0]).toContain('avg_fps');
    expect(lines[0]).toContain('hitch_count');
    expect(lines[0]).toContain('gpu_name');
    expect(lines[0]).toContain('vram_budget_mb');
    // The NVIDIA GPU avg/peak stats are part of "every stat" too.
    expect(lines[0]).toContain('gpu_avg_util_percent');
    expect(lines[0]).toContain('gpu_peak_temp_c');
    // The GPU name field embeds a comma-adjacent quote - must come back quoted
    // and escaped, not split across extra columns.
    expect(lines[1]).toContain('"CPU, ""Fancy"" Edition"');
    expect(lines[1]).toContain('run-1');
    expect(lines[1]).toContain('Downtown Cruise');
  });

  it('writes the run\'s GPU stats into the gpu_* columns, unavailable ones empty', () => {
    const csv = buildSummaryCsv(
      runRecord({
        stats: {
          ...runRecord().stats,
          gpu: {
            avg_util_percent: 38.5,
            peak_util_percent: 99,
            avg_power_watts: 41.2,
            peak_power_watts: 55.75,
            avg_core_clock_mhz: 2580.5,
            peak_core_clock_mhz: 2700,
            avg_mem_clock_mhz: 10251,
            peak_mem_clock_mhz: 10251,
            avg_temp_c: 43.5,
            peak_temp_c: 51,
          },
        },
      }),
    );
    const lines = csv.trim().split('\r\n');
    expect(lines[1]).toContain('38.5,99,41.2,55.75,2580.5,2700,10251,10251,43.5,51');
  });

  it('writes the bottleneck breakdown into its own columns, unavailable as empty cells', () => {
    const neutral = buildSummaryCsv(runRecord());
    expect(neutral.split('\r\n')[0]).toContain('bottleneck_gpu_bound_percent');
    // Neutral fixture has no GPU data, so the bottleneck cells are empty.
    expect(neutral.trim().split('\r\n')[1].endsWith(',,,')).toBe(true);

    const withVerdict = buildSummaryCsv(
      runRecord({
        stats: {
          ...runRecord().stats,
          bottleneck: { gpu_bound_percent: 72, cpu_bound_percent: 4, balanced_percent: 24 },
        },
      }),
    );
    expect(withVerdict.trim().split('\r\n')[1].endsWith('72,4,24')).toBe(true);
  });

  it('quotes a scene name containing a comma and an embedded quote', () => {
    const csv = buildSummaryCsv(runRecord({ scene_name: 'Downtown, "Chase" Ch.3' }));
    const dataLine = csv.trim().split('\r\n')[1];
    expect(dataLine).toContain('"Downtown, ""Chase"" Ch.3"');
  });
});

describe('buildRunDetailJson', () => {
  it('serializes the record, samples, and hitches as nested JSON', () => {
    const detail = runDetail({ hitches: [{ t_ms: 100, frame_ms: 80, over_baseline_ms: 60 }] });
    const parsed = JSON.parse(buildRunDetailJson(detail)) as RunDetail;
    expect(parsed.record.id).toBe('run-1');
    expect(parsed.samples).toHaveLength(2);
    expect(parsed.hitches).toEqual([{ t_ms: 100, frame_ms: 80, over_baseline_ms: 60 }]);
  });
});

describe('exportRunCsv / exportRunJson', () => {
  it('saves the samples CSV then the summary CSV, each under a sanitized name', async () => {
    exportTextFileDialogMock.mockResolvedValue(undefined);
    await exportRunCsv(runDetail(), 'Downtown: Chase/Ch.3?');
    expect(exportTextFileDialogMock).toHaveBeenNthCalledWith(
      1,
      expect.stringContaining('t_ms,fps'),
      'Downtown- Chase-Ch.3--samples.csv',
    );
    expect(exportTextFileDialogMock).toHaveBeenNthCalledWith(
      2,
      expect.stringContaining('avg_fps'),
      'Downtown- Chase-Ch.3--summary.csv',
    );
  });

  it('saves one JSON file under a sanitized name', async () => {
    exportTextFileDialogMock.mockResolvedValue(undefined);
    await exportRunJson(runDetail(), 'Build A vs B');
    expect(exportTextFileDialogMock).toHaveBeenCalledWith(expect.stringContaining('"record"'), 'Build A vs B.json');
  });

  it('falls back to a generic name when the given name is blank', async () => {
    exportTextFileDialogMock.mockResolvedValue(undefined);
    await exportRunJson(runDetail(), '   ');
    expect(exportTextFileDialogMock).toHaveBeenCalledWith(expect.any(String), 'vicebench-run.json');
  });
});
