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

describe('AbTest create-form reset', () => {
  /** Open the collapsed "New session" disclosure. */
  function openCreateForm() {
    fireEvent.click(screen.getByRole('button', { name: /^New session/ }));
  }

  it('collapses the "New session" form under its own disclosure by default', async () => {
    // A permanently-open form here would compete with the Sessions table
    // above it, so it starts collapsed — same pattern as Dashboard's
    // Automation cluster and GameSettings' runtime-registry disclosure.
    await renderAbTest();
    const head = screen.getByRole('button', { name: /^New session/ });
    expect(head).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(head);
    expect(head).toHaveAttribute('aria-expanded', 'true');
  });

  it('clears the draft back to its defaults once the session is created', async () => {
    apiMock.createAbTest.mockResolvedValue(makeAppState({ scenes: [makeScene('Downtown Cruise')] }));
    await renderAbTest();
    openCreateForm();

    // Pick the scene and edit every other draft field away from its default.
    fireEvent.click(screen.getByRole('button', { name: 'Pinned scene' }));
    fireEvent.click(screen.getByRole('option', { name: 'Downtown Cruise' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Option 1 id' }), { target: { value: 'custom-a' } });
    fireEvent.change(screen.getByRole('textbox', { name: 'Option 1 label' }), { target: { value: 'Custom A' } });
    fireEvent.change(screen.getByRole('spinbutton', { name: 'Runs each option' }), { target: { value: '7' } });

    expect(screen.getByRole('textbox', { name: 'Option 1 id' })).toHaveValue('custom-a');
    expect(screen.getByRole('spinbutton', { name: 'Runs each option' })).toHaveValue(7);

    fireEvent.click(screen.getByRole('button', { name: 'Create session' }));
    await flush();

    expect(apiMock.createAbTest).toHaveBeenCalledTimes(1);
    // The draft is back to its defaults — ready for a second session.
    expect(screen.getByRole('textbox', { name: 'Option 1 id' })).toHaveValue('a');
    expect(screen.getByRole('textbox', { name: 'Option 1 label' })).toHaveValue('Build A');
    expect(screen.getByRole('spinbutton', { name: 'Runs each option' })).toHaveValue(3);
    expect(screen.getByRole('button', { name: 'Pinned scene' })).toHaveTextContent('Pick a scene…');
  });

  it('refuses duplicate option ids client-side, without calling the command', async () => {
    await renderAbTest();
    openCreateForm();

    // Pick the scene, then duplicate option 2's id onto option 1's ('a').
    fireEvent.click(screen.getByRole('button', { name: 'Pinned scene' }));
    fireEvent.click(screen.getByRole('option', { name: 'Downtown Cruise' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Option 2 id' }), { target: { value: 'a' } });

    fireEvent.click(screen.getByRole('button', { name: 'Create session' }));
    await flush();

    // The client-side check fires the backend's exact message as a warn
    // toast and never reaches the command.
    expect(apiMock.createAbTest).not.toHaveBeenCalled();
    const toast = document.querySelector('.toast.warn');
    expect(toast).not.toBeNull();
    expect(toast?.textContent).toBe('Option id "a" is used twice.');
    // The draft stays in place for a fix.
    expect(screen.getByRole('textbox', { name: 'Option 2 id' })).toHaveValue('a');
  });

  it('fills the next free id when an option is added', async () => {
    await renderAbTest();
    openCreateForm();

    // The defaults are a/b, so the third option gets 'c' without typing.
    fireEvent.click(screen.getByRole('button', { name: 'Add option' }));
    expect(screen.getByRole('textbox', { name: 'Option 3 id' })).toHaveValue('c');
    expect(screen.getByRole('textbox', { name: 'Option 3 label' })).toHaveValue('');

    // Removing one frees its letter for the next add.
    fireEvent.click(screen.getByRole('button', { name: 'Remove option 2' }));
    fireEvent.click(screen.getByRole('button', { name: 'Add option' }));
    expect(screen.getByRole('textbox', { name: 'Option 3 id' })).toHaveValue('b');
  });

  it('keeps the draft in place when the create command fails', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.createAbTest.mockRejectedValue(new Error('boom'));
    await renderAbTest();
    openCreateForm();

    fireEvent.click(screen.getByRole('button', { name: 'Pinned scene' }));
    fireEvent.click(screen.getByRole('option', { name: 'Downtown Cruise' }));
    fireEvent.change(screen.getByRole('textbox', { name: 'Option 1 id' }), { target: { value: 'custom-a' } });

    fireEvent.click(screen.getByRole('button', { name: 'Create session' }));
    await flush();

    expect(document.querySelector('.toast.error')).not.toBeNull();
    // A failed create must not lose the user's edits.
    expect(screen.getByRole('textbox', { name: 'Option 1 id' })).toHaveValue('custom-a');
    expect(screen.getByRole('button', { name: 'Pinned scene' })).toHaveTextContent('Downtown Cruise');
    errorSpy.mockRestore();
  });
});
