// @vitest-environment jsdom
/**
 * History — the Regression watch panel. The store is real (StoreProvider)
 * with the api module and the telemetry stream stubbed, exercising the pin
 * (Watch button), the re-pin confirm, the watch card's drift verdict, and the
 * delete wiring against the generated command wrappers.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, within } from '@testing-library/react';

import type { AppState, DriftVerdict, RunRecord, Watch } from '../lib/api';
import { Toasts } from '../components/Toasts';
import { StoreProvider } from '../state';
import { makeAppState } from '../test-fixtures';
import { tipTextOf } from '../test-dom-utils';
import { History } from './History';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: {
    getState: vi.fn(),
    setBaseline: vi.fn(),
    deleteBaseline: vi.fn(),
    deleteRun: vi.fn(),
    getRunDetail: vi.fn(),
    exportTextFileDialog: vi.fn(),
    repeatabilityReport: vi.fn(),
  },
  listenMock: vi.fn(),
}));

vi.mock('../lib/api', () => ({ api: apiMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));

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

/** Full Watch with neutral defaults; override only what a test cares about. */
function watch(overrides: Partial<Watch> = {}): Watch {
  return {
    id: 'watch-1',
    scene_name: 'Downtown Cruise',
    scene_macro_hash: 'abc123',
    scene_fingerprint: '',
    baseline_run_id: 'run-1',
    created_at: '2026-12-11T09:00:00Z',
    note: null,
    ...overrides,
  };
}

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
    comparison_avg_fps_median: 52,
    avg_fps_delta: -8,
    avg_fps_delta_pct: -13.3,
    noise_band: 1.5,
    call: 'LikelyReal',
    summary:
      'avg-FPS dropped 13.3% vs the baseline — beyond the run-to-run noise band, likely a real regression.',
    ...overrides,
  };
}

/** Flush pending promise chains (bootstrap, command returns) under act. */
async function flush() {
  await act(async () => {
    await Promise.resolve();
  });
}

async function renderHistory(overrides?: Partial<AppState>) {
  apiMock.getState.mockResolvedValue(makeAppState(overrides));
  const result = render(
    <StoreProvider>
      <History />
      {/* Mounted alongside the tab so command-failure toasts are observable. */}
      <Toasts />
    </StoreProvider>,
  );
  await flush();
  return result;
}

beforeEach(() => {
  for (const fn of Object.values(apiMock)) fn.mockReset();
  listenMock.mockReset();
  listenMock.mockResolvedValue(() => {});
  // The Repeatability card fetches on mount; an empty report keeps it a
  // no-op for every test below that doesn't care about it.
  apiMock.repeatabilityReport.mockResolvedValue({
    groups: [],
    single_run_scenes: 0,
    contaminated_runs_excluded: 0,
    avg_fps_cv_median: null,
  });
});

