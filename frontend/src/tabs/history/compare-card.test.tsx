// @vitest-environment jsdom
/**
 * CompareCard's "Overlay graph" mode — a frame-time curve per checked run on
 * one chart, alongside the existing numeric Table view. The api module is
 * stubbed so `get_run_detail` returns canned samples per run id, exercising
 * the on-demand per-run fetch, the per-series color assignment, the legend
 * naming, and the >OVERLAY_MAX run-limit behavior.
 */
import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import type { RunDetail, RunRecord, Snapshot } from '../../lib/api';
import { CompareCard } from './compare-card';

const { apiMock } = vi.hoisted(() => ({
  apiMock: { getRunDetail: vi.fn() },
}));

vi.mock('../../lib/api', () => ({ api: apiMock }));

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
      avg_fps: 60,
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

function sample(t_ms: number, frame_ms: number): Snapshot {
  return {
    t_ms,
    frame_ms,
    fps: 1000 / frame_ms,
    cpu_process_percent: 0,
    cpu_system_percent: 0,
    ram_process_mb: 0,
    ram_system_used_mb: 0,
    vram_used_mb: 0,
    vram_budget_mb: 8192,
    vram_valid: false,
    gpu: { util_percent: null, power_watts: null, core_clock_mhz: null, mem_clock_mhz: null, temp_c: null },
  };
}

function samples(n: number): Snapshot[] {
  return Array.from({ length: n }, (_, i) => sample(i * 100, 16 + (i % 3)));
}

function detailFor(record: RunRecord, sampleCount: number): RunDetail {
  return { record, samples: samples(sampleCount), hitches: [], segments: [], metrics: [], metrics_skipped: 0 };
}

const runnerName = () => 'VODKA';

async function flush() {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
}

/** Hovers an element and reads its Tooltip bubble's text, past the
 *  component's flicker-guard show delay — same pattern as
 *  `stat-tiles.test.tsx`'s `tipTextOf`. */
function tipTextOf(el: Element): string {
  vi.useFakeTimers();
  try {
    fireEvent.mouseEnter(el);
    act(() => {
      vi.advanceTimersByTime(350);
    });
    return document.querySelector('[role="tooltip"]')?.textContent ?? '';
  } finally {
    vi.useRealTimers();
  }
}

beforeEach(() => {
  apiMock.getRunDetail.mockReset();
});

describe('CompareCard overlay graph', () => {
  it('renders one curve per run for 2, 3, and 4 selected runs', async () => {
    for (const count of [2, 3, 4]) {
      apiMock.getRunDetail.mockImplementation((id: string) =>
        Promise.resolve(detailFor(runRecord({ id, scene_name: `Scene ${id}` }), 20)),
      );
      const checked = Array.from({ length: count }, (_, i) => runRecord({ id: `run-${i}`, scene_name: `Scene ${i}` }));
      const { unmount } = render(<CompareCard checked={checked} runnerName={runnerName} />);

      fireEvent.click(screen.getByRole('button', { name: 'Overlay graph' }));
      await flush();

      const paths = document.querySelectorAll('.chart-wrap svg > path');
      expect(paths).toHaveLength(count);
      unmount();
    }
  });

  it('gives each series its own distinguishable color', async () => {
    apiMock.getRunDetail.mockImplementation((id: string) =>
      Promise.resolve(detailFor(runRecord({ id }), 20)),
    );
    const checked = [
      runRecord({ id: 'run-0', scene_name: 'Scene 0' }),
      runRecord({ id: 'run-1', scene_name: 'Scene 1' }),
      runRecord({ id: 'run-2', scene_name: 'Scene 2' }),
    ];
    render(<CompareCard checked={checked} runnerName={runnerName} />);
    fireEvent.click(screen.getByRole('button', { name: 'Overlay graph' }));
    await flush();

    const paths = document.querySelectorAll('.chart-wrap svg > path');
    const strokes = Array.from(paths).map(p => (p as SVGPathElement).style.stroke);
    expect(new Set(strokes).size).toBe(strokes.length);
  });

  it('names the legend with each run\'s scene name and date', async () => {
    apiMock.getRunDetail.mockImplementation((id: string) =>
      Promise.resolve(detailFor(runRecord({ id }), 20)),
    );
    const checked = [
      runRecord({ id: 'run-0', scene_name: 'Downtown Cruise', started_at: '2026-12-10T14:30:00Z' }),
      runRecord({ id: 'run-1', scene_name: 'Highway Chase', started_at: '2026-12-11T09:00:00Z' }),
    ];
    render(<CompareCard checked={checked} runnerName={runnerName} />);
    fireEvent.click(screen.getByRole('button', { name: 'Overlay graph' }));
    await flush();

    expect(screen.getByText(/Downtown Cruise — 2026-12-10/)).toBeInTheDocument();
    expect(screen.getByText(/Highway Chase — 2026-12-11/)).toBeInTheDocument();
  });

  it('caps the overlay at 4 runs and says so when more are checked', async () => {
    apiMock.getRunDetail.mockImplementation((id: string) =>
      Promise.resolve(detailFor(runRecord({ id }), 20)),
    );
    const checked = Array.from({ length: 6 }, (_, i) => runRecord({ id: `run-${i}`, scene_name: `Scene ${i}` }));
    render(<CompareCard checked={checked} runnerName={runnerName} />);
    fireEvent.click(screen.getByRole('button', { name: 'Overlay graph' }));
    await flush();

    const paths = document.querySelectorAll('.chart-wrap svg > path');
    expect(paths).toHaveLength(4);
    expect(screen.getByText(/first 4 of 6 checked runs/)).toBeInTheDocument();
    // Only the first 4 (in checked order) are fetched/plotted.
    expect(screen.queryByText(/Scene 4/)).not.toBeInTheDocument();
    expect(screen.queryByText(/Scene 5/)).not.toBeInTheDocument();
  });

  it('explains the overlay cap on the toggle button once 4 runs are checked', () => {
    const checked4 = Array.from({ length: 4 }, (_, i) => runRecord({ id: `run-${i}`, scene_name: `Scene ${i}` }));
    const { unmount } = render(<CompareCard checked={checked4} runnerName={runnerName} />);
    const toggle4 = screen.getByRole('button', { name: 'Overlay graph' });
    expect(tipTextOf(toggle4)).toMatch(/overlay limit \(4 runs\)/);
    unmount();

    const checked6 = Array.from({ length: 6 }, (_, i) => runRecord({ id: `run-${i}`, scene_name: `Scene ${i}` }));
    render(<CompareCard checked={checked6} runnerName={runnerName} />);
    const toggle6 = screen.getByRole('button', { name: 'Overlay graph' });
    expect(tipTextOf(toggle6)).toMatch(/only plots the first 4 checked runs/);
  });

  it('gives the overlay toggle no cap tooltip below the cap', () => {
    const checked = [runRecord({ id: 'run-0' }), runRecord({ id: 'run-1' })];
    render(<CompareCard checked={checked} runnerName={runnerName} />);
    const toggle = screen.getByRole('button', { name: 'Overlay graph' });
    expect(toggle.getAttribute('title')).toBeNull();
    expect(toggle.getAttribute('aria-describedby')).toBeNull();
  });

  it('still shows the Table view by default, unaffected by the overlay toggle existing', () => {
    const checked = [runRecord({ id: 'run-0' }), runRecord({ id: 'run-1' })];
    render(<CompareCard checked={checked} runnerName={runnerName} />);
    expect(document.querySelector('table')).not.toBeNull();
    expect(document.querySelector('.chart-wrap')).toBeNull();
  });
});

