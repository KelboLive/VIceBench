// @vitest-environment jsdom
/**
 * state.tsx — StoreProvider/useStore wiring. The provider talks to the
 * backend through module boundaries (`api.getState` via Tauri invoke, the
 * `telemetry` listen stream, and the `hud-toggle` listen stream); all are
 * stubbed here so the store logic (bootstrap seeding, tab/spark navigation,
 * toast lifecycle, hotkey-driven HUD toggling) is testable in jsdom without
 * a Tauri runtime. The AppState fixture is the shared one from
 * test-fixtures.ts, typed against the real wire interface.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import type { Hitch, Snapshot, Telemetry } from './lib/api';
import { StoreProvider, useLive, useStore } from './state';
import {
  makeAppState,
  makeDriftVerdict,
  makeRunRecord,
  makeRunStatus,
  makeTelemetry,
  makeWatch,
} from './test-fixtures';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: { getState: vi.fn(), toggleHud: vi.fn(), undoCamWaypoint: vi.fn(), adjustLastCamWaypointLeg: vi.fn() },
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
    vram_budget_mb: 8192,
    vram_valid: true,
    gpu: { util_percent: null, power_watts: null, core_clock_mhz: null, mem_clock_mhz: null, temp_c: null },
  };
}

function makeHitch(t_ms: number, frame_ms: number): Hitch {
  return { t_ms, frame_ms, over_baseline_ms: frame_ms - 16.6 };
}

/** Reads the store and exposes the pieces under test as testids. The rolling
 * buffers live in the live context (telemetry-driven), so they're read
 * through `useLive` — the same split the real consumers use. */
function Probe() {
  const store = useStore();
  const live = useLive();
  return (
    <div>
      <span data-testid="tab">{store.tab}</span>
      <span data-testid="mode">{store.sparkMode}</span>
      <span data-testid="ready">{String(store.ready)}</span>
      <span data-testid="error">{store.bootstrapError ?? ''}</span>
      <span data-testid="samples">{live.samples.length}</span>
      <span data-testid="hitches">{live.hitches.length}</span>
      <span data-testid="detected">{String(store.detected)}</span>
      <span data-testid="layer">{store.layerName}</span>
      <span data-testid="focus">
        {store.focus === null ? '' : `${store.focus.card}|${store.focus.row ?? ''}|${store.focus.nonce}`}
      </span>
      <button type="button" onClick={() => store.focusAppSettings('paths', 'vodka')}>
        focus-paths
      </button>
      <button type="button" onClick={() => store.focusAppSettings('runner')}>
        focus-runner
      </button>
      <button type="button" onClick={() => store.clearFocus()}>clear-focus</button>
      <button type="button" onClick={() => store.setTab('history')}>
        go-history
      </button>
      <button type="button" onClick={() => store.setSparkMode('flow')}>
        go-flow
      </button>
      <button type="button" onClick={() => store.pushToast('Saved.', 'Info')}>
        toast
      </button>
      {/* A stale command response landing after a newer refresh — drives the
          applyState re-arm tests (pending back to null). */}
      <button type="button" onClick={() => store.applyState(makeAppState({ pending: null }))}>
        apply-stale
      </button>
      <button type="button" onClick={() => store.dismissToast(store.toasts[0]?.id ?? -1)}>
        dismiss
      </button>
      {store.toasts.map(t => (
        <div key={t.id} data-testid="toast" className={t.out ? 'out' : ''}>
          {t.text}
          {t.action && (
            <button type="button" onClick={t.action.onClick}>
              {t.action.label}
            </button>
          )}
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
  apiMock.toggleHud.mockReset();
  apiMock.toggleHud.mockResolvedValue(makeAppState());
  apiMock.undoCamWaypoint.mockReset();
  apiMock.undoCamWaypoint.mockResolvedValue(makeAppState());
  apiMock.adjustLastCamWaypointLeg.mockReset();
  apiMock.adjustLastCamWaypointLeg.mockResolvedValue(makeAppState());
  listenMock.mockReset();
  listenMock.mockResolvedValue(() => {});
});

/** The registered handler for one listen stream, by event name. The telemetry
 * handler receives an event payload; the hud-toggle handler takes none — the
 * optional param covers both. */
function listenerFor(event: string) {
  const call = listenMock.mock.calls.find(([name]) => name === event);
  if (!call) throw new Error(`no listener registered for ${event}`);
  return call[1] as (ev?: { payload: Telemetry }) => void;
}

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
        settings: { path: 'C:/layers/settings.ini', values: {}, pending: {}, registry: [], launch_only: [], has_registry: true },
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

describe('StoreProvider telemetry stream', () => {
  it('appends a fresh run\'s new samples and hitches to the rolling buffers', async () => {
    // Bootstrap carries no run and an empty tail, so the buffers start empty.
    renderProvider();
    await flushBootstrap();
    expect(screen.getByTestId('samples')).toHaveTextContent('0');
    // A fresh run (run null -> some) plus a batch carrying one sample and one
    // hitch: the listener appends both to the capped buffers.
    await act(async () => {
      listenerFor('telemetry')({
        payload: makeTelemetry({
          run: makeRunStatus({ sample_count: 1 }),
          new_samples: [makeSnapshot(16.6)],
          new_hitches: [makeHitch(0, 40)],
        }),
      });
    });
    expect(screen.getByTestId('samples')).toHaveTextContent('1');
    expect(screen.getByTestId('hitches')).toHaveTextContent('1');
  });

  it('a restart clears the buffers before appending the new run\'s samples', async () => {
    // Bootstrap already has a run with a two-sample tail seeded into the
    // buffers.
    apiMock.getState.mockResolvedValue(
      makeAppState({
        run: makeRunStatus({ sample_count: 5 }),
        run_tail: { samples: [makeSnapshot(16.6), makeSnapshot(16.7)], hitches: [] },
      }),
    );
    renderProvider();
    await flushBootstrap();
    expect(screen.getByTestId('samples')).toHaveTextContent('2');
    // A restart (sample_count regressed 5 -> 0) clears the old run's samples,
    // then the batch's single sample lands — old data must not bleed through.
    await act(async () => {
      listenerFor('telemetry')({
        payload: makeTelemetry({
          run: makeRunStatus({ sample_count: 0 }),
          new_samples: [makeSnapshot(17)],
        }),
      });
    });
    expect(screen.getByTestId('samples')).toHaveTextContent('1');
  });

  it('a finished run keeps its data on screen (no clear)', async () => {
    apiMock.getState.mockResolvedValue(
      makeAppState({
        run: makeRunStatus({ sample_count: 3 }),
        run_tail: { samples: [makeSnapshot(16.6), makeSnapshot(16.7)], hitches: [] },
      }),
    );
    renderProvider();
    await flushBootstrap();
    // The run finishes (run some -> null): the buffers are NOT cleared, so the
    // graph and stat tiles keep the last run's data until the next run starts.
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ run: null }) });
    });
    expect(screen.getByTestId('samples')).toHaveTextContent('2');
  });
});

