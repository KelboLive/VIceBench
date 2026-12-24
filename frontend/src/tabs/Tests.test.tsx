// @vitest-environment jsdom
/**
 * The Tests tab: asking a question, starting what VIceBench does by itself, and the
 * form for what the person changes. The store is real (StoreProvider) with
 * the api module and the telemetry stream stubbed, like the other tab tests,
 * exercising the form-reset-on-success rule: a successful create clears the
 * draft back to its defaults, a failed one leaves the user's edits in place.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import type { AppState, SceneRow } from '../lib/api';
import { Toasts } from '../components/Toasts';
import { StoreProvider } from '../state';
import { makeAppState } from '../test-fixtures';
import { Tests } from './Tests';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: {
    getState: vi.fn(),
    createAbTest: vi.fn(),
    startTest: vi.fn(),
    continueTest: vi.fn(),
    queueCustomSuite: vi.fn(),
    queueReferenceSuite: vi.fn(),
  },
  listenMock: vi.fn(),
}));

vi.mock('../lib/api', () => ({ api: apiMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));

function makeScene(name: string): SceneRow {
  return {
    name,
    category: 'test',
    requires_mods: [],
    starting_checkpoint: 'Checkpoint A',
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

/** Flush pending promise chains (bootstrap, command returns) under act. */
async function flush() {
  await act(async () => {
    await Promise.resolve();
  });
}

async function renderTests(overrides?: Partial<AppState>) {
  apiMock.getState.mockResolvedValue(
    makeAppState({ scenes: [makeScene('Downtown Cruise')], ...overrides }),
  );
  const result = render(
    <StoreProvider>
      <Tests />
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
});

describe('a test VIceBench does by itself', () => {
  const start = () => screen.getByRole('button', { name: 'Start the test' });
  const press = (name: string | RegExp) => fireEvent.click(screen.getByRole('button', { name }));
  const base = makeAppState();
  const more: Partial<AppState> = {
    scenes: [{ ...makeScene('Downtown Cruise'), scene_state: {} as SceneRow['scene_state'] }],
    config: { ...base.config, benchmark_duration_s: 120, vicehook_plugin_dir: 'C:/game' },
    settings: {
      ...base.settings,
      values: { shadows: 'high' },
      registry: [
        {
          key: 'shadows',
          label: 'Shadows',
          about: '',
          page: 'picture',
          choices: ['low', 'medium', 'high'].map((text, value) => ({ text, value })),
          when: { kind: 'start', reason: null },
          env: null,
        },
      ],
    },
  };

  it('tries the values of a setting, in weather too', async () => {
    apiMock.startTest.mockResolvedValue(makeAppState(more));
    await renderTests(more);
    press(/What does a setting cost/);
    expect(start()).toBeDisabled();
    expect(document.querySelector('.setup-start [role="status"]')).toHaveTextContent('Pick a setting.');
    press('Setting to test');
    fireEvent.click(screen.getByRole('option', { name: 'Shadows' }));
    // All three are picked to begin with.
    press('Medium');
    press('Rain');
    expect(document.querySelector('.setup-start [role="status"]')).toHaveTextContent(
      '2 values in 1 kind of weather, 3 times each: 6 runs, about 12 minutes, plus starting the game 6 times.',
    );
    fireEvent.click(start());
    await flush();
    expect(apiMock.startTest).toHaveBeenCalledWith('Downtown Cruise', 'shadows', ['low', 'high'], ['am_rain'], 3);
  });

  it('needs the plugin for weather, and links to it', async () => {
    await renderTests({ ...more, config: { ...base.config, vicehook_plugin_dir: null } });
    press(/How much does the weather/);
    expect(start()).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Install it' })).toBeInTheDocument();
  });

  it('repeats scenes', async () => {
    apiMock.queueCustomSuite.mockResolvedValue(makeAppState(more));
    await renderTests(more);
    press(/How steady/);
    press('10');
    fireEvent.click(start());
    await flush();
    expect(apiMock.queueCustomSuite).toHaveBeenCalledWith(['Downtown Cruise'], [10]);
  });
});

describe('a test of what the person changes', () => {
  /** Answers the question, which opens the form. */
  function compare(what: RegExp) {
    fireEvent.click(screen.getByRole('button', { name: what }));
  }
  function pickScene() {
    fireEvent.click(screen.getByRole('button', { name: 'Scene to compare in' }));
    fireEvent.click(screen.getByRole('option', { name: 'Downtown Cruise' }));
  }
  const names = () => screen.getAllByRole('textbox').map(e => (e as HTMLInputElement).value);

  it('asks what to find out, and names the sides to match', async () => {
    await renderTests();
    compare(/Did an update/);
    expect(screen.queryByText('What do you want to find out?')).toBeNull();
    expect(names()).toEqual(['Old version', 'New version']);
    fireEvent.click(screen.getByRole('button', { name: 'Ask something else' }));
    compare(/Something I change/);
    expect(names()).toEqual(['Without', 'With']);
  });

  it('has the person change a setting it has no list of', async () => {
    await renderTests();
    compare(/What does a setting cost/);
    expect(names()).toEqual(['Before', 'After']);
    expect(screen.getByRole('button', { name: 'Start comparing' })).toBeInTheDocument();
  });

  it('creates it, and starts over for the next one', async () => {
    apiMock.createAbTest.mockResolvedValue(makeAppState({ scenes: [makeScene('Downtown Cruise')] }));
    await renderTests();
    compare(/Something I change/);
    pickScene();
    fireEvent.change(screen.getByRole('textbox', { name: 'Option 2 name' }), { target: { value: 'With my mod' } });
    fireEvent.change(screen.getByRole('spinbutton', { name: 'Runs each option' }), { target: { value: '7' } });
    fireEvent.click(screen.getByRole('button', { name: 'Start comparing' }));
    await flush();
    expect(apiMock.createAbTest).toHaveBeenCalledWith(
      0,
      'Custom',
      [
        { arm_id: 'a', label: 'Without' },
        { arm_id: 'b', label: 'With my mod' },
      ],
      'a',
      7,
      null,
    );
    compare(/Something I change/);
    expect(names()).toEqual(['Without', 'With']);
    expect(screen.getByRole('spinbutton', { name: 'Runs each option' })).toHaveValue(3);
    expect(screen.getByRole('button', { name: 'Scene to compare in' })).toHaveTextContent('Pick a scene…');
  });

  it('says what is missing instead of trying', async () => {
    await renderTests();
    compare(/Did an update/);
    const start = () => fireEvent.click(screen.getByRole('button', { name: 'Start comparing' }));
    start();
    expect(screen.getByText('Pick a scene first.')).toBeInTheDocument();
    pickScene();
    fireEvent.click(screen.getByRole('button', { name: 'Add option' }));
    start();
    expect(screen.getByText('Give every option a name.')).toBeInTheDocument();
    expect(apiMock.createAbTest).not.toHaveBeenCalled();
  });

  it('keeps the draft when creating it fails', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.createAbTest.mockRejectedValue(new Error('boom'));
    await renderTests();
    compare(/Did an update/);
    pickScene();
    fireEvent.change(screen.getByRole('textbox', { name: 'Option 1 name' }), { target: { value: 'Yesterday' } });
    fireEvent.click(screen.getByRole('button', { name: 'Start comparing' }));
    await flush();
    expect(document.querySelector('.toast.error')).not.toBeNull();
    expect(names()[0]).toBe('Yesterday');
    expect(screen.getByRole('button', { name: 'Scene to compare in' })).toHaveTextContent('Downtown Cruise');
    errorSpy.mockRestore();
  });
});
