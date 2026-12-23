// @vitest-environment jsdom
/**
 * WeatherMatrixReportCard — the shareable 2D grid report for a weather ×
 * settings matrix: rows are weather conditions, columns are the setting's
 * values, each cell is that pair's avg FPS.
 */
import { describe, expect, it } from 'vitest';
import { render, screen, within } from '@testing-library/react';

import { WeatherMatrixReportCard } from './WeatherMatrixReportCard';
import type { EffectiveSettings, RunRecord } from '../lib/api';

function effectiveSettings(values: Record<string, string>): EffectiveSettings {
  return {
    values,
    settings_ini_path: null,
    runner_root: null,
    registry: { kind: 'vendored', source_url: null, fetched_at: null },
  };
}

function record(id: string, weather: string, settingValue: string, avgFps: number): RunRecord {
  return {
    id,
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
    effective_settings: effectiveSettings({ display_mode: settingValue }),
    ran_with_creator_settings: false,
    launch_summary: null,
    ab_test_id: null,
    arm_id: null,
    matrix_weather: weather,
    contaminated: false,
    background_stats: null,
    low_pct_history: [],
    stats: {
      sample_count: 900,
      duration_s: 90,
      avg_fps: avgFps,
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
  };
}

describe('WeatherMatrixReportCard', () => {
  it('lays out a row per weather and a column per setting value', () => {
    const runs = [
      record('r0', 'am_clear', 'windowed', 90),
      record('r1', 'am_clear', 'borderless', 95),
      record('r2', 'am_rain', 'windowed', 70),
      record('r3', 'am_rain', 'borderless', 72),
    ];
    render(<WeatherMatrixReportCard runs={runs} settingKey="display_mode" settingLabel="Window mode" />);
    expect(screen.getByText('Weather × Window mode matrix')).toBeInTheDocument();
    expect(screen.getByText('Clear')).toBeInTheDocument();
    expect(screen.getByText('Rain')).toBeInTheDocument();
    const table = screen.getByRole('table');
    expect(within(table).getByText('windowed')).toBeInTheDocument();
    expect(within(table).getByText('borderless')).toBeInTheDocument();
    expect(within(table).getByText('90.0')).toBeInTheDocument();
    expect(within(table).getByText('72.0')).toBeInTheDocument();
  });

  it('averages repeated passes of the same (weather, value) pair', () => {
    const runs = [
      record('r0', 'am_clear', 'windowed', 80),
      record('r1', 'am_clear', 'windowed', 100),
    ];
    render(<WeatherMatrixReportCard runs={runs} settingKey="display_mode" settingLabel="Window mode" />);
    expect(screen.getByText('90.0')).toBeInTheDocument();
  });

  it('shows an em dash for a pair with no recorded pass', () => {
    const runs = [
      record('r0', 'am_clear', 'windowed', 90),
      record('r1', 'am_clear', 'borderless', 95),
      record('r2', 'am_rain', 'windowed', 70),
      // No am_rain/borderless pass recorded (e.g. a skipped matrix entry).
    ];
    render(<WeatherMatrixReportCard runs={runs} settingKey="display_mode" settingLabel="Window mode" />);
    expect(screen.getByText('—')).toBeInTheDocument();
  });

  it('flags a cell whose run was contaminated, without dropping it from the average', () => {
    const runs = [
      { ...record('r0', 'am_clear', 'windowed', 90), contaminated: true },
      record('r1', 'am_rain', 'windowed', 70),
    ];
    render(<WeatherMatrixReportCard runs={runs} settingKey="display_mode" settingLabel="Window mode" />);
    expect(screen.getByText(/Cells marked \* include a run measured under background load/)).toBeInTheDocument();
    expect(screen.getByText('90.0')).toBeInTheDocument(); // the contaminated run's own value still counts
    expect(screen.getByText('*')).toBeInTheDocument();
  });

  it('shows no contamination note when no run is contaminated', () => {
    const runs = [record('r0', 'am_clear', 'windowed', 90), record('r1', 'am_rain', 'windowed', 70)];
    render(<WeatherMatrixReportCard runs={runs} settingKey="display_mode" settingLabel="Window mode" />);
    expect(screen.queryByText(/Cells marked \*/)).not.toBeInTheDocument();
  });
});
