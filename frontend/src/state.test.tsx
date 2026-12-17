// @vitest-environment jsdom
/**
 * state.tsx — StoreProvider/useStore wiring. The provider talks to the
 * backend through two module boundaries (`api.getState` via Tauri invoke and
 * the `telemetry` listen stream); both are stubbed here so the store logic
 * (bootstrap seeding, tab/spark navigation, toast lifecycle) is testable in
 * jsdom without a Tauri runtime. The AppState fixture is typed against the
 * real wire interface, like test-vectors/wire.test.ts.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import type { AppState, Hitch, Snapshot } from './lib/api';
import { StoreProvider, useStore } from './state';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: { getState: vi.fn() },
  listenMock: vi.fn(),
}));

vi.mock('./lib/api', () => ({ api: apiMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));

function makeSnapshot(frame_ms: number): Snapshot {
  return {
    t_ms: 0,
    fps: 1000 / frame_ms,
    frame_ms,
    cpu_process_percent: 25,
    cpu_system_percent: 10,
    ram_process_mb: 4096,
    ram_system_used_mb: 16384,
    vram_used_mb: 6144,
  };
}

function makeHitch(t_ms: number, frame_ms: number): Hitch {
  return { t_ms, frame_ms, over_baseline_ms: frame_ms - 16.6 };
}

/** Minimal-but-complete AppState; tsc fails if a wire field is missing. */
function makeAppState(overrides: Partial<AppState> = {}): AppState {
  return {
    config: {
      runner: null,
      vodka_root: null,
      larp_more_better_root: null,
      larp_root: null,
      vicehook_plugin_dir: null,
      kerosene_addon_dir: null,
      target_exe: '',
      settings_ini_override: null,
      presentmon_exe: null,
      presentmon_template: '',
      hitch_floor_ms: 2,
      hitch_multiplier: 2,
      benchmark_duration_s: 30,
      pre_roll_s: 2,
      checkpoint_settle_s: 0,
      vram_adapter_index: 0,
      recording_hotkey: null,
      output_dir: '',
      scenes_dir: '',
      reference_scenes_dir: '',
      loop_scene_to_fill_duration: false,
      mid_recording_idle_trim_s: 0,
      hud: { corner: 'BottomRight', opacity: 0.8, scale: 1, tiles: [] },
      onboarding_dismissed: false,
    },
    hardware: {
      cpu_name: 'Test CPU',
      logical_cores: 8,
      physical_cores: 8,
      ram_total_mb: 32768,
      os: 'Windows 11',
      gpu_name: 'Test GPU',
      gpu_vram_total_mb: 8192,
      tool_version: '0.3.1',
    },
    runner: { pick: null, auto: null, options: [] },
    scenes: [],
    selected_scene: null,
    recording_name: '',
    pending: null,
    selected_template: null,
    templates: [],
    history: [],
    ab_tests: [],
    active_ab: null,
    settings: { path: null, values: {}, pending: {}, registry: [], launch_only: [] },
    onboarding: null,
    suite: { active: false, remaining: 0, total: 0, current_scene: null },
    checkpoint_pending: false,
    auto_apply: null,
    checkpoint_settle_remaining_s: null,
    run: null,
    run_tail: { samples: [], hitches: [] },
    recording: { active: false, elapsed_s: 0, event_count: 0 },
    playing: false,
    attached: false,
    frame_source: null,
    frame_time_column_missing: false,
    hotkey_label: null,
    listener_error: null,
    hud_enabled: false,
    plugin_overlay_on: false,
    build_label: '',
    driver_label: '',
    message: null,
    ...overrides,
  };
}

/** Reads the store and exposes the pieces under test as testids. */
function Probe() {
  const store = useStore();
  return (
    <div>
      <span data-testid="tab">{store.tab}</span>
      <span data-testid="mode">{store.sparkMode}</span>
      <span data-testid="ready">{String(store.ready)}</span>
      <span data-testid="error">{store.bootstrapError ?? ''}</span>
      <span data-testid="samples">{store.samples.length}</span>
      <span data-testid="hitches">{store.hitches.length}</span>
      <span data-testid="detected">{String(store.detected)}</span>
      <span data-testid="layer">{store.layerName}</span>
      <button type="button" onClick={() => store.setTab('history')}>
        go-history
      </button>
      <button type="button" onClick={() => store.setSparkMode('flow')}>
        go-flow
      </button>
      <button type="button" onClick={() => store.pushToast('Saved.', 'Info')}>
        toast
      </button>
      <button type="button" onClick={() => store.dismissToast(store.toasts[0]?.id ?? -1)}>
        dismiss
      </button>
      {store.toasts.map(t => (
        <div key={t.id} data-testid="toast" className={t.out ? 'out' : ''}>
          {t.text}
        </div>
      ))}
    </div>
  );
}

