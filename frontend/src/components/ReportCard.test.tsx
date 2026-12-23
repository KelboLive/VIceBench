// @vitest-environment jsdom
/**
 * ReportCard — the shareable single-run report. Pure render, no store: just
 * checks the headline numbers and the clean/hitch pill switch, since the
 * layout itself (reused `.card`/`.tile` classes) is covered by the app's
 * existing CSS, not this component.
 */
import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';

import { ReportCard } from './ReportCard';
import type { RunRecord, Snapshot } from '../lib/api';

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

function samples(n: number): Snapshot[] {
  return Array.from({ length: n }, (_, i) => ({
    t_ms: i * 100,
    fps: 87,
    frame_ms: 11.5,
    cpu_process_percent: 30,
    cpu_system_percent: 10,
    ram_process_mb: 10000,
    ram_system_used_mb: 16000,
    vram_used_mb: 5800,
    vram_budget_mb: 8192,
    vram_valid: true,
    gpu: { util_percent: null, power_watts: null, core_clock_mhz: null, mem_clock_mhz: null, temp_c: null },
  }));
}

describe('ReportCard', () => {
  it('shows the scene name, build label and headline FPS numbers', () => {
    render(<ReportCard record={record()} samples={samples(10)} runnerDisplayName="larp-more-better" />);
    expect(screen.getByText('Downtown chase — Ch. 3')).toBeInTheDocument();
    expect(screen.getByText(/larp-more-better/)).toBeInTheDocument();
    expect(screen.getByText(/v1\.0\.4/)).toBeInTheDocument();
    expect(screen.getByText('87')).toBeInTheDocument(); // avg fps
    expect(screen.getByText('61')).toBeInTheDocument(); // 1% low
  });

  it('shows a clean-run pill when there were no hitches', () => {
    render(<ReportCard record={record()} samples={samples(5)} runnerDisplayName="VODKA" />);
    expect(screen.getByText('clean run')).toBeInTheDocument();
  });

  it('shows a hitch-count pill, singular and plural, when hitches occurred', () => {
    const { rerender } = render(
      <ReportCard
        record={record({ stats: { ...record().stats, hitch_count: 1 } })}
        samples={samples(5)}
        runnerDisplayName="VODKA"
      />,
    );
    expect(screen.getByText('1 hitch')).toBeInTheDocument();

    rerender(
      <ReportCard
        record={record({ stats: { ...record().stats, hitch_count: 3 } })}
        samples={samples(5)}
        runnerDisplayName="VODKA"
      />,
    );
    expect(screen.getByText('3 hitches')).toBeInTheDocument();
  });

  it('shows a Contaminated pill alongside the clean/hitch pill when the run was contaminated', () => {
    render(
      <ReportCard
        record={record({ contaminated: true })}
        samples={samples(5)}
        runnerDisplayName="VODKA"
      />,
    );
    expect(screen.getByText('Contaminated')).toBeInTheDocument();
    expect(screen.getByText('clean run')).toBeInTheDocument();
  });

  it('shows no Contaminated pill for a clean, uncontaminated run', () => {
    render(<ReportCard record={record()} samples={samples(5)} runnerDisplayName="VODKA" />);
    expect(screen.queryByText('Contaminated')).not.toBeInTheDocument();
  });

  it('shows a "Settings used" panel with the run\'s effective settings', () => {
    render(
      <ReportCard
        record={record({
          effective_settings: {
            values: { TextureQuality: 'High' },
            settings_ini_path: null,
            runner_root: null,
            registry: { kind: 'vendored', source_url: null, fetched_at: null },
          },
        })}
        samples={samples(5)}
        runnerDisplayName="VODKA"
      />,
    );
    expect(screen.getByText('Settings used')).toBeInTheDocument();
    expect(screen.getByText('TextureQuality')).toBeInTheDocument();
    expect(screen.getByText('High')).toBeInTheDocument();
  });

  it('omits the "Settings used" panel when the run has neither effective settings nor overrides', () => {
    render(<ReportCard record={record()} samples={samples(5)} runnerDisplayName="VODKA" />);
    expect(screen.queryByText('Settings used')).not.toBeInTheDocument();
  });

  it('omits VRAM from the footer when the VRAM monitor was unavailable', () => {
    render(
      <ReportCard
        record={record({ stats: { ...record().stats, vram_available: false, peak_vram_mb: 0 } })}
        samples={samples(5)}
        runnerDisplayName="VODKA"
      />,
    );
    expect(screen.queryByText(/VRAM/)).not.toBeInTheDocument();
    expect(screen.getByText(/RAM/)).toBeInTheDocument();
  });
});