describe('StoreProvider refresh latches', () => {
  /** A PendingSummary with the full wire shape (scene_state nullable). */
  const pendingFixture = {
    duration_s: 30,
    event_count: 0,
    category: 'benchmark',
    requires_mods: [],
    starting_checkpoint: '',
    scene_state: null,
    waypoint_count: 0,
    cam_waypoint_count: 0,
    last_cam_waypoint_leg_ms: null,
    cam_waypoints: [],
    waypoints: [],
  };

  it('retries a failed pending refresh on the next telemetry batch', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    renderProvider();
    await flushBootstrap();
    const before = apiMock.getState.mock.calls.length;
    // The hotkey-created pending reaches telemetry; the refresh fails.
    apiMock.getState.mockRejectedValueOnce(new Error('hiccup'));
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ pending: pendingFixture }) });
    });
    expect(apiMock.getState.mock.calls.length).toBe(before + 1);
    // The latch is owned by applyState, so a failed refresh leaves it unset —
    // the next batch retries instead of missing the pending card forever.
    apiMock.getState.mockResolvedValue(makeAppState({ pending: pendingFixture }));
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ pending: pendingFixture }) });
    });
    expect(apiMock.getState.mock.calls.length).toBe(before + 2);
    errorSpy.mockRestore();
  });

  it('does not re-refresh while the applied snapshot already carries the pending', async () => {
    renderProvider();
    await flushBootstrap();
    apiMock.getState.mockResolvedValue(makeAppState({ pending: pendingFixture }));
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ pending: pendingFixture }) });
    });
    // Bootstrap + the one pending refresh.
    expect(apiMock.getState.mock.calls.length).toBe(2);
    // Further batches with the same pending don't re-fire — the applied
    // snapshot carries it, so the latch is set.
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ pending: pendingFixture }) });
    });
    expect(apiMock.getState.mock.calls.length).toBe(2);
  });

  it('re-arms the pending refresh when a stale command snapshot re-nulls it', async () => {
    renderProvider();
    await flushBootstrap();
    apiMock.getState.mockResolvedValue(makeAppState({ pending: pendingFixture }));
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ pending: pendingFixture }) });
    });
    // A stale command response lands after the successful refresh — its
    // snapshot still says pending: null, clobbering the live pending.
    await act(async () => {
      fireEvent.click(screen.getByText('apply-stale'));
    });
    const before = apiMock.getState.mock.calls.length;
    // The next batch sees the pending again with the latch unset → refresh
    // fires and the fresh snapshot lands (the clobber self-heals).
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ pending: pendingFixture }) });
    });
    expect(apiMock.getState.mock.calls.length).toBe(before + 1);
  });

  it('retries a failed finished-run refresh on the next batch', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    renderProvider();
    await flushBootstrap();
    const before = apiMock.getState.mock.calls.length;
    apiMock.getState.mockRejectedValueOnce(new Error('hiccup'));
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ finished_run_id: 'run-1' }) });
    });
    expect(apiMock.getState.mock.calls.length).toBe(before + 1);
    // The failed refresh re-armed the latch — the next batch retries instead
    // of leaving History stale until the next finished run.
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ finished_run_id: 'run-1' }) });
    });
    expect(apiMock.getState.mock.calls.length).toBe(before + 2);
    errorSpy.mockRestore();
  });

  it('handles a finished run exactly once when the refresh succeeds', async () => {
    renderProvider();
    await flushBootstrap();
    const before = apiMock.getState.mock.calls.length;
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ finished_run_id: 'run-1' }) });
    });
    expect(apiMock.getState.mock.calls.length).toBe(before + 1);
    // The backend re-sends the same finished_run_id every batch while no run
    // is active — the latch suppresses the re-fire.
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ finished_run_id: 'run-1' }) });
    });
    expect(apiMock.getState.mock.calls.length).toBe(before + 1);
  });
});

