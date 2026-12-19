// @vitest-environment jsdom
/**
 * Scenes — the record/save/replay tab. Minimal harness like Dashboard.test.tsx:
 * real store (StoreProvider) with the api module and the telemetry stream
 * stubbed. Focused on the saved-scene list: the layer pill (which layer Start
 * pins to), the creator-settings pill, and the setup jump for a scene whose
 * layer isn't set up.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import type { AppState, SceneRow } from '../lib/api';
import { StoreProvider, useStore } from '../state';
import { makeAppState } from '../test-fixtures';
import { Scenes } from './Scenes';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: { getState: vi.fn() },
  listenMock: vi.fn(),
}));

vi.mock('../lib/api', () => ({ api: apiMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));

function makeScene(overrides?: Partial<SceneRow>): SceneRow {
  return {
    name: 'Downtown Cruise',
    category: 'Driving',
    requires_mods: [],
    starting_checkpoint: '',
    duration_s: 30,
    event_count: 12,
    recorded_at: null,
    content_hash: 'deadbeef',
    scene_state: null,
    creator_settings: null,
    layer: null,
    ...overrides,
  };
}

/** Flush pending promise chains (bootstrap) under act. */
async function flush() {
  await act(async () => {
    await Promise.resolve();
  });
}

/** Renders the store's current tab so the setup-jump wiring is observable. */
function TabProbe() {
  const { tab } = useStore();
  return <div data-testid="tab">{tab}</div>;
}

async function renderScenes(overrides?: Partial<AppState>) {
  apiMock.getState.mockResolvedValue(makeAppState(overrides));
  const result = render(
    <StoreProvider>
      <Scenes />
      <TabProbe />
    </StoreProvider>,
  );
  await flush();
  return result;
}

beforeEach(() => {
  apiMock.getState.mockReset();
  listenMock.mockReset();
  listenMock.mockResolvedValue(() => {});
});

const vodkaCapture = {
  runner: 'vodka' as const,
  values: { display_mode: '1' },
  registry: { kind: 'vendored' as const, source_url: null, fetched_at: null },
  captured_at: '2026-12-10T18:25:00+01:00',
};

const vodkaOption = { id: 'vodka' as const, display_name: 'VODKA', blurb: '' };
const cityOption = { id: 'larpcity' as const, display_name: 'LARPCity', blurb: '' };

describe('Scenes layer pill', () => {
  it('names the layer the scene runs on', async () => {
    await renderScenes({
      scenes: [makeScene({ layer: 'vodka' })],
      runner: { pick: null, auto: 'vodka', options: [vodkaOption] },
    });
    expect(screen.getByText('Runs on VODKA')).toBeInTheDocument();
  });

  it('falls back to the raw runner id when the layer is not in the options', async () => {
    // auto === layer keeps the setup affordance out so the pill itself is what
    // renders; the empty options force the raw-id fallback.
    await renderScenes({
      scenes: [makeScene({ layer: 'vodka' })],
      runner: { pick: null, auto: 'vodka', options: [] },
    });
    expect(screen.getByText('Runs on vodka')).toBeInTheDocument();
  });

  it('is absent when the scene carries no layer', async () => {
    await renderScenes({ scenes: [makeScene()] });
    expect(screen.queryByText(/Runs on/)).toBeNull();
  });

  it('names the creator-settings pill when the scene carries a picture', async () => {
    await renderScenes({
      scenes: [makeScene({ layer: 'vodka', creator_settings: vodkaCapture })],
      runner: { pick: null, auto: 'vodka', options: [vodkaOption] },
    });
    expect(screen.getByText('Creator settings')).toBeInTheDocument();
  });
});

describe('Scenes setup affordance', () => {
  it('offers a jump to App settings when the scene layer is not set up', async () => {
    await renderScenes({
      scenes: [makeScene({ layer: 'larpcity' })],
      runner: { pick: null, auto: 'vodka', options: [vodkaOption, cityOption] },
      // Default config: every layer root is null, so LARPCity isn't set up.
    });
    expect(screen.getByRole('button', { name: 'Set up LARPCity' })).toBeInTheDocument();
  });

  it('jumps to the App tab when the setup button is clicked', async () => {
    await renderScenes({
      scenes: [makeScene({ layer: 'larpcity' })],
      runner: { pick: null, auto: 'vodka', options: [vodkaOption, cityOption] },
    });
    expect(screen.getByTestId('tab')).toHaveTextContent('dashboard');
    fireEvent.click(screen.getByRole('button', { name: 'Set up LARPCity' }));
    expect(screen.getByTestId('tab')).toHaveTextContent('app');
  });

  it('is absent when the scene layer is the one in effect', async () => {
    await renderScenes({
      scenes: [makeScene({ layer: 'vodka' })],
      runner: { pick: null, auto: 'vodka', options: [vodkaOption] },
    });
    expect(screen.queryByRole('button', { name: /Set up/ })).toBeNull();
    expect(screen.getByText('Runs on VODKA')).toBeInTheDocument();
  });

  it('is absent when the scene layer folder is set up', async () => {
    await renderScenes({
      scenes: [makeScene({ layer: 'larpcity' })],
      runner: { pick: null, auto: 'vodka', options: [vodkaOption, cityOption] },
      config: { ...makeAppState().config, larp_root: 'C:\\LARPCity' },
    });
    expect(screen.queryByRole('button', { name: /Set up/ })).toBeNull();
    expect(screen.getByText('Runs on LARPCity')).toBeInTheDocument();
  });
});