function renderProvider() {
  return render(
    <StoreProvider>
      <Probe />
    </StoreProvider>,
  );
}

/** Flush the bootstrap promise chain (microtasks only — safe under fake timers). */
async function flushBootstrap() {
  await act(async () => {
    await Promise.resolve();
  });
}

beforeEach(() => {
  // state.tsx chains `.then()` onto both calls, so the mocks must return
  // promises: getState → AppState, listen → an unlisten function.
  apiMock.getState.mockReset();
  apiMock.getState.mockResolvedValue(makeAppState());
  listenMock.mockReset();
  listenMock.mockResolvedValue(() => {});
});

describe('useStore', () => {
  it('throws outside a StoreProvider', () => {
    expect(() => render(<Probe />)).toThrow('useStore must be used inside <StoreProvider>');
  });
});

describe('StoreProvider bootstrap', () => {
  it('seeds the buffers and live fields from get_state', async () => {
    apiMock.getState.mockResolvedValue(
      makeAppState({
        run_tail: { samples: [makeSnapshot(16.6), makeSnapshot(17.2)], hitches: [makeHitch(0, 40)] },
        settings: { path: 'C:/layers/settings.ini', values: {}, pending: {}, registry: [], launch_only: [] },
        runner: {
          pick: null,
          auto: 'vodka',
          options: [{ id: 'vodka', display_name: 'VODKA', blurb: '' }],
        },
      }),
    );
    renderProvider();
    await flushBootstrap();
    expect(screen.getByTestId('ready')).toHaveTextContent('true');
    expect(screen.getByTestId('samples')).toHaveTextContent('2');
    expect(screen.getByTestId('hitches')).toHaveTextContent('1');
    expect(screen.getByTestId('detected')).toHaveTextContent('true');
    expect(screen.getByTestId('layer')).toHaveTextContent('VODKA');
  });

  it('surfaces a bootstrap error when the first fetch fails', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.getState.mockRejectedValue(new Error('no backend'));
    renderProvider();
    await flushBootstrap();
    expect(screen.getByTestId('ready')).toHaveTextContent('false');
    expect(screen.getByTestId('error')).toHaveTextContent('no backend');
    errorSpy.mockRestore();
  });
});

describe('StoreProvider navigation', () => {
  it('defaults to the dashboard tab and bars mode, then updates on demand', async () => {
    renderProvider();
    await flushBootstrap();
    expect(screen.getByTestId('tab')).toHaveTextContent('dashboard');
    expect(screen.getByTestId('mode')).toHaveTextContent('bars');
    fireEvent.click(screen.getByText('go-history'));
    expect(screen.getByTestId('tab')).toHaveTextContent('history');
    fireEvent.click(screen.getByText('go-flow'));
    expect(screen.getByTestId('mode')).toHaveTextContent('flow');
  });
});

describe('StoreProvider toasts', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('auto-dismisses after 3300 ms plus the 200 ms slide-out', async () => {
    renderProvider();
    await flushBootstrap();
    fireEvent.click(screen.getByText('toast'));
    expect(screen.getByTestId('toast')).toHaveTextContent('Saved.');
    expect(screen.getByTestId('toast')).not.toHaveClass('out');
    act(() => {
      vi.advanceTimersByTime(3300);
    });
    expect(screen.getByTestId('toast')).toHaveClass('out');
    act(() => {
      vi.advanceTimersByTime(200);
    });
    expect(screen.queryByTestId('toast')).toBeNull();
  });

  it('dismissToast marks the toast out and removes it after the slide-out', async () => {
    renderProvider();
    await flushBootstrap();
    fireEvent.click(screen.getByText('toast'));
    fireEvent.click(screen.getByText('dismiss'));
    expect(screen.getByTestId('toast')).toHaveClass('out');
    act(() => {
      vi.advanceTimersByTime(200);
    });
    expect(screen.queryByTestId('toast')).toBeNull();
  });
});