describe('StoreProvider proactive Watch drift toast', () => {
  /** A finished run of a Watched scene, with the post-refresh snapshot's
   *  drift verdict controlled by the test. */
  function stateFor(call: 'LikelyReal' | 'WithinNoise' | null, opts?: { watched?: boolean }) {
    const watched = opts?.watched ?? true;
    const run = makeRunRecord({ id: 'run-2', scene_name: 'Downtown Drive', scene_macro_hash: 'hash-1' });
    const watches = watched ? [makeWatch({ id: 'watch-1', scene_name: 'Downtown Drive', scene_macro_hash: 'hash-1' })] : [];
    const drift =
      call === null
        ? []
        : [
            makeDriftVerdict({
              watch_id: 'watch-1',
              call,
              summary:
                call === 'LikelyReal'
                  ? 'avg-FPS dropped 12.0% vs the baseline — beyond the run-to-run noise band, likely a real regression.'
                  : 'avg-FPS held within the run-to-run noise band of the baseline (+0.0% vs baseline).',
            }),
          ];
    return makeAppState({ history: [run], watches, drift });
  }

  it('an unwatched run just says how it went', async () => {
    renderProvider();
    await flushBootstrap();
    apiMock.getState.mockResolvedValue(stateFor('LikelyReal', { watched: false }));
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ finished_run_id: 'run-2' }) });
    });
    const toasts = screen.getAllByTestId('toast');
    expect(toasts).toHaveLength(1);
    expect(toasts[0]).toHaveTextContent(/^Downtown Drive: \d+ fps\./);
    fireEvent.click(screen.getByText('See it'));
    expect(screen.getByTestId('tab')).toHaveTextContent('history');
  });

  it('a watched run within the noise band just says how it went', async () => {
    renderProvider();
    await flushBootstrap();
    apiMock.getState.mockResolvedValue(stateFor('WithinNoise'));
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ finished_run_id: 'run-2' }) });
    });
    const toasts = screen.getAllByTestId('toast');
    expect(toasts).toHaveLength(1);
    expect(toasts[0]).toHaveTextContent(/^Downtown Drive: \d+ fps\./);
    fireEvent.click(screen.getByText('See it'));
    expect(screen.getByTestId('tab')).toHaveTextContent('history');
  });

  it('a watched run outside the noise band produces exactly one toast naming the scene and direction', async () => {
    renderProvider();
    await flushBootstrap();
    apiMock.getState.mockResolvedValue(stateFor('LikelyReal'));
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ finished_run_id: 'run-2' }) });
    });
    const toasts = screen.getAllByTestId('toast');
    expect(toasts).toHaveLength(1);
    expect(toasts[0]).toHaveTextContent('Downtown Drive');
    expect(toasts[0]).toHaveTextContent('dropped');
  });

  it('fires the same way regardless of which tab is active', async () => {
    renderProvider();
    await flushBootstrap();
    // The store never mounts History (default tab is 'dashboard') — the
    // check must not depend on the Watch card being rendered.
    expect(screen.getByTestId('tab')).toHaveTextContent('dashboard');
    apiMock.getState.mockResolvedValue(stateFor('LikelyReal'));
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ finished_run_id: 'run-2' }) });
    });
    expect(screen.getAllByTestId('toast')).toHaveLength(1);
  });

  it('the toast action jumps to the History tab', async () => {
    renderProvider();
    await flushBootstrap();
    apiMock.getState.mockResolvedValue(stateFor('LikelyReal'));
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ finished_run_id: 'run-2' }) });
    });
    fireEvent.click(screen.getByText('View'));
    expect(screen.getByTestId('tab')).toHaveTextContent('history');
  });
});

