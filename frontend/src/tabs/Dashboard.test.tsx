// @vitest-environment jsdom
/**
 * Dashboard — the live benchmark surface. The store is real (StoreProvider)
 * with the api module and the telemetry stream stubbed, like state.test.tsx
 * and RunnerPicker.test.tsx, so the tab is exercised against real store
 * semantics: the metabar readout, the start/stop/checkpoint/suite command
 * wiring, the duration + build-tag commit rules, the hitch severity split,
 * and the error toast when a command fails.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, within } from '@testing-library/react';

import type { AppState, Hitch, SceneRow, Snapshot } from '../lib/api';
import { Toasts } from '../components/Toasts';
import { StoreProvider, useStore } from '../state';
import { makeAppState, makeRunStatus, makeTemplate } from '../test-fixtures';
import { Dashboard } from './Dashboard';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: {
    getState: vi.fn(),
    selectScene: vi.fn(),
    setBenchmarkDuration: vi.fn(),
    setBuildLabel: vi.fn(),
    setDriverLabel: vi.fn(),
    requestStartBenchmark: vi.fn(),
    stopBenchmark: vi.fn(),
    toggleHud: vi.fn(),
    confirmCheckpoint: vi.fn(),
    cancelCheckpoint: vi.fn(),
    cancelSuite: vi.fn(),
    cancelRelaunch: vi.fn(),
    queueReferenceSuite: vi.fn(),
    queueMatrixSuite: vi.fn(),
    queueCustomSuite: vi.fn(),
    queueSettingsSweep: vi.fn(),
    queueWeatherSettingsMatrix: vi.fn(),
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

describe('Dashboard metabar', () => {
  it('shows the selected scene, runner, build and driver', async () => {
    await renderDashboard({
      selected_scene: 0,
      scenes: [makeScene('Downtown Cruise')],
      runner: { pick: null, auto: 'vodka', options: [{ id: 'vodka', display_name: 'VODKA', blurb: '' }] },
      build_label: 'v0.4.0',
      driver_label: 'GeForce 581.29',
      settings: { path: 'C:/layers/settings.ini', values: {}, pending: {}, registry: [], launch_only: [], has_registry: true },
    });
    expect(screen.getByText('Scene: Downtown Cruise')).toBeInTheDocument();
    expect(screen.getByText('VODKA')).toBeInTheDocument();
    expect(screen.getByText('Build v0.4.0')).toBeInTheDocument();
    expect(screen.getByText('Driver GeForce 581.29')).toBeInTheDocument();
    expect(screen.getByText('settings.ini detected')).toBeInTheDocument();
  });

  it('reads "Not Selected" and warns when no layer folder is detected', async () => {
    await renderDashboard();
    expect(screen.getByText('Scene: Not Selected')).toBeInTheDocument();
    expect(screen.getByText('No the game folder')).toBeInTheDocument();
  });

  it('tones the frame-source hero by source kind', async () => {
    const cases: { source: AppState['frame_source']; label: string }[] = [
      { source: 'PresentMon', label: 'PresentMon ready' },
      { source: 'WindowCaption', label: 'Window caption (coarse)' },
      { source: null, label: 'Not attached' },
    ];
    for (const c of cases) {
      const { unmount } = await renderDashboard({ frame_source: c.source });
      expect(screen.getByText(c.label)).toBeInTheDocument();
      unmount();
    }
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

  it('selecting "None (Free Drive)" clears the scene', async () => {
    await renderDashboard({ selected_scene: 0, scenes: [makeScene('Downtown Cruise')] });
    fireEvent.click(screen.getByRole('button', { name: 'Scene to replay' }));
    fireEvent.click(screen.getByRole('option', { name: 'None (Free Drive)' }));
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
    expect(screen.getByText('Vehicle needs Kerosene')).toBeInTheDocument();
    expect(screen.getByText(/no Kerosene addon folder is configured/)).toBeInTheDocument();
    // Soft failure: the scene still runs, only the vehicle step fails — so
    // the warning never replaces or disables the Start button.
    expect(screen.getByRole('button', { name: '▶ Start Benchmark' })).toBeInTheDocument();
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
    fireEvent.click(screen.getByRole('button', { name: '▶ Start Benchmark' }));
    await flush();
    expect(apiMock.requestStartBenchmark).toHaveBeenCalledTimes(1);
    expect(screen.getByRole('button', { name: '■ Stop' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '▶ Start Benchmark' })).toBeNull();
  });

  it('shows the run clock and stops a running benchmark', async () => {
    await renderDashboard({ run: makeRunStatus({ elapsed_s: 12, target_s: 30 }) });
    expect(screen.getByText('00:12 / 00:30')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '■ Stop' }));
    await flush();
    expect(apiMock.stopBenchmark).toHaveBeenCalledTimes(1);
  });

  it('toggles the HUD overlay', async () => {
    await renderDashboard();
    fireEvent.click(screen.getByRole('button', { name: '⧉ HUD Overlay' }));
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
      screen.getByText('This scene expects you to start at: Police station — in position?'),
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
      screen.getByText('Landed at Police station — starting in 3s…'),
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
    expect(screen.getByText(/Reference suite, scene 1 of 3 \(Mayhem Lap\):/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel Suite' }));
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
        'Starting state applied automatically (position, weather, wanted level) — just double-check it landed right.',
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
        'Close LARPCity — ViceBench will relaunch VODKA for "Downtown Cruise" as soon as it exits.',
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

  it('hides the banner Cancel while a suite is active — Cancel Suite owns it', async () => {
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
    expect(screen.getByRole('button', { name: 'Cancel Suite' })).toBeInTheDocument();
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
    expect(
      screen.getByText('Reference suite: scene 1 of 3 — running Mayhem Lap'),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel Suite' }));
    await flush();
    expect(apiMock.cancelSuite).toHaveBeenCalledTimes(1);
  });

  it('offers to queue the suite while idle', async () => {
    await renderDashboard({ suite: { active: false, remaining: 0, total: 3, current_scene: null, suite_kind_label: null } });
    fireEvent.click(screen.getByRole('button', { name: 'Run Full Reference Suite (3 scenes)' }));
    await flush();
    expect(apiMock.queueReferenceSuite).toHaveBeenCalledTimes(1);
  });

  it('queues a run matrix of the selected scene while idle', async () => {
    await renderDashboard({
      suite: { active: false, remaining: 0, total: 3, current_scene: null, suite_kind_label: null },
      selected_scene: 0,
      scenes: [makeScene('Downtown Cruise')],
    });
    fireEvent.click(screen.getByRole('button', { name: 'Run Matrix' }));
    await flush();
    // The matrix replays the SELECTED scene across the default weather set ×
    // repetitions; the backend applies each pass's weather through the
    // checkpoint path.
    expect(apiMock.queueMatrixSuite).toHaveBeenCalledWith('Downtown Cruise', ['am_clear', 'am_rain'], 2);
  });

  it('hides the matrix button when no scene is selected', async () => {
    // The matrix is per-scene, so it only offers when a scene is selected.
    await renderDashboard({ suite: { active: false, remaining: 0, total: 3, current_scene: null, suite_kind_label: null } });
    expect(screen.queryByRole('button', { name: 'Run Matrix' })).toBeNull();
  });

  it('varies the matrix over the checked weathers and repetition count', async () => {
    await renderDashboard({
      suite: { active: false, remaining: 0, total: 3, current_scene: null, suite_kind_label: null },
      selected_scene: 0,
      scenes: [makeScene('Downtown Cruise')],
    });
    // Swap the default set (clear + rain) for clear + sunny, and ask for 3
    // runs per weather — the queue carries exactly what the picker shows.
    fireEvent.click(screen.getByLabelText('Sunny'));
    fireEvent.click(screen.getByLabelText('Rain'));
    fireEvent.change(screen.getByLabelText('Runs each:'), { target: { value: '3' } });
    fireEvent.click(screen.getByRole('button', { name: 'Run Matrix' }));
    await flush();
    expect(apiMock.queueMatrixSuite).toHaveBeenCalledWith('Downtown Cruise', ['am_clear', 'am_sunny'], 3);
  });

  it('disables Run Matrix when no weather is checked', async () => {
    // The backend refuses an empty matrix — the button says so up front
    // instead of letting the click land on a refusal toast.
    await renderDashboard({
      suite: { active: false, remaining: 0, total: 3, current_scene: null, suite_kind_label: null },
      selected_scene: 0,
      scenes: [makeScene('Downtown Cruise')],
    });
    fireEvent.click(screen.getByLabelText('Clear'));
    fireEvent.click(screen.getByLabelText('Rain'));
    expect(screen.getByRole('button', { name: 'Run Matrix' })).toBeDisabled();
  });

  it('keeps the button enabled when scenes are missing and names them (auto-install path)', async () => {
    // The suite auto-installs the bundled reference pack when a template scene
    // is missing, so the button stays enabled — the backend's queue_reference_suite
    // installs the pack, refreshes the list, and only refuses if a scene is
    // still missing afterwards. The UI mirrors that: enabled button, names what's
    // missing, and the "Record them" jump stays as the fallback.
    await renderDashboard({
      suite: { active: false, remaining: 0, total: 3, current_scene: null, suite_kind_label: null },
      templates: [
        makeTemplate('Fast Highway Driving'),
        makeTemplate('Mayhem'),
        makeTemplate('Crowded City Walkthrough'),
      ],
      // Only one of the three reference scenes is recorded.
      scenes: [makeScene('Mayhem')],
    });
    expect(screen.getByRole('button', { name: 'Run Full Reference Suite (3 scenes)' })).toBeEnabled();
    expect(
      screen.getByText(/Not recorded yet: Fast Highway Driving, Crowded City Walkthrough/),
    ).toBeInTheDocument();
    // The jump goes straight to Scenes to record the missing ones by hand.
    fireEvent.click(screen.getByRole('button', { name: 'Record them' }));
    expect(screen.getByTestId('tab')).toHaveTextContent('scenes');
  });

  it('enables the button once all three reference scenes are recorded', async () => {
    await renderDashboard({
      suite: { active: false, remaining: 0, total: 3, current_scene: null, suite_kind_label: null },
      templates: [
        makeTemplate('Fast Highway Driving'),
        makeTemplate('Mayhem'),
        makeTemplate('Crowded City Walkthrough'),
      ],
      scenes: [
        makeScene('Fast Highway Driving'),
        makeScene('Mayhem'),
        makeScene('Crowded City Walkthrough'),
      ],
    });
    expect(screen.getByRole('button', { name: 'Run Full Reference Suite (3 scenes)' })).toBeEnabled();
    expect(screen.queryByText(/Not recorded yet/)).toBeNull();
  });
});

describe('Dashboard duration + labels', () => {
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

  it('commits the build tag only when it actually changed', async () => {
    await renderDashboard();
    // The build tag lives in the collapsed "Advanced" group — the metabar
    // shows the value in effect, so the field starts out of the daily row.
    // (Collapsed is CSS-only, so the test proves the state via aria-expanded
    // and opens the group before interacting, like Scenes.test.tsx.)
    const head = screen.getByRole('button', { name: 'Advanced — build tag & driver' });
    expect(head).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(head);
    expect(head).toHaveAttribute('aria-expanded', 'true');
    const input = screen.getByPlaceholderText('optional, e.g. v0.4.0');

    // Blur without editing must not rewrite the label.
    fireEvent.focus(input);
    fireEvent.blur(input);
    await flush();
    expect(apiMock.setBuildLabel).not.toHaveBeenCalled();

    fireEvent.change(input, { target: { value: 'v9.9.9' } });
    fireEvent.blur(input);
    await flush();
    expect(apiMock.setBuildLabel).toHaveBeenCalledWith('v9.9.9');
    expect(screen.getByText('✓ saved')).toBeInTheDocument();
  });
});

describe('Dashboard stats', () => {
  it('splits hitches by severity against the median and shows the 1% low', async () => {
    // Median frame time 10 ms, multiplier 2 → minor > 20 ms, severe > 30 ms.
    await renderDashboard({
      run_tail: {
        samples: [makeSample(60, 10), makeSample(30, 10), makeSample(45, 12)],
        hitches: [makeHitch(100, 25), makeHitch(200, 40)],
      },
    });
    expect(screen.getByText('2 Flagged This Run')).toBeInTheDocument();
    expect(screen.getByText('1 Minor')).toBeInTheDocument();
    expect(screen.getByText('1 Severe')).toBeInTheDocument();
    expect(screen.getByText('worst 40.0 ms')).toBeInTheDocument();
    expect(screen.getByText('last 3 samples · ms')).toBeInTheDocument();
    // 1% low over 3 samples averages the single lowest fps value (30) — it
    // now renders twice (the StatTiles grid and the dashboard hero's
    // secondary-stats row both show it), so assert on the count rather than
    // a single unique match.
    expect(screen.getAllByText('30.0').length).toBeGreaterThanOrEqual(1);
    // 0.1% low over 3 samples: ceil(3 * 0.001) = 1, so it's the same single
    // lowest fps value (30) — the StatTiles grid's "0.1% low (recent)" tile
    // renders it too, so '30.0' shows at least 3 times total (hero 1% low,
    // hero's own 0.1% low falls back to '—' with no run_status here, grid's
    // 1% low tile, grid's 0.1% low tile).
    expect(screen.getByText('0.1% low (recent)')).toBeInTheDocument();
    expect(screen.getAllByText('30.0').length).toBeGreaterThanOrEqual(2);
  });

  it('shows the good pill and empty graph note with no hitches or samples', async () => {
    await renderDashboard();
    expect(screen.getByText('0 Flagged This Run')).toBeInTheDocument();
    expect(screen.getByText('No frame samples yet — start a benchmark to draw the frame-time graph.')).toBeInTheDocument();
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
    expect(screen.queryByRole('button', { name: '▶ Start Benchmark' })).toBeNull();
    await act(async () => {
      resolveGetState(makeAppState());
      await Promise.resolve();
    });
    // Second paint, same component instance: must not throw, and the
    // now-reachable hooks' output renders normally.
    expect(screen.getByRole('button', { name: '▶ Start Benchmark' })).toBeInTheDocument();
  });
});

describe('Dashboard run-queue guard', () => {
  /** Opens the Run Queue disclosure and adds `scene` to the draft once.
   * Scopes the option lookup to the queue's own "Add scene" popover — the
   * run-card's "Scene to replay" dropdown renders the same scene list, and
   * its (always-mounted, CSS-hidden-when-closed) options would otherwise be
   * ambiguous matches for the same name. */
  function addToQueue(scene: string) {
    fireEvent.click(screen.getByRole('button', { name: /Run Queue/ }));
    const addButton = screen.getByRole('button', { name: 'Add scene to run queue' });
    fireEvent.click(addButton);
    const listboxId = addButton.getAttribute('aria-controls');
    const listbox = document.getElementById(listboxId ?? '');
    if (listbox === null) throw new Error('queue "Add scene" listbox not found');
    fireEvent.click(within(listbox).getByRole('option', { name: scene }));
    fireEvent.click(screen.getByRole('button', { name: '+ Add to Queue' }));
  }

  it('starts a normal-sized queue immediately, with no confirmation', async () => {
    await renderDashboard({
      suite: { active: false, remaining: 0, total: 0, current_scene: null, suite_kind_label: null },
      scenes: [makeScene('Downtown Cruise')],
    });
    addToQueue('Downtown Cruise');
    fireEvent.click(screen.getByRole('button', { name: /▶ Start Queue \(1 run\)/ }));
    await flush();
    expect(apiMock.queueCustomSuite).toHaveBeenCalledTimes(1);
    expect(apiMock.queueCustomSuite).toHaveBeenCalledWith(['Downtown Cruise'], [1]);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('confirms before starting a queue above the run-count threshold', async () => {
    await renderDashboard({
      suite: { active: false, remaining: 0, total: 0, current_scene: null, suite_kind_label: null },
      scenes: [makeScene('Downtown Cruise')],
    });
    addToQueue('Downtown Cruise');
    // 20 reps on one entry clears the 15-run threshold on its own.
    fireEvent.change(screen.getByLabelText('Repetitions for Downtown Cruise'), { target: { value: '20' } });
    fireEvent.click(screen.getByRole('button', { name: /▶ Start Queue \(20 runs\)/ }));
    await flush();
    expect(apiMock.queueCustomSuite).not.toHaveBeenCalled();
    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveTextContent('20 runs');

    fireEvent.click(screen.getByRole('button', { name: 'Start Queue' }));
    await flush();
    expect(apiMock.queueCustomSuite).toHaveBeenCalledTimes(1);
    expect(apiMock.queueCustomSuite).toHaveBeenCalledWith(['Downtown Cruise'], [20]);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('cancelling the confirmation starts nothing and keeps the draft', async () => {
    await renderDashboard({
      suite: { active: false, remaining: 0, total: 0, current_scene: null, suite_kind_label: null },
      scenes: [makeScene('Downtown Cruise')],
    });
    addToQueue('Downtown Cruise');
    fireEvent.change(screen.getByLabelText('Repetitions for Downtown Cruise'), { target: { value: '20' } });
    fireEvent.click(screen.getByRole('button', { name: /▶ Start Queue \(20 runs\)/ }));
    await flush();

    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await flush();
    expect(apiMock.queueCustomSuite).not.toHaveBeenCalled();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    // The draft is untouched — the entry (and its edited rep count) is still there.
    expect(screen.getByLabelText('Repetitions for Downtown Cruise')).toHaveValue(20);
    expect(screen.getByRole('button', { name: /▶ Start Queue \(20 runs\)/ })).toBeInTheDocument();
  });
});

function makeSettingRow(overrides: Partial<import('../lib/api').SettingRow>): import('../lib/api').SettingRow {
  return {
    key: 'display_mode',
    label: 'Window mode',
    about: '',
    page: 'picture',
    choices: [
      { text: 'borderless', value: 1 },
      { text: 'windowed', value: 0 },
    ],
    when: { kind: 'now', reason: null },
    env: null,
    ...overrides,
  };
}

describe('Dashboard settings-sweep builder', () => {
  /** Opens the Settings Sweep disclosure (if not already open) and picks
   * `scene` and `settingKey` in their dropdowns. Mirrors `addToQueue`'s
   * scoped-popover pattern — each Dropdown's own aria-label disambiguates it
   * from the run-card's "Scene to replay" picker, and resolving the listbox
   * via the trigger's own `aria-controls` avoids the ambiguity of several
   * (always-mounted) `role=listbox` popovers on one screen. */
  function openSweepAndPick(scene: string, settingKey: string) {
    if (screen.queryByRole('button', { name: 'Scene to sweep' }) === null) {
      fireEvent.click(screen.getByRole('button', { name: /Settings Sweep/ }));
    }

    const sceneBtn = screen.getByRole('button', { name: 'Scene to sweep' });
    fireEvent.click(sceneBtn);
    const sceneListbox = document.getElementById(sceneBtn.getAttribute('aria-controls') ?? '');
    if (sceneListbox === null) throw new Error('sweep scene listbox not found');
    fireEvent.click(within(sceneListbox).getByRole('option', { name: scene }));

    const settingBtn = screen.getByRole('button', { name: 'Setting to sweep' });
    fireEvent.click(settingBtn);
    const settingListbox = document.getElementById(settingBtn.getAttribute('aria-controls') ?? '');
    if (settingListbox === null) throw new Error('sweep setting listbox not found');
    fireEvent.click(within(settingListbox).getByRole('option', { name: settingKey }));
  }

  /** `openSweepAndPick` plus checking every value in `values`. */
  function buildSweep(scene: string, settingKey: string, values: string[]) {
    openSweepAndPick(scene, settingKey);
    for (const value of values) {
      fireEvent.click(screen.getByRole('checkbox', { name: value }));
    }
  }

  it('offers only Now/Reset settings, never a Start-only one', async () => {
    await renderDashboard({
      scenes: [makeScene('Downtown Cruise')],
      settings: {
        path: null,
        values: {},
        pending: {},
        registry: [
          makeSettingRow({ key: 'display_mode', label: 'Window mode' }),
          makeSettingRow({
            key: 'hdr',
            label: 'HDR10',
            when: { kind: 'start', reason: 'the title queries HDR capability once at startup' },
          }),
        ],
        launch_only: [],
        has_registry: true,
      },
    });
    fireEvent.click(screen.getByRole('button', { name: /Settings Sweep/ }));
    const settingBtn = screen.getByRole('button', { name: 'Setting to sweep' });
    fireEvent.click(settingBtn);
    const listbox = document.getElementById(settingBtn.getAttribute('aria-controls') ?? '');
    if (listbox === null) throw new Error('sweep setting listbox not found');
    expect(within(listbox).getByRole('option', { name: 'Window mode' })).toBeInTheDocument();
    expect(within(listbox).queryByRole('option', { name: 'HDR10' })).not.toBeInTheDocument();
  });

  it('queues a sweep across the checked values once a scene, setting and value are picked', async () => {
    await renderDashboard({
      scenes: [makeScene('Downtown Cruise')],
      settings: {
        path: null,
        values: {},
        pending: {},
        registry: [makeSettingRow({ key: 'display_mode', label: 'Window mode' })],
        launch_only: [],
        has_registry: true,
      },
    });
    buildSweep('Downtown Cruise', 'Window mode', ['windowed', 'borderless']);
    fireEvent.click(screen.getByRole('button', { name: /▶ Start Sweep \(2 runs\)/ }));
    await flush();
    expect(apiMock.queueSettingsSweep).toHaveBeenCalledTimes(1);
    expect(apiMock.queueSettingsSweep).toHaveBeenCalledWith('Downtown Cruise', 'display_mode', [
      'windowed',
      'borderless',
    ]);
  });

  it('keeps Start Sweep disabled until a scene, setting and at least one value are picked', async () => {
    await renderDashboard({
      scenes: [makeScene('Downtown Cruise')],
      settings: {
        path: null,
        values: {},
        pending: {},
        registry: [makeSettingRow({ key: 'display_mode', label: 'Window mode' })],
        launch_only: [],
        has_registry: true,
      },
    });
    fireEvent.click(screen.getByRole('button', { name: /Settings Sweep/ }));
    expect(screen.getByRole('button', { name: /▶ Start Sweep/ })).toBeDisabled();
    openSweepAndPick('Downtown Cruise', 'Window mode');
    expect(screen.getByRole('button', { name: /▶ Start Sweep/ })).toBeDisabled();
    fireEvent.click(screen.getByRole('checkbox', { name: 'windowed' }));
    expect(screen.getByRole('button', { name: /▶ Start Sweep \(1 run\)/ })).not.toBeDisabled();
    expect(apiMock.queueSettingsSweep).not.toHaveBeenCalled();
  });
});

describe('Dashboard weather x settings matrix builder', () => {
  /** Opens the Weather × Settings Matrix disclosure (if not already open)
   * and picks `scene` and `settingKey` in their dropdowns — mirrors
   * `openSweepAndPick`'s scoped-popover pattern, using this builder's own
   * aria-labels ("Scene to matrix" / "Setting to matrix") to disambiguate
   * from the sweep's and the run-card's own dropdowns. */
  function openWxAndPick(scene: string, settingKey: string) {
    if (screen.queryByRole('button', { name: 'Scene to matrix' }) === null) {
      fireEvent.click(screen.getByRole('button', { name: /Weather.*Settings Matrix/ }));
    }

    const sceneBtn = screen.getByRole('button', { name: 'Scene to matrix' });
    fireEvent.click(sceneBtn);
    const sceneListbox = document.getElementById(sceneBtn.getAttribute('aria-controls') ?? '');
    if (sceneListbox === null) throw new Error('matrix scene listbox not found');
    fireEvent.click(within(sceneListbox).getByRole('option', { name: scene }));

    const settingBtn = screen.getByRole('button', { name: 'Setting to matrix' });
    fireEvent.click(settingBtn);
    const settingListbox = document.getElementById(settingBtn.getAttribute('aria-controls') ?? '');
    if (settingListbox === null) throw new Error('matrix setting listbox not found');
    fireEvent.click(within(settingListbox).getByRole('option', { name: settingKey }));
  }

  function settingsRegistry() {
    return {
      path: null,
      values: {},
      pending: {},
      registry: [makeSettingRow({ key: 'display_mode', label: 'Window mode' })],
      launch_only: [],
      has_registry: true,
    };
  }

  it('shows a live run-count preview as weather/value checkboxes are ticked', async () => {
    await renderDashboard({ scenes: [makeScene('Downtown Cruise')], settings: settingsRegistry() });
    openWxAndPick('Downtown Cruise', 'Window mode');
    // Weather defaults to Clear + Rain already checked (mirrors the plain
    // matrix's default); one value and the default repetitions of 2 gives
    // 2 weather x 1 value x 2 reps = 4.
    fireEvent.click(screen.getByRole('checkbox', { name: 'windowed' }));
    expect(screen.getByRole('button', { name: /▶ Start Matrix \(4 runs\)/ })).toBeInTheDocument();
    // Adding a second value doubles it.
    fireEvent.click(screen.getByRole('checkbox', { name: 'borderless' }));
    expect(screen.getByRole('button', { name: /▶ Start Matrix \(8 runs\)/ })).toBeInTheDocument();
  });

  it('keeps Start Matrix disabled until a scene, setting, value and weather are all picked', async () => {
    await renderDashboard({ scenes: [makeScene('Downtown Cruise')], settings: settingsRegistry() });
    fireEvent.click(screen.getByRole('button', { name: /Weather.*Settings Matrix/ }));
    expect(screen.getByRole('button', { name: /▶ Start Matrix/ })).toBeDisabled();
    openWxAndPick('Downtown Cruise', 'Window mode');
    expect(screen.getByRole('button', { name: /▶ Start Matrix/ })).toBeDisabled();
    fireEvent.click(screen.getByRole('checkbox', { name: 'windowed' }));
    expect(screen.getByRole('button', { name: /▶ Start Matrix \(4 runs\)/ })).not.toBeDisabled();
    expect(apiMock.queueWeatherSettingsMatrix).not.toHaveBeenCalled();
  });

  it('queues the scene across weather x value pairs once everything is picked', async () => {
    await renderDashboard({ scenes: [makeScene('Downtown Cruise')], settings: settingsRegistry() });
    openWxAndPick('Downtown Cruise', 'Window mode');
    fireEvent.click(screen.getByRole('checkbox', { name: 'windowed' }));
    fireEvent.click(screen.getByRole('button', { name: /▶ Start Matrix \(4 runs\)/ }));
    await flush();
    expect(apiMock.queueWeatherSettingsMatrix).toHaveBeenCalledTimes(1);
    expect(apiMock.queueWeatherSettingsMatrix).toHaveBeenCalledWith(
      'Downtown Cruise',
      'display_mode',
      ['windowed'],
      ['am_clear', 'am_rain'],
      2,
    );
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('confirms before starting a matrix above the run-count threshold', async () => {
    await renderDashboard({ scenes: [makeScene('Downtown Cruise')], settings: settingsRegistry() });
    openWxAndPick('Downtown Cruise', 'Window mode');
    fireEvent.click(screen.getByRole('checkbox', { name: 'windowed' }));
    fireEvent.click(screen.getByRole('checkbox', { name: 'borderless' }));
    // Push repetitions up so 2 weather x 2 values x N reps clears 15 runs.
    fireEvent.change(screen.getByLabelText('Runs each:'), { target: { value: '5' } });
    fireEvent.click(screen.getByRole('button', { name: /▶ Start Matrix \(20 runs\)/ }));
    await flush();
    expect(apiMock.queueWeatherSettingsMatrix).not.toHaveBeenCalled();
    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveTextContent('20 runs');

    fireEvent.click(screen.getByRole('button', { name: 'Start Matrix' }));
    await flush();
    expect(apiMock.queueWeatherSettingsMatrix).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });
});

describe('Dashboard command failures', () => {
  it('surfaces a failed command as an error toast', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.requestStartBenchmark.mockRejectedValue(new Error('boom'));
    await renderDashboard();
    fireEvent.click(screen.getByRole('button', { name: '▶ Start Benchmark' }));
    await flush();
    expect(screen.getByText('boom')).toBeInTheDocument();
    expect(document.querySelector('.toast.error')).not.toBeNull();
    errorSpy.mockRestore();
  });
});