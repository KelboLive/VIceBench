// @vitest-environment jsdom
/**
 * AbTest — the create-session form. The store is real (StoreProvider) with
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
import { AbTest } from './AbTest';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: {
    getState: vi.fn(),
    createAbTest: vi.fn(),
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

async function renderAbTest(overrides?: Partial<AppState>) {
  apiMock.getState.mockResolvedValue(
    makeAppState({ scenes: [makeScene('Downtown Cruise')], ...overrides }),
  );
  const result = render(
    <StoreProvider>
      <AbTest />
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

describe('AbTest new comparison', () => {
  /** Answers the question, which opens the form. */
  function compare(what: RegExp) {
    fireEvent.click(screen.getByRole('button', { name: what }));
  }
  function pickScene() {
    fireEvent.click(screen.getByRole('button', { name: 'Scene to compare in' }));
    fireEvent.click(screen.getByRole('option', { name: 'Downtown Cruise' }));
  }
  const names = () => screen.getAllByRole('textbox').map(e => (e as HTMLInputElement).value);

  it('asks what to compare, and names the sides to match', async () => {
    await renderAbTest();
    expect(screen.getByText('What do you want to compare?')).toBeInTheDocument();
    compare(/A version/);
    expect(screen.queryByText('What do you want to compare?')).toBeNull();
    expect(names()).toEqual(['Old version', 'New version']);
    // Only a comparison of a setting asks for one.
    expect(screen.queryByRole('button', { name: 'Setting that differs' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    compare(/A setting/);
    expect(names()).toEqual(['Before', 'After']);
    expect(screen.getByRole('button', { name: 'Setting that differs' })).toBeInTheDocument();
  });

  it('creates it, and starts over for the next one', async () => {
    apiMock.createAbTest.mockResolvedValue(makeAppState({ scenes: [makeScene('Downtown Cruise')] }));
    await renderAbTest();
    compare(/Something else/);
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
    compare(/Something else/);
    expect(names()).toEqual(['Without', 'With']);
    expect(screen.getByRole('spinbutton', { name: 'Runs each option' })).toHaveValue(3);
    expect(screen.getByRole('button', { name: 'Scene to compare in' })).toHaveTextContent('Pick a scene…');
  });

  it('says what is missing instead of trying', async () => {
    await renderAbTest();
    compare(/A version/);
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
    await renderAbTest();
    compare(/A version/);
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