describe('StoreProvider error-log toast', () => {
  it('a bootstrap count with no telemetry increase produces no toast', async () => {
    apiMock.getState.mockResolvedValue(makeAppState({ error_log_count: 3 }));
    renderProvider();
    await flushBootstrap();
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ error_log_count: 3 }) });
    });
    expect(screen.queryAllByTestId('toast')).toHaveLength(0);
  });

  it('toasts the delta once the telemetry count rises above the bootstrap count', async () => {
    apiMock.getState.mockResolvedValue(makeAppState({ error_log_count: 3 }));
    renderProvider();
    await flushBootstrap();
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ error_log_count: 5 }) });
    });
    const toasts = screen.getAllByTestId('toast');
    expect(toasts).toHaveLength(1);
    expect(toasts[0]).toHaveTextContent('2 new errors logged');
  });

  it('singularizes the count for exactly one new entry', async () => {
    apiMock.getState.mockResolvedValue(makeAppState({ error_log_count: 3 }));
    renderProvider();
    await flushBootstrap();
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ error_log_count: 4 }) });
    });
    expect(screen.getAllByTestId('toast')[0]).toHaveTextContent('1 new error logged');
  });

  it('does not re-toast the same count on a later idle batch', async () => {
    apiMock.getState.mockResolvedValue(makeAppState({ error_log_count: 3 }));
    renderProvider();
    await flushBootstrap();
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ error_log_count: 5 }) });
    });
    expect(screen.getAllByTestId('toast')).toHaveLength(1);
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ error_log_count: 5 }) });
    });
    expect(screen.getAllByTestId('toast')).toHaveLength(1);
  });

  it('the toast action jumps to App settings (the error-log card)', async () => {
    apiMock.getState.mockResolvedValue(makeAppState({ error_log_count: 0 }));
    renderProvider();
    await flushBootstrap();
    await act(async () => {
      listenerFor('telemetry')({ payload: makeTelemetry({ error_log_count: 1 }) });
    });
    fireEvent.click(screen.getByText('View'));
    expect(screen.getByTestId('tab')).toHaveTextContent('app');
  });
});

describe('StoreProvider navigation', () => {
  it('defaults to the dashboard tab and flow mode, then updates on demand', async () => {
    renderProvider();
    await flushBootstrap();
    expect(screen.getByTestId('tab')).toHaveTextContent('dashboard');
    expect(screen.getByTestId('mode')).toHaveTextContent('flow');
    fireEvent.click(screen.getByText('go-history'));
    expect(screen.getByTestId('tab')).toHaveTextContent('history');
    fireEvent.click(screen.getByText('go-flow'));
    expect(screen.getByTestId('mode')).toHaveTextContent('flow');
  });
});