describe('History — regression watch', () => {
  it('the Watch button pins the run as its scene baseline', async () => {
    apiMock.setBaseline.mockResolvedValue(makeAppState({ history: [runRecord()] }));
    await renderHistory({ history: [runRecord()] });

    fireEvent.click(screen.getByRole('button', { name: /^More for Downtown Cruise/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Watch for slowdowns from here' }));
    await flush();

    expect(apiMock.setBaseline).toHaveBeenCalledTimes(1);
    expect(apiMock.setBaseline).toHaveBeenCalledWith('run-1', null);
  });

  it('re-pinning a watched scene confirms before replacing the baseline', async () => {
    apiMock.setBaseline.mockResolvedValue(makeAppState({ history: [runRecord()] }));
    await renderHistory({
      history: [runRecord()],
      watches: [watch()],
      drift: [driftVerdict()],
    });

    // Declining the confirm dialog leaves the existing watch alone.
    fireEvent.click(screen.getByRole('button', { name: /^More for Downtown Cruise/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Watch for slowdowns from here' }));
    await flush();
    expect(screen.getByRole('dialog')).toBeInTheDocument();
    expect(apiMock.setBaseline).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await flush();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(apiMock.setBaseline).not.toHaveBeenCalled();

    // Accepting replaces it.
    fireEvent.click(screen.getByRole('button', { name: /^More for Downtown Cruise/ }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Watch for slowdowns from here' }));
    await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Re-pin' }));
    await flush();
    expect(apiMock.setBaseline).toHaveBeenCalledTimes(1);
    expect(apiMock.setBaseline).toHaveBeenCalledWith('run-1', null);
  });

  it('the watch card shows the scene, baseline, note, and drift verdict', async () => {
    await renderHistory({
      history: [runRecord()],
      watches: [watch({ note: 'after driver 566.36' })],
      drift: [driftVerdict()],
    });

    fireEvent.click(screen.getByRole('button', { name: 'Regression watch' }));
    expect(screen.getByRole('heading', { name: 'Regression watch' })).toBeTruthy();
    // The drift pill is wrapped in a Tooltip carrying the shareable summary.
    const pill = screen.getByText('Likely real');
    expect(tipTextOf(pill)).toContain('likely a real regression');
    // The note is shown verbatim.
    expect(screen.getByText('after driver 566.36')).toBeTruthy();
    // The drift numbers: baseline → comparison median, delta, band, run count.
    expect(screen.getByText(/60\.0 → 52\.0 FPS/)).toBeTruthy();
    expect(screen.getByText(/-8\.0 \(-13\.3%\)/)).toBeTruthy();
    expect(screen.getByText(/±1\.5 band · 3 runs/)).toBeTruthy();
  });

  it('a missing baseline run says so instead of comparing against nothing', async () => {
    await renderHistory({
      history: [],
      watches: [watch({ baseline_run_id: 'gone' })],
      drift: [
        driftVerdict({
          call: 'BaselineMissing',
          baseline_avg_fps: 0,
          summary:
            'The baseline run gone is no longer in the history — re-pin the watch to restore it.',
        }),
      ],
    });

    fireEvent.click(screen.getByRole('button', { name: 'Regression watch' }));
    expect(screen.getByText('run no longer in history')).toBeTruthy();
    expect(screen.getByText('Baseline missing')).toBeTruthy();
  });

  it('the watch Delete button removes the watch', async () => {
    apiMock.deleteBaseline.mockResolvedValue(makeAppState({ history: [runRecord()] }));
    await renderHistory({
      history: [runRecord()],
      watches: [watch()],
      drift: [driftVerdict()],
    });

    fireEvent.click(screen.getByRole('button', { name: 'Regression watch' }));
    fireEvent.click(screen.getByRole('button', { name: 'Delete watch for Downtown Cruise' }));
    await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Remove' }));
    await flush();

    expect(apiMock.deleteBaseline).toHaveBeenCalledTimes(1);
    expect(apiMock.deleteBaseline).toHaveBeenCalledWith('watch-1');
  });

  it('an unreadable watch count surfaces a warning banner', async () => {
    await renderHistory({
      history: [runRecord()],
      watches: [watch()],
      watches_unreadable: 1,
      drift: [driftVerdict()],
    });

    fireEvent.click(screen.getByRole('button', { name: 'Regression watch' }));
    expect(screen.getByText(/couldn't be read/)).toBeTruthy();
  });

  it('the card is absent when no watch is pinned', async () => {
    await renderHistory({ history: [runRecord()] });
    // No watches and nothing unreadable — the Regression watch mode isn't
    // even offered in the analysis switcher, so its heading can't appear.
    expect(screen.queryByRole('button', { name: 'Regression watch' })).toBeNull();
    expect(screen.queryByRole('heading', { name: 'Regression watch' })).toBeNull();
  });
});

describe('History — contamination surfacing', () => {
  it('a contaminated run carries a warning pill in the table', async () => {
    await renderHistory({ history: [runRecord({ contaminated: true })] });

    const pill = screen.getByText('Contaminated');
    // The pill explains what contamination means for comparisons, via Tooltip.
    expect(tipTextOf(pill)).toContain('excluded from tests');
  });

  it('a clean run carries no contamination pill', async () => {
    await renderHistory({ history: [runRecord()] });
    expect(screen.queryByText('Contaminated')).toBeNull();
  });

  it('the watch card surfaces the contaminated-run exclusion count', async () => {
    await renderHistory({
      history: [runRecord()],
      watches: [watch()],
      drift: [driftVerdict({ excluded_contaminated: 2 })],
    });

    fireEvent.click(screen.getByRole('button', { name: 'Regression watch' }));
    expect(screen.getByText(/2 contaminated run\(s\) excluded/)).toBeTruthy();
  });

  it('the detail panel shows the background-load stats of a contaminated run', async () => {
    const record = runRecord({
      contaminated: true,
      background_stats: {
        avg_cpu_percent: 35,
        peak_cpu_percent: 62,
        avg_ram_mb: 6000,
        peak_ram_mb: 8000,
        sample_count: 30,
      },
    });
    apiMock.getRunDetail.mockResolvedValue({
      record,
      samples: [],
      hitches: [],
      segments: [],
      metrics: [],
      metrics_skipped: 0,
    });
    await renderHistory({ history: [record] });

    fireEvent.click(screen.getByRole('button', { name: 'Graph' }));
    await flush();

    expect(screen.getByText(/Background load/)).toBeTruthy();
    expect(screen.getByText(/35\.0%/)).toBeTruthy();
    expect(screen.getByText(/contaminated: this run is excluded/)).toBeTruthy();
  });

  it('the detail panel switches to the low-percentile-history chart on toggle', async () => {
    const record = runRecord({
      low_pct_history: [
        { t_ms: 0, low_1pct_fps: 58, low_0_1pct_fps: 50 },
        { t_ms: 5_000, low_1pct_fps: 59, low_0_1pct_fps: 52 },
      ],
    });
    apiMock.getRunDetail.mockResolvedValue({
      record,
      samples: [],
      hitches: [],
      segments: [],
      metrics: [],
      metrics_skipped: 0,
    });
    await renderHistory({ history: [record] });

    fireEvent.click(screen.getByRole('button', { name: 'Graph' }));
    await flush();
    // Before the toggle: the usual empty-samples note, not the lows chart.
    expect(screen.getByText(/No per-frame samples saved/)).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Lows over time' }));
    expect(screen.queryByText(/No per-frame samples saved/)).toBeNull();
    const chart = document.querySelector('.chart-wrap');
    expect(chart).not.toBeNull();
    expect(chart!.querySelectorAll('svg > path')).toHaveLength(2);
    expect(within(chart!.parentElement as HTMLElement).getByText('1% low')).toBeTruthy();
    expect(within(chart!.parentElement as HTMLElement).getByText('0.1% low')).toBeTruthy();
  });

  it('the lows chart shows its own empty note for a run recorded before this history existed', async () => {
    const record = runRecord({ low_pct_history: [] });
    apiMock.getRunDetail.mockResolvedValue({
      record,
      samples: [],
      hitches: [],
      segments: [],
      metrics: [],
      metrics_skipped: 0,
    });
    await renderHistory({ history: [record] });

    fireEvent.click(screen.getByRole('button', { name: 'Graph' }));
    await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Lows over time' }));

    expect(screen.getByText(/recorded before this chart existed/)).toBeTruthy();
  });
});

describe('History — per-pass measurement windows', () => {
  // A minimal sample so the detail panel renders the graph + segment table
  // rather than the empty-sample note.
  const oneSample = {
    t_ms: 0, fps: 60, frame_ms: 16.6, cpu_process_percent: 25, cpu_system_percent: 12,
    ram_process_mb: 2048, ram_system_used_mb: 16384, vram_used_mb: 4096, vram_budget_mb: 8192, vram_valid: true,
  };

  it('the detail panel shows the per-segment breakdown of a run', async () => {
    const record = runRecord();
    // Four segments with distinct avg FPS so the table is verifiable.
    const segments = [0, 1, 2, 3].map(i => ({
      index: i,
      frame_share_percent: 25,
      stats: {
        sample_count: 10, duration_s: 30, avg_fps: 50 + i * 10, min_fps: 40, max_fps: 60,
        low_1pct_fps: 45, low_0_1pct_fps: 42, frame_ms_p50: 20, frame_ms_p95: 22, frame_ms_p99: 24,
        avg_cpu_process_percent: 25, peak_cpu_process_percent: 40, avg_cpu_system_percent: 12,
        avg_vram_mb: 4096, peak_vram_mb: 6144, vram_budget_mb: 8192, vram_available: true,
        avg_ram_process_mb: 2048, peak_ram_process_mb: 3072,
        hitch_count: i, hitch_total_extra_ms: i * 5, worst_hitch_ms: 80,
      },
    }));
    apiMock.getRunDetail.mockResolvedValue({
      record,
      samples: [oneSample],
      hitches: [],
      segments,
      metrics: [],
      metrics_skipped: 0,
    });
    await renderHistory({ history: [record] });

    fireEvent.click(screen.getByRole('button', { name: 'Graph' }));
    await flush();

    // The table header and the four pass rows render.
    expect(screen.getByText('Pass')).toBeTruthy();
    expect(screen.getByText('first quarter')).toBeTruthy();
    expect(screen.getByText('last quarter')).toBeTruthy();
    // Segment 0 avg FPS 50.0, segment 3 avg FPS 80.0.
    expect(screen.getByText('50.0')).toBeTruthy();
    expect(screen.getByText('80.0')).toBeTruthy();
  });

  it('the segment table is absent for a run with no segments', async () => {
    const record = runRecord();
    apiMock.getRunDetail.mockResolvedValue({
      record,
      samples: [oneSample],
      hitches: [],
      segments: [],
      metrics: [],
      metrics_skipped: 0,
    });
    await renderHistory({ history: [record] });

    fireEvent.click(screen.getByRole('button', { name: 'Graph' }));
    await flush();

    expect(screen.queryByText('Pass')).toBeNull();
  });
});

describe('History — collected metrics (probe side-channel)', () => {
  const oneSample = {
    t_ms: 0, fps: 60, frame_ms: 16.6, cpu_process_percent: 25, cpu_system_percent: 12,
    ram_process_mb: 2048, ram_system_used_mb: 16384, vram_used_mb: 4096, vram_budget_mb: 8192, vram_valid: true,
  };

  it('the detail panel shows a collected metric a probe wrote', async () => {
    const record = runRecord();
    apiMock.getRunDetail.mockResolvedValue({
      record,
      samples: [oneSample],
      hitches: [],
      segments: [],
      metrics: [
        {
          metric: 'gpu_temp_c',
          sample_count: 2,
          min: 61.5,
          max: 62,
          avg: 61.75,
          first_ns: 1734720000000000,
          last_ns: 1734720100000000,
        },
      ],
      metrics_skipped: 0,
    });
    await renderHistory({ history: [record] });

    fireEvent.click(screen.getByRole('button', { name: 'Graph' }));
    await flush();

    expect(screen.getByText(/Collected metrics/)).toBeTruthy();
    expect(screen.getByText('gpu_temp_c')).toBeTruthy();
    expect(screen.getByText('61.75')).toBeTruthy();
  });

  it('the metrics section is absent for a run with no collected metrics', async () => {
    const record = runRecord();
    apiMock.getRunDetail.mockResolvedValue({
      record,
      samples: [oneSample],
      hitches: [],
      segments: [],
      metrics: [],
      metrics_skipped: 0,
    });
    await renderHistory({ history: [record] });

    fireEvent.click(screen.getByRole('button', { name: 'Graph' }));
    await flush();

    expect(screen.queryByText(/Collected metrics/)).toBeNull();
  });

  it('the metrics section surfaces the skipped-line count', async () => {
    const record = runRecord();
    apiMock.getRunDetail.mockResolvedValue({
      record,
      samples: [oneSample],
      hitches: [],
      segments: [],
      metrics: [
        {
          metric: 'gpu_temp_c',
          sample_count: 1,
          min: 61,
          max: 61,
          avg: 61,
          first_ns: 1734720000000000,
          last_ns: 1734720000000000,
        },
      ],
      metrics_skipped: 3,
    });
    await renderHistory({ history: [record] });

    fireEvent.click(screen.getByRole('button', { name: 'Graph' }));
    await flush();

    expect(screen.getByText(/3 malformed lines skipped/)).toBeTruthy();
  });
});

describe('History — filter bar', () => {
  const runnerOptions = [
    { id: 'vodka', display_name: 'VODKA', blurb: '' },
    { id: 'proton', display_name: 'PROTON', blurb: '' },
  ];
  const runs = [
    runRecord({
      id: 'run-a',
      scene_name: 'Downtown Cruise',
      runner: 'vodka',
      started_at: '2026-12-20T10:00:00Z',
    }),
    runRecord({
      id: 'run-b',
      scene_name: 'Highway Chase',
      runner: 'proton',
      started_at: '2026-11-01T10:00:00Z',
    }),
    runRecord({
      id: 'run-c',
      scene_name: 'Highway Chase',
      runner: 'vodka',
      started_at: '2026-12-21T10:00:00Z',
    }),
  ];

  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date('2026-12-22T12:00:00Z'));
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  /** The runs list container — scoped queries here avoid matching the scene
   *  dropdown's own (CSS-hidden but still DOM-present) option buttons, which
   *  repeat every scene name regardless of the active filter. */
  const rowsContainer = () => document.querySelector('.hr-rows-viewport') as HTMLElement;

  it('search filters rows by scene name, case-insensitively', async () => {
    await renderHistory({ history: runs, runner: { pick: null, auto: null, options: runnerOptions } });

    fireEvent.change(screen.getByLabelText('Search history'), { target: { value: 'downtown' } });

    expect(within(rowsContainer()).getByText('Downtown Cruise')).toBeTruthy();
    expect(within(rowsContainer()).queryByText('Highway Chase')).toBeNull();
  });

  it('search filters rows by runner display name', async () => {
    await renderHistory({ history: runs, runner: { pick: null, auto: null, options: runnerOptions } });

    fireEvent.change(screen.getByLabelText('Search history'), { target: { value: 'proton' } });

    // Only run-b (PROTON) remains; the other two Highway Chase / Downtown
    // Cruise rows ran on VODKA.
    expect(screen.getAllByRole('checkbox', { name: /Compare/ })).toHaveLength(1);
    expect(within(rowsContainer()).getByText('Highway Chase')).toBeTruthy();
  });

  it('search filters rows by driver version', async () => {
    const runsWithDrivers = [
      runRecord({ id: 'run-a', scene_name: 'Downtown Cruise', driver_version: 'GeForce 581.29' }),
      runRecord({ id: 'run-b', scene_name: 'Highway Chase', driver_version: 'Radeon 24.12.1' }),
    ];
    await renderHistory({ history: runsWithDrivers, runner: { pick: null, auto: null, options: runnerOptions } });

    fireEvent.change(screen.getByLabelText('Search history'), { target: { value: '581.29' } });

    expect(within(rowsContainer()).getByText('Downtown Cruise')).toBeTruthy();
    expect(within(rowsContainer()).queryByText('Highway Chase')).toBeNull();
  });

  it('search filters rows by build label', async () => {
    const runsWithBuilds = [
      runRecord({
        id: 'run-a',
        scene_name: 'Downtown Cruise',
        build: {
          git_describe: null,
          git_commit: null,
          git_dirty: false,
          exe_blake3: null,
          exe_size_bytes: null,
          exe_modified: null,
          label: 'shader-branch #214',
        },
      }),
      runRecord({ id: 'run-b', scene_name: 'Highway Chase' }),
    ];
    await renderHistory({ history: runsWithBuilds, runner: { pick: null, auto: null, options: runnerOptions } });

    fireEvent.change(screen.getByLabelText('Search history'), { target: { value: 'shader-branch' } });

    expect(within(rowsContainer()).getByText('Downtown Cruise')).toBeTruthy();
    expect(within(rowsContainer()).queryByText('Highway Chase')).toBeNull();
  });

  it('search filters rows by GPU name', async () => {
    const runsWithGpus = [
      runRecord({
        id: 'run-a',
        scene_name: 'Downtown Cruise',
        hardware: {
          cpu_name: 'CPU',
          logical_cores: 8,
          physical_cores: 8,
          ram_total_mb: 32768,
          os: 'Windows',
          gpu_name: 'RTX 4090',
          gpu_vram_total_mb: 24576,
          tool_version: '1.0',
        },
      }),
      runRecord({ id: 'run-b', scene_name: 'Highway Chase' }),
    ];
    await renderHistory({ history: runsWithGpus, runner: { pick: null, auto: null, options: runnerOptions } });

    fireEvent.change(screen.getByLabelText('Search history'), { target: { value: 'rtx 4090' } });

    expect(within(rowsContainer()).getByText('Downtown Cruise')).toBeTruthy();
    expect(within(rowsContainer()).queryByText('Highway Chase')).toBeNull();
  });

  it('the scene dropdown filters to exactly that scene', async () => {
    await renderHistory({ history: runs, runner: { pick: null, auto: null, options: runnerOptions } });

    fireEvent.click(screen.getByRole('button', { name: 'Filter by scene' }));
    fireEvent.click(screen.getByRole('option', { name: 'Highway Chase' }));

    expect(screen.getAllByRole('checkbox', { name: /Compare/ })).toHaveLength(2);
    expect(within(rowsContainer()).queryByText('Downtown Cruise')).toBeNull();
  });

  it('the date-range dropdown excludes runs older than the preset window', async () => {
    await renderHistory({ history: runs, runner: { pick: null, auto: null, options: runnerOptions } });

    fireEvent.click(screen.getByRole('button', { name: 'Filter by date range' }));
    fireEvent.click(screen.getByRole('option', { name: 'Last 7 days' }));

    // run-b (2026-11-01) falls outside the last 7 days from the mocked
    // "now" (2026-12-22); run-a and run-c (12-20/12-21) stay.
    expect(screen.getAllByRole('checkbox', { name: /Compare/ })).toHaveLength(2);
  });

  it('shows a no-match empty state when filters exclude every run', async () => {
    await renderHistory({ history: runs, runner: { pick: null, auto: null, options: runnerOptions } });

    fireEvent.change(screen.getByLabelText('Search history'), { target: { value: 'nope, no such scene' } });

    expect(screen.getByText('No runs match the current filters.')).toBeTruthy();
  });

  it('the stat strip shows the filtered count alongside the full total while a filter is active', async () => {
    await renderHistory({ history: runs, runner: { pick: null, auto: null, options: runnerOptions } });

    expect(screen.getByText('3')).toBeTruthy();

    fireEvent.change(screen.getByLabelText('Search history'), { target: { value: 'downtown' } });
    expect(screen.getByText('1 of 3')).toBeTruthy();
  });

  it('the Repeated set and Scenes tracked stats stay based on the full history while filtered', async () => {
    await renderHistory({ history: runs, runner: { pick: null, auto: null, options: runnerOptions } });

    fireEvent.change(screen.getByLabelText('Search history'), { target: { value: 'downtown' } });

    // 2 distinct scenes across all 3 runs, unaffected by the active filter.
    const scenesStat = screen.getByText('Scenes tracked').closest('.hr-stat');
    expect(within(scenesStat as HTMLElement).getByText('2')).toBeTruthy();
  });

  it('a Compare selection survives clearing the filter that hid it', async () => {
    await renderHistory({ history: runs, runner: { pick: null, auto: null, options: runnerOptions } });

    // Select run-a (Downtown Cruise), then filter it out of view.
    fireEvent.click(screen.getAllByRole('checkbox', { name: /Compare/ })[0]);
    fireEvent.click(screen.getByRole('button', { name: 'Filter by scene' }));
    fireEvent.click(screen.getByRole('option', { name: 'Highway Chase' }));
    expect(within(rowsContainer()).queryByText('Downtown Cruise')).toBeNull();

    // Clear the filter — the Compare panel still reflects the selection
    // (it never relies on which rows are currently rendered).
    fireEvent.click(screen.getByRole('button', { name: 'Filter by scene' }));
    fireEvent.click(screen.getByRole('option', { name: 'All scenes' }));
    const boxes = screen.getAllByRole('checkbox', { name: /Compare/ });
    expect(boxes.find(b => (b as HTMLInputElement).checked)).toBeTruthy();
  });
});

describe('History — virtualized runs list', () => {
  it(
    'renders fewer row-cards than the full history for a long list',
    async () => {
      const many = Array.from({ length: 200 }, (_, i) =>
        runRecord({ id: `run-${i}`, scene_name: `Scene ${i}`, started_at: '2026-12-10T10:00:00Z' }),
      );
      await renderHistory({ history: many });

      const rendered = screen.getAllByRole('checkbox', { name: /Compare/ }).length;
      expect(rendered).toBeGreaterThan(0);
      expect(rendered).toBeLessThan(200);
      // The stat strip still reflects the true, full count.
      const runsStat = screen.getByText('Runs recorded').closest('.hr-stat');
      expect(within(runsStat as HTMLElement).getByText('200')).toBeTruthy();
    },
    // Rendering/measuring 200 row-cards is slower than the usual few-run
    // fixtures, and slower still under a loaded test-runner (many parallel
    // worker processes) — give it real headroom rather than the 5s default.
    20_000,
  );
});

describe('History — detail panel raw-data export', () => {
  it('Export CSV saves the samples CSV then the summary CSV via the save dialog', async () => {
    const record = runRecord();
    apiMock.getRunDetail.mockResolvedValue({
      record,
      samples: [
        { t_ms: 0, fps: 60, frame_ms: 16.67, cpu_process_percent: 10, cpu_system_percent: 20, ram_process_mb: 500, ram_system_used_mb: 4000, vram_used_mb: 1000, vram_budget_mb: 8192, vram_valid: true, gpu: { util_percent: null, power_watts: null, core_clock_mhz: null, mem_clock_mhz: null, temp_c: null } },
      ],
      hitches: [],
      segments: [],
      metrics: [],
      metrics_skipped: 0,
    });
    apiMock.exportTextFileDialog.mockResolvedValue(makeAppState({ history: [record] }));
    await renderHistory({ history: [record] });

    fireEvent.click(screen.getByRole('button', { name: 'Graph' }));
    await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Export this run' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'As a table (CSV)…' }));
    await flush();

    expect(apiMock.exportTextFileDialog).toHaveBeenCalledTimes(2);
    expect(apiMock.exportTextFileDialog).toHaveBeenNthCalledWith(
      1,
      expect.stringContaining('t_ms,fps'),
      expect.stringContaining('-samples.csv'),
    );
    expect(apiMock.exportTextFileDialog).toHaveBeenNthCalledWith(
      2,
      expect.stringContaining('avg_fps'),
      expect.stringContaining('-summary.csv'),
    );
  });

  it('Export JSON saves the full run detail as one file via the save dialog', async () => {
    const record = runRecord();
    apiMock.getRunDetail.mockResolvedValue({
      record,
      samples: [],
      hitches: [],
      segments: [],
      metrics: [],
      metrics_skipped: 0,
    });
    apiMock.exportTextFileDialog.mockResolvedValue(makeAppState({ history: [record] }));
    await renderHistory({ history: [record] });

    fireEvent.click(screen.getByRole('button', { name: 'Graph' }));
    await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Export this run' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Everything (JSON)…' }));
    await flush();

    expect(apiMock.exportTextFileDialog).toHaveBeenCalledTimes(1);
    expect(apiMock.exportTextFileDialog).toHaveBeenCalledWith(
      expect.stringContaining('"record"'),
      expect.stringContaining('.json'),
    );
  });

  it('surfaces a toast when the export save dialog fails', async () => {
    const record = runRecord();
    apiMock.getRunDetail.mockResolvedValue({
      record,
      samples: [],
      hitches: [],
      segments: [],
      metrics: [],
      metrics_skipped: 0,
    });
    apiMock.exportTextFileDialog.mockRejectedValue(new Error('disk full'));
    await renderHistory({ history: [record] });

    fireEvent.click(screen.getByRole('button', { name: 'Graph' }));
    await flush();
    fireEvent.click(screen.getByRole('button', { name: 'Export this run' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Everything (JSON)…' }));
    await flush();

    expect(screen.getByText('disk full')).toBeTruthy();
  });
});

describe('History — per-scene compare shortcut', () => {
  // Three runs of the same scene+hash; history is newest-first.
  const sceneRuns = [
    runRecord({ id: 'run-1', started_at: '2026-12-12T10:00:00Z' }),
    runRecord({ id: 'run-2', started_at: '2026-12-11T10:00:00Z' }),
    runRecord({ id: 'run-3', started_at: '2026-12-10T10:00:00Z' }),
  ];

  it('the Compare button checks the scene\'s last two runs and anchors to the panel', async () => {
    // jsdom's scrollIntoView is a no-op stub; spy on it to pin the anchor.
    const scrollSpy = vi.spyOn(Element.prototype, 'scrollIntoView');
    await renderHistory({ history: sceneRuns });

    fireEvent.click(
      screen.getByRole('button', { name: 'Compare the last 2 runs of Downtown Cruise' }),
    );

    // The two newest runs are checked; the third stays unchecked. DOM order
    // matches history order (newest-first), so boxes[0..1] are run-1/run-2.
    const boxes = screen.getAllByRole('checkbox', { name: 'Compare Downtown Cruise' });
    expect(boxes[0]).toBeChecked();
    expect(boxes[1]).toBeChecked();
    expect(boxes[2]).not.toBeChecked();

    // The Compare panel rendered with the newest run as baseline, and the
    // view anchored to it.
    expect(screen.getByText('Baseline')).toBeInTheDocument();
    await vi.waitFor(() => expect(scrollSpy).toHaveBeenCalledTimes(1));
    scrollSpy.mockRestore();
  });

  it('the shortcut replaces a manual selection rather than adding to it', async () => {
    await renderHistory({ history: sceneRuns });

    // Manually check the oldest run first, then use the shortcut.
    const boxes = screen.getAllByRole('checkbox', { name: 'Compare Downtown Cruise' });
    fireEvent.click(boxes[2]);
    expect(boxes[2]).toBeChecked();

    fireEvent.click(
      screen.getByRole('button', { name: 'Compare the last 2 runs of Downtown Cruise' }),
    );

    // The manual pick is dropped; only the last two remain checked.
    expect(boxes[0]).toBeChecked();
    expect(boxes[1]).toBeChecked();
    expect(boxes[2]).not.toBeChecked();
  });
});

describe('History — share comparison report', () => {
  const sceneRuns = [
    runRecord({ id: 'run-1', started_at: '2026-12-12T10:00:00Z' }),
    runRecord({ id: 'run-2', started_at: '2026-12-11T10:00:00Z' }),
    runRecord({ id: 'run-3', started_at: '2026-12-10T10:00:00Z' }),
  ];

  it('has no "Share this comparison" button when fewer than two runs are checked', async () => {
    await renderHistory({ history: sceneRuns });
    fireEvent.click(screen.getByRole('button', { name: 'Compare' }));
    expect(screen.queryByRole('button', { name: 'Share this comparison' })).not.toBeInTheDocument();
  });

  it('offers to compare as soon as two are ticked, and shows it', async () => {
    await renderHistory({ history: sceneRuns });
    const boxes = screen.getAllByRole('checkbox', { name: 'Compare Downtown Cruise' });
    fireEvent.click(boxes[0]);
    expect(screen.getByText('Tick one more to compare')).toBeInTheDocument();
    fireEvent.click(boxes[1]);
    fireEvent.click(screen.getByRole('button', { name: 'Compare 2 runs' }));
    expect(screen.getByText('Baseline')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Clear' }));
    expect(boxes[0]).not.toBeChecked();
    expect(screen.queryByRole('button', { name: /^Compare \d/ })).toBeNull();
  });

  it('opens a shareable report for 3 checked runs via the existing Compare checkboxes', async () => {
    await renderHistory({ history: sceneRuns });
    fireEvent.click(screen.getByRole('button', { name: 'Compare' }));

    const boxes = screen.getAllByRole('checkbox', { name: 'Compare Downtown Cruise' });
    fireEvent.click(boxes[0]);
    fireEvent.click(boxes[1]);
    fireEvent.click(boxes[2]);

    fireEvent.click(screen.getByRole('button', { name: 'Share this comparison' }));

    // The modal renders the generalized multi-run report, not the two-arm
    // numeric Compare table's baseline framing.
    const dialog = within(screen.getByRole('dialog'));
    expect(dialog.getByText('Run comparison')).toBeInTheDocument();
    expect(dialog.getByText('3 runs')).toBeInTheDocument();
  });
});
