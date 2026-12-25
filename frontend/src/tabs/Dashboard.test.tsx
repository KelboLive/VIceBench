// @vitest-environment jsdom
/**
 * Dashboard — the live benchmark surface. The store is real (StoreProvider)
 * with the api module and the telemetry stream stubbed, like state.test.tsx
 * and RunnerPicker.test.tsx, so the tab is exercised against real store
 * semantics: what's shown before and during a run, the start/stop/checkpoint/
 * suite command wiring, the duration's commit rules, and the error toast when a
 * command fails.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import type { AppState, Hitch, SceneRow, Snapshot } from '../lib/api';
import { Toasts } from '../components/Toasts';
import { StoreProvider, useStore } from '../state';
import { makeAppState, makeRunRecord, makeRunStatus } from '../test-fixtures';
import { Dashboard } from './Dashboard';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: {
    getState: vi.fn(),
    selectScene: vi.fn(),
    setBenchmarkDuration: vi.fn(),
    requestStartBenchmark: vi.fn(),
    stopBenchmark: vi.fn(),
    toggleHud: vi.fn(),
    confirmCheckpoint: vi.fn(),
    cancelCheckpoint: vi.fn(),
    cancelSuite: vi.fn(),
    cancelRelaunch: vi.fn(),
  },
  listenMock: vi.fn(),
}));

vi.mock('../lib/api', () => ({ api: apiMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));
// The footer renders DonateLink; stub the opener so no real invoke is attempted.
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn(() => Promise.resolve()) }));

function makeScene(name: string, startingCheckpoint = 'Checkpoint A'): SceneRow {
  return {
    name,
    category: 'test',
    requires_mods: [],
    starting_checkpoint: startingCheckpoint,
    duration_s: 30,
    event_count: 12,
    recorded_at: null,
    content_hash: 'deadbeef',
    scene_state: null,
    creator_settings: null,
    layer: null,
    reference: false,
    waypoint_count: 0,
    waypoints: [],
    cam_waypoint_count: 0,
    on_foot: false,
    needs_heights: false,
    vehicle_needs_kerosene: false,
  };
}

function makeSample(fps: number, frame_ms: number): Snapshot {
  return {
    t_ms: 0,
    fps,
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

/** Flush pending promise chains (bootstrap, command returns) under act. */
async function flush() {
  await act(async () => {
    await Promise.resolve();
  });
}

/** Exposes the store's current tab so tab-jumping wiring is observable. */
function TabProbe() {
  const { tab } = useStore();
  return <div data-testid="tab">{tab}</div>;
}

/** Render the tab inside a real store and flush the bootstrap fetch. */
async function renderDashboard(overrides?: Partial<AppState>) {
  apiMock.getState.mockResolvedValue(makeAppState(overrides));
  const result = render(
    <StoreProvider>
      <Dashboard />
      {/* Mounted alongside the tab so command-failure toasts are observable. */}
      <Toasts />
      <TabProbe />
    </StoreProvider>,
  );
  await flush();
  return result;
}

beforeEach(() => {
  // Every command wrapper resolves to a fresh AppState, like the backend's
  // command surface does; listen resolves to an unlisten function.
  for (const fn of Object.values(apiMock)) fn.mockReset();
  apiMock.getState.mockResolvedValue(makeAppState());
  for (const key of Object.keys(apiMock)) {
    if (key !== 'getState') apiMock[key as keyof typeof apiMock].mockResolvedValue(makeAppState());
  }
  listenMock.mockReset();
  listenMock.mockResolvedValue(() => {});
});

