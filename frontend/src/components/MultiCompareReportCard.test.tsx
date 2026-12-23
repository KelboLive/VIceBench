// @vitest-environment jsdom
/**
 * MultiCompareReportCard — the shareable report for N hand-picked History
 * runs (no A/B session, no baseline). Pure render: checks the per-run stat
 * columns and that the avg-FPS bar list renders one row per run, for 3, 4
 * and 5 runs, so an arbitrary N is never hardcoded to 3.
 */
import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';

import { MultiCompareReportCard } from './MultiCompareReportCard';
import type { RunRecord } from '../lib/api';

function record(overrides: Partial<RunRecord> = {}): RunRecord {
  return {
    id: '2026-12-19_220000_downtown-chase',
    scene_name: 'Downtown chase — Ch. 3',
    scene_starting_checkpoint: 'Downtown bookmark',
    scene_requires_mods: [],
    scene_macro_hash: 'abc123',
    scene_fingerprint: '',
    runner: null,
    started_at: '2026-12-19T22:00:00-05:00',
    duration_s: 90,
    frame_source: null,
    target_exe: 'game_scarlett_master.exe',
    build: {
      git_describe: 'v1.0.4',
      git_commit: 'a2f91',
      git_dirty: false,
      exe_blake3: null,
      exe_size_bytes: null,
      exe_modified: null,
      label: null,
    },
    hardware: {
      cpu_name: 'i7-13700K',
      logical_cores: 16,
      physical_cores: 8,
      ram_total_mb: 32768,
      os: 'Windows 11',
      gpu_name: 'RTX 4070',
      gpu_vram_total_mb: 12288,
      tool_version: '0.6.0',
    },
    driver_version: '552.12',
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
      sample_count: 900,
      duration_s: 90,
      avg_fps: 87,
      min_fps: 48,
      max_fps: 120,
      low_1pct_fps: 61,
      low_0_1pct_fps: 48,
      frame_ms_p50: 11.5,
      frame_ms_p95: 16.4,
      frame_ms_p99: 20.8,
      avg_cpu_process_percent: 30,
      peak_cpu_process_percent: 55,
      avg_cpu_system_percent: 10,
      avg_vram_mb: 5800,
      peak_vram_mb: 6100,
      vram_budget_mb: 8192,
      vram_available: true,
      avg_ram_process_mb: 10000,
      peak_ram_process_mb: 11400,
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

/** N distinct runs, each with its own build label and a distinct avg FPS so
 *  per-run stat values can be told apart in assertions. */
function runs(n: number): RunRecord[] {
  return Array.from({ length: n }, (_, i) =>
    record({
      id: `run-${i}`,
      build: {
        git_describe: `v1.0.${i}`,
        git_commit: `commit${i}`,
        git_dirty: false,
        exe_blake3: null,
        exe_size_bytes: null,
        exe_modified: null,
        label: `Build ${String.fromCharCode(65 + i)}`,
      },
      stats: {
        ...record().stats,
        avg_fps: 80 + i * 5,
        low_1pct_fps: 50 + i * 3,
        low_0_1pct_fps: 40 + i * 2,
        hitch_count: i,
      },
    }),
  );
}

const runnerName = () => 'VODKA';

describe('MultiCompareReportCard', () => {
  it.each([3, 4, 5])('renders one bar row and one table column per run (n=%i)', n => {
    render(<MultiCompareReportCard runs={runs(n)} runnerName={runnerName} />);
    for (let i = 0; i < n; i++) {
      expect(screen.getAllByText(`Build ${String.fromCharCode(65 + i)}`).length).toBeGreaterThan(0);
    }
    expect(screen.getByText(`${n} runs`)).toBeInTheDocument();
  });

  it('shows each run\'s correct avg FPS, 1%/0.1% low and hitch count', () => {
    render(<MultiCompareReportCard runs={runs(3)} runnerName={runnerName} />);
    // avg fps bar values (rounded) and table values (one decimal) both appear
    expect(screen.getByText('80')).toBeInTheDocument();
    expect(screen.getByText('85')).toBeInTheDocument();
    expect(screen.getByText('90')).toBeInTheDocument();
    expect(screen.getByText('80.0')).toBeInTheDocument();
    expect(screen.getByText('85.0')).toBeInTheDocument();
    expect(screen.getByText('90.0')).toBeInTheDocument();
    expect(screen.getByText('50.0')).toBeInTheDocument(); // 1% low, run 0
    expect(screen.getByText('40.0')).toBeInTheDocument(); // 0.1% low, run 0
    expect(screen.getByText('2')).toBeInTheDocument(); // hitch count, run 2
  });

  it('renders the runner name for each run', () => {
    const named = (r: RunRecord) => (r.id === 'run-0' ? 'larp-more-better' : 'VODKA');
    render(<MultiCompareReportCard runs={runs(3)} runnerName={named} />);
    expect(screen.getByText(/larp-more-better/)).toBeInTheDocument();
  });

  it('shows a "Settings used" panel with one column per run and "—" for runs missing an override', () => {
    const withSettings = runs(2).map((r, i) =>
      i === 0 ? { ...r, settings_snapshot: { ShadowQuality: 'Low', TextureQuality: 'High' } } : r,
    );
    render(<MultiCompareReportCard runs={withSettings} runnerName={runnerName} />);
    expect(screen.getByText(/Settings used/)).toBeInTheDocument();
    expect(screen.getByText('ShadowQuality')).toBeInTheDocument();
    expect(screen.getByText('TextureQuality')).toBeInTheDocument();
    expect(screen.getByText('Low')).toBeInTheDocument();
    expect(screen.getAllByText('—').length).toBeGreaterThan(0); // run-1 has no override for either key
  });

  it('omits the "Settings used" panel when no run has any override', () => {
    render(<MultiCompareReportCard runs={runs(3)} runnerName={runnerName} />);
    expect(screen.queryByText(/Settings used/)).not.toBeInTheDocument();
  });

  it('flags a contaminated run in the bar row and the table column, without excluding it', () => {
    const dirty = runs(2).map((r, i) => (i === 1 ? { ...r, contaminated: true } : r));
    render(<MultiCompareReportCard runs={dirty} runnerName={runnerName} />);
    expect(screen.getAllByText('Contaminated')).toHaveLength(2); // bar row + table header
    expect(screen.getByText(/One run/)).toBeInTheDocument();
    expect(screen.getByText(/measured under background load competing for/)).toBeInTheDocument();
    // Run B's stats still render — not dropped from the report.
    expect(screen.getByText('85.0')).toBeInTheDocument();
  });

  it('shows no contamination note when no run is contaminated', () => {
    render(<MultiCompareReportCard runs={runs(2)} runnerName={runnerName} />);
    expect(screen.queryByText('Contaminated')).not.toBeInTheDocument();
  });
});