describe('CompareCard weather-matrix view', () => {
  it('offers no "View as weather matrix" picker without at least 2 distinct weathers', () => {
    const checked = [
      runRecord({
        id: 'run-0',
        matrix_weather: 'am_clear',
        effective_settings: { values: { display_mode: 'windowed' }, settings_ini_path: null, runner_root: null, registry: { kind: 'vendored', source_url: null, fetched_at: null } },
      }),
      runRecord({
        id: 'run-1',
        matrix_weather: 'am_clear',
        effective_settings: { values: { display_mode: 'borderless' }, settings_ini_path: null, runner_root: null, registry: { kind: 'vendored', source_url: null, fetched_at: null } },
      }),
    ];
    render(<CompareCard checked={checked} runnerName={runnerName} />);
    expect(screen.queryByText('View as weather matrix…')).not.toBeInTheDocument();
  });

  it('offers the picker and renders a weather x value grid once 2+ weathers are present', () => {
    const effFor = (value: string) => ({
      values: { display_mode: value },
      settings_ini_path: null,
      runner_root: null,
      registry: { kind: 'vendored' as const, source_url: null, fetched_at: null },
    });
    const checked = [
      runRecord({ id: 'run-0', matrix_weather: 'am_clear', stats: { ...runRecord().stats, avg_fps: 90 }, effective_settings: effFor('windowed') }),
      runRecord({ id: 'run-1', matrix_weather: 'am_rain', stats: { ...runRecord().stats, avg_fps: 70 }, effective_settings: effFor('windowed') }),
    ];
    render(<CompareCard checked={checked} runnerName={runnerName} />);

    const picker = screen.getByRole('button', { name: 'Setting to view this comparison as a weather matrix of' });
    fireEvent.click(picker);
    const listbox = document.getElementById(picker.getAttribute('aria-controls') ?? '');
    if (listbox === null) throw new Error('weather-matrix picker listbox not found');
    fireEvent.click(within(listbox).getByRole('option', { name: 'display_mode' }));

    fireEvent.click(screen.getByRole('button', { name: 'Share as weather matrix' }));
    expect(screen.getByText('Weather × display_mode matrix')).toBeInTheDocument();
    expect(screen.getByText('Clear')).toBeInTheDocument();
    expect(screen.getByText('Rain')).toBeInTheDocument();
  });
});

describe('CompareCard contaminated-run attribution', () => {
  it('flags a contaminated run in the fairness checklist and the table header, unlike Repeatability/Watch/A-B it does not exclude it', () => {
    const checked = [
      runRecord({ id: 'run-0' }),
      runRecord({ id: 'run-1', contaminated: true }),
    ];
    render(<CompareCard checked={checked} runnerName={runnerName} />);

    expect(screen.getByText('Background')).toBeInTheDocument();
    expect(screen.getByText(/One run was measured while background load competed for resources/)).toBeInTheDocument();
    expect(screen.getAllByText('Contaminated')).toHaveLength(1);
    // Still included in the table (not excluded) — its stats still render.
    expect(document.querySelectorAll('table tbody tr')[0].querySelectorAll('td.num')).toHaveLength(2);
  });

  it('shows no Background fairness warning when no checked run is contaminated', () => {
    const checked = [runRecord({ id: 'run-0' }), runRecord({ id: 'run-1' })];
    render(<CompareCard checked={checked} runnerName={runnerName} />);
    expect(screen.queryByText('Background')).not.toBeInTheDocument();
    expect(screen.queryByText('Contaminated')).not.toBeInTheDocument();
  });
});
