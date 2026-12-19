// @vitest-environment jsdom
/**
 * Scenes — the record/save/replay tab. Minimal harness like Dashboard.test.tsx:
 * real store (StoreProvider) with the api module and the telemetry stream
 * stubbed. Focused on the saved-scene list: the creator-settings pill (which
 * layer's picture a scene carries) alongside the checkpoint/requires pills.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render, screen } from '@testing-library/react';

import type { AppState, SceneRow } from '../lib/api';
import { StoreProvider } from '../state';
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
    ...overrides,
  };
}

/** Flush pending promise chains (bootstrap) under act. */
async function flush() {
  await act(async () => {
    await Promise.resolve();
  });
}

async function renderScenes(overrides?: Partial<AppState>) {
  apiMock.getState.mockResolvedValue(makeAppState(overrides));
  const result = render(
    <StoreProvider>
      <Scenes />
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

describe('Scenes creator-settings pill', () => {
  it('names the layer the creator settings were captured on', async () => {
    await renderScenes({
      scenes: [makeScene({ creator_settings: vodkaCapture })],
      runner: {
        pick: null,
        auto: 'vodka',
        options: [{ id: 'vodka', display_name: 'VODKA', blurb: '' }],
      },
    });
    expect(screen.getByText('Creator settings: VODKA')).toBeInTheDocument();
  });

  it('falls back to the raw runner id when the layer is not in the options', async () => {
    await renderScenes({
      scenes: [makeScene({ creator_settings: vodkaCapture })],
      runner: { pick: null, auto: null, options: [] },
    });
    expect(screen.getByText('Creator settings: vodka')).toBeInTheDocument();
  });

  it('is absent when the scene carries no creator settings', async () => {
    await renderScenes({ scenes: [makeScene()] });
    expect(screen.queryByText(/Creator settings/)).toBeNull();
  });
});