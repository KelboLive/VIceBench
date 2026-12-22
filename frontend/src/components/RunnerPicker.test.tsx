// @vitest-environment jsdom
/**
 * RunnerPicker — the topbar quick switcher. The store is real (StoreProvider)
 * with the api module stubbed, like state.test.tsx, so the picker's wiring is
 * exercised against real store semantics: the effective-layer label on the
 * trigger, the Auto-detect + registry option list, the set_runner_pick call,
 * the mid-run guard, and the error-toast fallback.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import type { RunnerInfo, RunnerOption } from '../lib/api';
import { StoreProvider, useStore } from '../state';
import { makeAppState } from '../test-fixtures';
import { RunnerPicker } from './RunnerPicker';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: { getState: vi.fn(), setRunnerPick: vi.fn() },
  listenMock: vi.fn(),
}));

vi.mock('../lib/api', () => ({ api: apiMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));

const LAYERS: RunnerOption[] = [
  { id: 'vodka', display_name: 'VODKA', blurb: '' },
  { id: 'larpmorebetter', display_name: 'larp-more-better', blurb: '' },
  { id: 'larpcity', display_name: 'LARPCity', blurb: '' },
];

/** The shared fixture defaults to nothing detected; the picker's default
 * screen is Auto-detect resolving to VODKA, so pin that layer wherever the
 * old local fixture had it baked in as its default. */
const DETECTED_VODKA: RunnerInfo = { pick: null, auto: 'vodka', options: LAYERS };

function renderPicker() {
  render(
    <StoreProvider>
      <RunnerPicker />
      <Probe />
    </StoreProvider>,
  );
}

/** Exposes the toast stack so command errors are observable. */
function Probe() {
  const { toasts } = useStore();
  return <div data-testid="toasts">{toasts.map(t => t.text).join('|')}</div>;
}

/** Flush the bootstrap promise chain (microtasks only — safe under fake timers). */
async function flushBootstrap() {
  await act(async () => {
    await Promise.resolve();
  });
}

beforeEach(() => {
  apiMock.getState.mockReset();
  apiMock.getState.mockResolvedValue(makeAppState({ runner: DETECTED_VODKA }));
  apiMock.setRunnerPick.mockReset();
  listenMock.mockReset();
  listenMock.mockResolvedValue(() => {});
});

describe('RunnerPicker rendering', () => {
  it('shows the layer in effect on the trigger, labelled "Runner"', async () => {
    renderPicker();
    await flushBootstrap();
    // pick is null (Auto-detect) but auto resolved to VODKA — the trigger
    // shows the layer in effect, like the rest of the app.
    const trigger = screen.getByRole('button', { name: 'Runner' });
    expect(trigger).toHaveTextContent('VODKA');
    expect(trigger).toBeEnabled();
  });

  it('falls back to the joke label when no layer is detected', async () => {
    apiMock.getState.mockResolvedValue(makeAppState({ runner: { pick: null, auto: null, options: LAYERS } }));
    renderPicker();
    await flushBootstrap();
    expect(screen.getByRole('button', { name: 'Runner' })).toHaveTextContent('the game');
  });
});

describe('RunnerPicker options', () => {
  it('offers Auto-detect plus every registry layer, checked on the pick', async () => {
    renderPicker();
    await flushBootstrap();
    fireEvent.click(screen.getByRole('button', { name: 'Runner' }));
    expect(screen.getByRole('option', { name: 'Auto-detect' })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByRole('option', { name: 'VODKA' })).toHaveAttribute('aria-selected', 'false');
    expect(screen.getByRole('option', { name: 'larp-more-better' })).toBeInTheDocument();
    expect(screen.getByRole('option', { name: 'LARPCity' })).toBeInTheDocument();
  });

  it('checks the manual pick when one is set', async () => {
    apiMock.getState.mockResolvedValue(
      makeAppState({ runner: { pick: 'larpcity', auto: 'larpcity', options: LAYERS } }),
    );
    renderPicker();
    await flushBootstrap();
    expect(screen.getByRole('button', { name: 'Runner' })).toHaveTextContent('LARPCity');
    fireEvent.click(screen.getByRole('button', { name: 'Runner' }));
    expect(screen.getByRole('option', { name: 'LARPCity' })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByRole('option', { name: 'Auto-detect' })).toHaveAttribute('aria-selected', 'false');
  });
});

describe('RunnerPicker selection', () => {
  it('calls set_runner_pick with the raw token and applies the returned state', async () => {
    apiMock.setRunnerPick.mockResolvedValue(
      makeAppState({ runner: { pick: 'larpmorebetter', auto: 'larpmorebetter', options: LAYERS } }),
    );
    renderPicker();
    await flushBootstrap();
    // The clicks run the command's promise chain; act flushes it so the
    // applied state is on screen before asserting.
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Runner' }));
      fireEvent.click(screen.getByRole('option', { name: 'larp-more-better' }));
    });
    expect(apiMock.setRunnerPick).toHaveBeenCalledWith('larpmorebetter');
    // The trigger reflects the fresh state: the layer in effect is now the pick.
    expect(screen.getByRole('button', { name: 'Runner' })).toHaveTextContent('larp-more-better');
  });

  it('maps Auto-detect to a null pick', async () => {
    apiMock.setRunnerPick.mockResolvedValue(makeAppState({ runner: DETECTED_VODKA }));
    renderPicker();
    await flushBootstrap();
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Runner' }));
      fireEvent.click(screen.getByRole('option', { name: 'Auto-detect' }));
    });
    expect(apiMock.setRunnerPick).toHaveBeenCalledWith(null);
  });

  it('surfaces a command error as a toast', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.setRunnerPick.mockRejectedValue(new Error('no backend'));
    renderPicker();
    await flushBootstrap();
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Runner' }));
      fireEvent.click(screen.getByRole('option', { name: 'VODKA' }));
    });
    expect(screen.getByTestId('toasts')).toHaveTextContent('no backend');
    errorSpy.mockRestore();
  });
});

describe('RunnerPicker mid-run guard', () => {
  it('is inert while a benchmark is running', async () => {
    apiMock.getState.mockResolvedValue(
      makeAppState({
        runner: DETECTED_VODKA,
        run: {
          scene_name: 'Downtown',
          scene_starting_checkpoint: '',
          scene_requires_mods: [],
          low_1pct_fps: 0,
          low_0_1pct_fps: 0,
          elapsed_s: 5,
          target_s: 30,
          progress: 0.16,
          sample_count: 50,
          hitch_count: 0,
        },
      }),
    );
    renderPicker();
    await flushBootstrap();
    expect(screen.getByRole('button', { name: 'Runner' })).toBeDisabled();
  });

  it('is inert while a scene preview is playing', async () => {
    apiMock.getState.mockResolvedValue(makeAppState({ runner: DETECTED_VODKA, playing: true }));
    renderPicker();
    await flushBootstrap();
    expect(screen.getByRole('button', { name: 'Runner' })).toBeDisabled();
  });
});
