// @vitest-environment jsdom
/**
 * GameSettings — the settings.ini editor tab. Minimal harness like the other
 * tab tests: real store (StoreProvider) with the api module and the telemetry
 * stream stubbed. Focused on the two early-return cards (no layer picked /
 * settings.ini not found yet): their "App settings" deep-links must target the
 * right card — the Runner card when there's no pick, the Paths card with the
 * detected layer's own row when the file is missing.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import type { AppState } from '../lib/api';
import { StoreProvider, useStore } from '../state';
import { makeAppState } from '../test-fixtures';
import { GameSettings } from './GameSettings';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: { getState: vi.fn(), registryUpdateStatus: vi.fn() },
  listenMock: vi.fn(),
}));

vi.mock('../lib/api', () => ({ api: apiMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));

/** Flush pending promise chains (bootstrap, mount fetches) under act. */
async function flush() {
  await act(async () => {
    await Promise.resolve();
  });
}

/** Exposes the store's focus target so the deep-link wiring is observable. */
function TabProbe() {
  const { focus } = useStore();
  return (
    <div data-testid="focus">
      {focus === null ? '' : `${focus.card}|${focus.row ?? ''}|${focus.nonce}`}
    </div>
  );
}

async function renderGameSettings(overrides?: Partial<AppState>) {
  apiMock.getState.mockResolvedValue(makeAppState(overrides));
  const result = render(
    <StoreProvider>
      <GameSettings />
      <TabProbe />
    </StoreProvider>,
  );
  await flush();
  return result;
}

const vodkaOption = { id: 'vodka' as const, display_name: 'VODKA', blurb: '' };

beforeEach(() => {
  apiMock.getState.mockReset();
  apiMock.registryUpdateStatus.mockReset();
  // The registry status is informational; a neutral status keeps the card quiet.
  apiMock.registryUpdateStatus.mockResolvedValue({
    active: false,
    source_url: null,
    fetched_at: null,
    check_pending: false,
  });
  listenMock.mockReset();
  listenMock.mockResolvedValue(() => {});
});

describe('GameSettings early-return deep-links', () => {
  it('the no-layer card links to the Runner card (no row)', async () => {
    // Default fixture: runner.auto null, settings.path null → first card.
    await renderGameSettings();
    expect(
      screen.getByText(/No compatibility layer picked yet/),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'App settings' }));
    // Card-only target: all three layer rows sit side by side to pick from.
    expect(screen.getByTestId('focus').textContent).toBe('runner||1');
  });

  it('the missing-settings.ini card links to the layer\'s own Paths row', async () => {
    // Layer detected (auto = vodka) but settings.ini not found → second card.
    await renderGameSettings({
      runner: { pick: null, auto: 'vodka', options: [vodkaOption] },
    });
    expect(screen.getByText(/settings\.ini wasn't found yet/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'App settings' }));
    // Row-aware: the jump lands on VODKA's folder row, not a fixed one.
    expect(screen.getByTestId('focus').textContent).toBe('paths|vodka|1');
  });
});