describe('Dashboard before a run', () => {
  it('shows what is next, the PC, and how it went last time', async () => {
    const [last, before] = [
      makeRunRecord({ id: '2', scene_name: 'Downtown Cruise', started_at: new Date().toISOString() }),
      makeRunRecord({ id: '1', scene_name: 'Downtown Cruise' }),
    ];
    last.stats = { ...last.stats, avg_fps: 92, hitch_count: 1 };
    before.stats = { ...before.stats, avg_fps: 88 };
    await renderDashboard({
      selected_scene: 0,
      scenes: [makeScene('Downtown Cruise')],
      history: [makeRunRecord({ id: '3', scene_name: 'Another' }), last, before],
      runner: { pick: null, auto: 'vodka', options: [{ id: 'vodka', display_name: 'VODKA', blurb: '' }] },
      driver_label: 'NVIDIA 581.29',
      frame_source: 'PresentMon',
    });
    expect(screen.getByRole('heading', { name: 'Downtown Cruise' })).toBeInTheDocument();
    expect(screen.getByText('On VODKA')).toBeInTheDocument();
    expect(screen.getByText(/driver 581\.29\. Every frame is timed\./)).toBeInTheDocument();
    expect(screen.getByText('Last time, today').parentElement).toHaveTextContent('92 fps, 5% faster than last time');
    expect(screen.getByText(/1 stutter\./)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'See it' }));
    expect(screen.getByTestId('tab')).toHaveTextContent('history');
  });

  it('is a free drive without a scene, and has no last time', async () => {
    await renderDashboard();
    expect(screen.getByRole('heading', { name: 'Free Drive' })).toBeInTheDocument();
    expect(screen.queryByText(/Last time/)).toBeNull();
  });

  it('links to PresentMon when not every frame is timed', async () => {
    await renderDashboard({ frame_source: 'WindowCaption' });
    fireEvent.click(screen.getByRole('button', { name: 'Install PresentMon' }));
    expect(screen.getByTestId('tab')).toHaveTextContent('app');
  });
});

describe('Dashboard scene selection', () => {
  it('selects a scene through the dropdown', async () => {
    await renderDashboard({ scenes: [makeScene('Downtown Cruise')] });
    fireEvent.click(screen.getByRole('button', { name: 'Scene to replay' }));
    fireEvent.click(screen.getByRole('option', { name: 'Downtown Cruise' }));
    await flush();
    expect(apiMock.selectScene).toHaveBeenCalledWith(0);
  });

  it('selecting "No scene: free drive" clears the scene', async () => {
    await renderDashboard({ selected_scene: 0, scenes: [makeScene('Downtown Cruise')] });
    fireEvent.click(screen.getByRole('button', { name: 'Scene to replay' }));
    fireEvent.click(screen.getByRole('option', { name: 'No scene: free drive' }));
    await flush();
    expect(apiMock.selectScene).toHaveBeenCalledWith(null);
  });
});

describe('Dashboard kerosene warning', () => {
  it('warns when the selected scene needs Kerosene, without blocking Start', async () => {
    await renderDashboard({
      selected_scene: 0,
      scenes: [{ ...makeScene('Mayhem Lap'), vehicle_needs_kerosene: true }],
    });
    expect(screen.getByText('Vehicle needs Kerosene.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Install it' })).toBeInTheDocument();
    // Soft failure: the scene still runs, only the vehicle step fails — so
    // the warning never replaces or disables the Start button.
    expect(screen.getByRole('button', { name: 'Start benchmark' })).toBeInTheDocument();
  });

  it('stays quiet when the scene needs no Kerosene', async () => {
    await renderDashboard({
      selected_scene: 0,
      scenes: [makeScene('Downtown Cruise')],
    });
    expect(screen.queryByText('Vehicle needs Kerosene')).toBeNull();
  });

  it('stays quiet with no scene selected', async () => {
    await renderDashboard();
    expect(screen.queryByText('Vehicle needs Kerosene')).toBeNull();
  });
});