describe('StoreProvider deep-link focus', () => {
  it('focusAppSettings sets the target (card + row) and jumps to the app tab', async () => {
    renderProvider();
    await flushBootstrap();
    expect(screen.getByTestId('focus').textContent).toBe('');
    fireEvent.click(screen.getByText('focus-paths'));
    expect(screen.getByTestId('tab')).toHaveTextContent('app');
    expect(screen.getByTestId('focus').textContent).toBe('paths|vodka|1');
  });

  it('a row-less target carries a null row', async () => {
    renderProvider();
    await flushBootstrap();
    fireEvent.click(screen.getByText('focus-runner'));
    expect(screen.getByTestId('focus').textContent).toBe('runner||1');
  });

  it('re-jumping to the same target bumps the nonce so the jump re-fires', async () => {
    renderProvider();
    await flushBootstrap();
    fireEvent.click(screen.getByText('focus-paths'));
    fireEvent.click(screen.getByText('focus-paths'));
    expect(screen.getByTestId('focus').textContent).toBe('paths|vodka|2');
  });

  it('clearFocus clears the target', async () => {
    renderProvider();
    await flushBootstrap();
    fireEvent.click(screen.getByText('focus-paths'));
    fireEvent.click(screen.getByText('clear-focus'));
    expect(screen.getByTestId('focus').textContent).toBe('');
    // Clearing the target doesn't move the tab — the jump already happened.
    expect(screen.getByTestId('tab')).toHaveTextContent('app');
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

describe('StoreProvider hud-toggle hotkey', () => {
  it('runs the toggle_hud command when the backend emits hud-toggle', async () => {
    renderProvider();
    await flushBootstrap();
    // The backend drains a swallowed HUD-hotkey press and emits the event;
    // the store runs the same async command the Dashboard button uses.
    await act(async () => {
      listenerFor('hud-toggle')({ payload: null as never });
    });
    expect(apiMock.toggleHud).toHaveBeenCalledTimes(1);
  });

  it('surfaces a toast when the toggle command fails', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.toggleHud.mockRejectedValue(new Error('no window'));
    renderProvider();
    await flushBootstrap();
    await act(async () => {
      listenerFor('hud-toggle')({ payload: null as never });
    });
    expect(screen.getByTestId('toast')).toHaveTextContent('Could not toggle the HUD overlay.');
    errorSpy.mockRestore();
  });
});

describe('StoreProvider undo-cam-waypoint hotkey', () => {
  it('runs the undo_cam_waypoint command when the backend emits undo-cam-waypoint-hotkey', async () => {
    renderProvider();
    await flushBootstrap();
    await act(async () => {
      listenerFor('undo-cam-waypoint-hotkey')({ payload: null as never });
    });
    expect(apiMock.undoCamWaypoint).toHaveBeenCalledTimes(1);
  });

  it('surfaces a toast when the undo command fails', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.undoCamWaypoint.mockRejectedValue(new Error('no window'));
    renderProvider();
    await flushBootstrap();
    await act(async () => {
      listenerFor('undo-cam-waypoint-hotkey')({ payload: null as never });
    });
    expect(screen.getByTestId('toast')).toHaveTextContent('Could not undo the last camera waypoint.');
    errorSpy.mockRestore();
  });
});

describe('StoreProvider cam-waypoint-leg-increase hotkey', () => {
  it('nudges the last leg longer by the state-provided step', async () => {
    renderProvider();
    await flushBootstrap();
    await act(async () => {
      listenerFor('cam-waypoint-leg-increase-hotkey')({ payload: null as never });
    });
    // makeAppState()'s leg_nudge_step_ms fixture value is 250.
    expect(apiMock.adjustLastCamWaypointLeg).toHaveBeenCalledWith(250);
  });

  it('surfaces a toast when the command fails', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.adjustLastCamWaypointLeg.mockRejectedValue(new Error('no pending scene'));
    renderProvider();
    await flushBootstrap();
    await act(async () => {
      listenerFor('cam-waypoint-leg-increase-hotkey')({ payload: null as never });
    });
    expect(screen.getByTestId('toast')).toHaveTextContent('Could not lengthen the last leg.');
    errorSpy.mockRestore();
  });
});

describe('StoreProvider cam-waypoint-leg-decrease hotkey', () => {
  it('nudges the last leg shorter by the state-provided step', async () => {
    renderProvider();
    await flushBootstrap();
    await act(async () => {
      listenerFor('cam-waypoint-leg-decrease-hotkey')({ payload: null as never });
    });
    expect(apiMock.adjustLastCamWaypointLeg).toHaveBeenCalledWith(-250);
  });

  it('surfaces a toast when the command fails', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.adjustLastCamWaypointLeg.mockRejectedValue(new Error('no pending scene'));
    renderProvider();
    await flushBootstrap();
    await act(async () => {
      listenerFor('cam-waypoint-leg-decrease-hotkey')({ payload: null as never });
    });
    expect(screen.getByTestId('toast')).toHaveTextContent('Could not shorten the last leg.');
    errorSpy.mockRestore();
  });
});