describe('Dashboard run controls', () => {
  it('starts a benchmark and swaps the button to Stop', async () => {
    apiMock.requestStartBenchmark.mockResolvedValue(
      makeAppState({ run: makeRunStatus({ elapsed_s: 5, target_s: 30 }) }),
    );
    await renderDashboard();
    fireEvent.click(screen.getByRole('button', { name: 'Start benchmark' }));
    await flush();
    expect(apiMock.requestStartBenchmark).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('button', { name: 'Stop' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Start benchmark' })).toBeNull();
  });

  it('shows the run clock and stops a running benchmark', async () => {
    await renderDashboard({ run: makeRunStatus({ elapsed_s: 12, target_s: 30 }) });
    expect(screen.getByText('18 seconds left')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Stop' }));
    await flush();
    expect(apiMock.stopBenchmark).toHaveBeenCalledTimes(1);
  });

  it('toggles the HUD overlay', async () => {
    await renderDashboard();
    fireEvent.click(screen.getByRole('checkbox', { name: 'HUD in the game' }));
    await flush();
    expect(apiMock.toggleHud).toHaveBeenCalledTimes(1);
  });
});

describe('Dashboard checkpoint gate', () => {
  it('asks "in position?" and confirms via Yes, Start', async () => {
    await renderDashboard({
      checkpoint_pending: true,
      selected_scene: 0,
      scenes: [makeScene('Downtown Cruise', 'Police station')],
    });
    expect(
      screen.getByText('This scene starts at: Police station. In position?'),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Yes, Start' }));
    await flush();
    expect(apiMock.confirmCheckpoint).toHaveBeenCalledTimes(1);
  });

  it('Cancel backs out of the manual gate', async () => {
    await renderDashboard({ checkpoint_pending: true });
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await flush();
    expect(apiMock.cancelCheckpoint).toHaveBeenCalledTimes(1);
  });

  it('counts down the settle window and only offers Cancel', async () => {
    await renderDashboard({
      checkpoint_pending: true,
      checkpoint_settle_remaining_s: 2.4,
      selected_scene: 0,
      scenes: [makeScene('Downtown Cruise', 'Police station')],
    });
    expect(
      screen.getByText('Starting in 3s…'),
    ).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Yes, Start' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await flush();
    expect(apiMock.cancelCheckpoint).toHaveBeenCalledTimes(1);
  });

  it('cancels the whole suite from the settle countdown when one is running', async () => {
    await renderDashboard({
      checkpoint_pending: true,
      checkpoint_settle_remaining_s: 1.2,
      suite: { active: true, remaining: 2, total: 3, current_scene: 'Mayhem Lap', suite_kind_label: null },
      selected_scene: 0,
      scenes: [makeScene('Mayhem Lap')],
    });
    expect(screen.getByText(/Reference scenes, run 1 of 3 \(Mayhem Lap\):/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel them all' }));
    await flush();
    expect(apiMock.cancelSuite).toHaveBeenCalledTimes(1);
  });

  it('surfaces an auto-apply failure and falls back to the manual gate', async () => {
    await renderDashboard({
      checkpoint_pending: true,
      auto_apply: { applied: false, error: 'plugin missing' },
    });
    expect(
      screen.getByText("Couldn't auto-apply the starting state (plugin missing) — set it up manually."),
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Yes, Start' })).toBeInTheDocument();
  });

  it('notes a successful auto-apply', async () => {
    await renderDashboard({
      checkpoint_pending: true,
      auto_apply: { applied: true, error: null },
    });
    expect(
      screen.getByText(
        'The scene is in place.',
      ),
    ).toBeInTheDocument();
  });
});

describe('Dashboard scene-layer relaunch banner', () => {
  const runnerVodka = {
    pick: null,
    auto: 'vodka' as const,
    options: [{ id: 'vodka' as const, display_name: 'VODKA', blurb: '' }],
  };
  const runnerCityActive = {
    pick: null,
    auto: 'larpcity' as const,
    options: [
      { id: 'vodka' as const, display_name: 'VODKA', blurb: '' },
      { id: 'larpcity' as const, display_name: 'LARPCity', blurb: '' },
    ],
  };

  it('asks to close the running game and names the scene layer to relaunch', async () => {
    // The running game is the layer in effect (LARPCity); the scene pins VODKA.
    await renderDashboard({
      creator_relaunch: 'WaitGameClose',
      selected_scene: 0,
      scenes: [{ ...makeScene('Downtown Cruise'), layer: 'vodka' }],
      runner: runnerCityActive,
    });
    expect(
      screen.getByText(
        'Close LARPCity — VIceBench will relaunch VODKA for "Downtown Cruise" as soon as it exits.',
      ),
    ).toBeInTheDocument();
  });

  it('shows the relaunch notice while the game is being detected', async () => {
    await renderDashboard({
      creator_relaunch: 'WaitAttach',
      selected_scene: 0,
      scenes: [{ ...makeScene('Downtown Cruise'), layer: 'vodka' }],
      runner: runnerVodka,
    });
    expect(
      screen.getByText(
        'Relaunching VODKA for "Downtown Cruise" — the run starts as soon as the game is detected.',
      ),
    ).toBeInTheDocument();
  });

  it('shows cold-start-aware copy when nothing was running to relaunch', async () => {
    await renderDashboard({
      creator_relaunch: 'WaitAttach',
      creator_relaunch_cold_launch: true,
      selected_scene: 0,
      scenes: [{ ...makeScene('Downtown Cruise'), layer: 'vodka' }],
      runner: runnerVodka,
    });
    expect(
      screen.getByText(
        'Launching VODKA for "Downtown Cruise" — the run starts a little after the game is detected, giving it time to finish loading.',
      ),
    ).toBeInTheDocument();
  });

  it('offers Cancel on the banner while a manual relaunch is in flight', async () => {
    // Escape hatch for a relaunch that never attaches: the banner's Cancel
    // calls cancel_relaunch (the backend drops a WaitGameClose record, or
    // suppresses the start and arms the restore for a WaitAttach one).
    await renderDashboard({
      creator_relaunch: 'WaitAttach',
      selected_scene: 0,
      scenes: [{ ...makeScene('Downtown Cruise'), layer: 'vodka' }],
      runner: runnerVodka,
    });
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await flush();
    expect(apiMock.cancelRelaunch).toHaveBeenCalledTimes(1);
    expect(apiMock.cancelSuite).not.toHaveBeenCalled();
  });

  it('hides the banner Cancel while a suite is active — Cancel them all owns it', async () => {
    // A suite-driven relaunch is cancelled through the suite row's Cancel
    // Suite (which handles the relaunch record too), so the banner doesn't
    // offer a second, conflicting escape hatch.
    await renderDashboard({
      creator_relaunch: 'WaitAttach',
      selected_scene: 0,
      scenes: [{ ...makeScene('Downtown Cruise'), layer: 'vodka' }],
      runner: runnerVodka,
      suite: { active: true, remaining: 2, total: 3, current_scene: 'Downtown Cruise', suite_kind_label: null },
    });
    expect(screen.queryByRole('button', { name: 'Cancel' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Cancel them all' })).toBeInTheDocument();
  });

  it('stays away once the run is live', async () => {
    await renderDashboard({
      creator_relaunch: 'Running',
      run: makeRunStatus({ elapsed_s: 5, target_s: 30 }),
    });
    expect(screen.queryByText(/relaunch/i)).toBeNull();
  });

  it('is absent when no relaunch is pending', async () => {
    await renderDashboard();
    expect(screen.queryByText(/relaunch/i)).toBeNull();
  });
});

describe('Dashboard reference suite', () => {
  it('shows the running suite row and cancels it', async () => {
    await renderDashboard({
      suite: { active: true, remaining: 2, total: 3, current_scene: 'Mayhem Lap', suite_kind_label: null },
    });
    expect(screen.getByText('Reference scenes').parentElement).toHaveTextContent(
      'Reference scenes, run 1 of 3: Mayhem Lap',
    );
    fireEvent.click(screen.getByRole('button', { name: 'Cancel them all' }));
    await flush();
    expect(apiMock.cancelSuite).toHaveBeenCalledTimes(1);
  });
});

describe('Dashboard duration', () => {
  it('commits the duration on blur only when edited, clamped to 1..60 min', async () => {
    // 120 s config → the field shows "2" minutes.
    await renderDashboard({ config: { ...makeAppState().config, benchmark_duration_s: 120 } });
    const input = screen.getByDisplayValue('2');

    // Focus + blur without editing must not rewrite the duration.
    fireEvent.focus(input);
    fireEvent.blur(input);
    await flush();
    expect(apiMock.setBenchmarkDuration).not.toHaveBeenCalled();

    // A real edit commits clamped seconds.
    fireEvent.change(input, { target: { value: '3' } });
    fireEvent.blur(input);
    await flush();
    expect(apiMock.setBenchmarkDuration).toHaveBeenLastCalledWith(180);

    // Out-of-range values clamp to the field's bounds.
    fireEvent.change(input, { target: { value: '0' } });
    fireEvent.blur(input);
    await flush();
    expect(apiMock.setBenchmarkDuration).toHaveBeenLastCalledWith(60);

    fireEvent.change(input, { target: { value: '90' } });
    fireEvent.blur(input);
    await flush();
    expect(apiMock.setBenchmarkDuration).toHaveBeenLastCalledWith(3600);

    // An empty field means "no edit yet" — never commits 0/1 minutes.
    fireEvent.change(input, { target: { value: '' } });
    fireEvent.blur(input);
    await flush();
    expect(apiMock.setBenchmarkDuration).toHaveBeenCalledTimes(3);
  });

  it('flashes "✓ saved" when a duration blur-commit lands', async () => {
    // 120 s config → the field shows "2" minutes.
    await renderDashboard({ config: { ...makeAppState().config, benchmark_duration_s: 120 } });
    const input = screen.getByDisplayValue('2');
    fireEvent.change(input, { target: { value: '3' } });
    fireEvent.blur(input);
    await flush();
    expect(apiMock.setBenchmarkDuration).toHaveBeenLastCalledWith(180);
    // The silent background commit is now visible.
    expect(screen.getByText('✓ saved')).toBeInTheDocument();
  });
});

describe('Dashboard error banner', () => {
  it('leads to the plugin the game has not loaded', async () => {
    await renderDashboard({
      playback_error:
        "Couldn't get to the start of the route: the game didn't answer in 45 seconds. It needs the VIceBench plugin. Install it in App settings. If it's installed, restart the game.",
    });
    fireEvent.click(screen.getByRole('button', { name: 'Open the plugins' }));
    expect(screen.getByTestId('tab')).toHaveTextContent('app');
  });
});

describe('Dashboard during a run', () => {
  it('shows the frame rate, what the PC is doing, and what holds it back', async () => {
    const busyGpu = { ...makeSample(45, 12), gpu: { ...makeSample(45, 12).gpu, util_percent: 99 } };
    await renderDashboard({
      run: makeRunStatus({ elapsed_s: 5, target_s: 30, hitch_count: 2, low_1pct_fps: 31.2 }),
      run_tail: { samples: Array.from({ length: 60 }, (_, i) => ({ ...busyGpu, t_ms: i * 100 })), hitches: [makeHitch(100, 25), makeHitch(200, 40)] },
    });
    expect(screen.getByText('45.0')).toBeInTheDocument();
    expect(screen.getByText('31.2')).toBeInTheDocument();
    expect(screen.getByText('Stutters').closest('.tile')).toHaveTextContent('2');
    expect(screen.getByText('Graphics card').closest('.tile')).toHaveTextContent('99%');
    expect(screen.getByText('Video memory').closest('.tile')).toHaveTextContent('6.0of 8 GB');
    expect(screen.getByText('The graphics card is the limit right now.')).toBeInTheDocument();
    // What's next can wait.
    expect(screen.queryByText('Next benchmark')).toBeNull();
  });

  it('leaves out what it cannot read', async () => {
    await renderDashboard({ run: makeRunStatus({ elapsed_s: 0, target_s: 30 }) });
    expect(screen.getByText('Getting ready')).toBeInTheDocument();
    expect(screen.queryByText('Graphics card')).toBeNull();
    expect(screen.queryByText('Video memory')).toBeNull();
  });
});

describe('Dashboard hook ordering across the bootstrap transition', () => {
  it('renders through state null → loaded without a hook-count mismatch', async () => {
    // `state` starts null (the bootstrap fetch hasn't resolved yet) and this
    // component's derived series/stats are memoized with useMemo — if the
    // `state === null` early return sat ABOVE those useMemo calls, the first
    // paint would call fewer hooks than the second paint (once state
    // resolves), which React treats as a hook-count mismatch and throws.
    let resolveGetState!: (s: AppState) => void;
    apiMock.getState.mockReturnValue(
      new Promise<AppState>(resolve => {
        resolveGetState = resolve;
      }),
    );
    render(
      <StoreProvider>
        <Dashboard />
        <Toasts />
      </StoreProvider>,
    );
    // First paint: still loading — every tab renders null while `state` is null.
    expect(screen.queryByRole('button', { name: 'Start benchmark' })).toBeNull();
    await act(async () => {
      resolveGetState(makeAppState());
      await Promise.resolve();
    });
    // Second paint, same component instance: must not throw, and the
    // now-reachable hooks' output renders normally.
    expect(screen.getByRole('button', { name: 'Start benchmark' })).toBeInTheDocument();
  });
});

describe('Dashboard command failures', () => {
  it('surfaces a failed command as an error toast', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.requestStartBenchmark.mockRejectedValue(new Error('boom'));
    await renderDashboard();
    fireEvent.click(screen.getByRole('button', { name: 'Start benchmark' }));
    await flush();
    expect(screen.getByText('boom')).toBeInTheDocument();
    expect(document.querySelector('.toast.error')).not.toBeNull();
    errorSpy.mockRestore();
  });
});