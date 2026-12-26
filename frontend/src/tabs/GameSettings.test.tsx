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
  apiMock: {
    getState: vi.fn(),
    registryUpdateStatus: vi.fn(),
    layerFreshness: vi.fn(),
    setSettingPending: vi.fn(),
    checkRegistryUpdate: vi.fn(),
    applyRegistryUpdate: vi.fn(),
    discardRegistryUpdate: vi.fn(),
    readSettingsRaw: vi.fn(),
    writeSettingsRaw: vi.fn(),
  },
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

/** A button that shoves a fresh `AppState` into the store — stands in for
 * switching the active runner elsewhere (the Runner card, a config reload). */
function ApplyStateProbe({ next }: { next: AppState }) {
  const { applyState } = useStore();
  return (
    <button type="button" onClick={() => applyState(next)}>
      apply-external-state
    </button>
  );
}

const vodkaOption = { id: 'vodka' as const, display_name: 'VODKA', blurb: '' };
const cityOption = { id: 'larpcity' as const, display_name: 'LARPCity', blurb: '' };

/** A runner pick + a settings.ini path: the only way past the early-return cards. */
const editorRunner = { pick: null, auto: 'vodka' as const, options: [vodkaOption, cityOption] };
const editorRunnerCity = { pick: null, auto: 'larpcity' as const, options: [vodkaOption, cityOption] };

/** One registry setting so the editor has a row (and a dropdown to drive). */
const editorSettings = {
  path: 'C:\\games\\settings.ini',
  values: {},
  pending: {},
  registry: [
    {
      key: 'hdr_quality',
      label: 'HDR Quality',
      about: 'Quality of HDR tone mapping.',
      page: 'picture' as const,
      choices: [
        { text: '0', value: 0 },
        { text: '1', value: 1 },
      ],
      when: { kind: 'now' as const, reason: null },
      env: null,
    },
  ],
  launch_only: [],
  has_registry: true,
};

beforeEach(() => {
  apiMock.getState.mockReset();
  apiMock.registryUpdateStatus.mockReset();
  apiMock.layerFreshness.mockReset();
  apiMock.setSettingPending.mockReset();
  apiMock.checkRegistryUpdate.mockReset();
  apiMock.applyRegistryUpdate.mockReset();
  apiMock.discardRegistryUpdate.mockReset();
  apiMock.readSettingsRaw.mockReset();
  apiMock.writeSettingsRaw.mockReset();
  // The registry status is informational; a neutral status keeps the card quiet.
  apiMock.registryUpdateStatus.mockResolvedValue({
    active: false,
    source_url: null,
    fetched_at: null,
    check_pending: false,
  });
  // Same for the background freshness rows: an empty list keeps the badge quiet.
  apiMock.layerFreshness.mockResolvedValue([]);
  listenMock.mockReset();
  listenMock.mockResolvedValue(() => {});
});

/** A canned non-empty check result — one added setting. */
function makeCheck(isEmpty: boolean) {
  return {
    source_url: 'https://example.test/settings.rs',
    fetched_at: '2026-12-19T00:00:00+00:00',
    setting_count: 1,
    diff: {
      added: isEmpty ? [] : [
        {
          key: 'ray_tracing',
          label: 'Ray tracing',
          about: '',
          page: 'picture' as const,
          choices: [],
          when: { kind: 'now' as const, reason: null },
          env: null,
        },
      ],
      removed: [],
      changed: [],
      renamed_added: [],
      renamed_removed: [],
      is_empty: isEmpty,
    },
  };
}

describe('GameSettings runtime registry update', () => {
  /** Open the collapsed "New settings from the layer" disclosure. */
  function openRegistryDisclosure() {
    fireEvent.click(screen.getByRole('button', { name: 'New settings from the layer' }));
  }

  it('collapses the registry-update flow under "New settings from the layer" by default', async () => {
    // The check → review → apply flow is a maintainer workflow; it starts
    // collapsed so the graphics-tuning groups are the daily-use surface.
    await renderGameSettings({ runner: editorRunner, settings: editorSettings });
    const head = screen.getByRole('button', { name: 'New settings from the layer' });
    expect(head).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(head);
    expect(head).toHaveAttribute('aria-expanded', 'true');
  });

  it('shows "Up to date" straight from the wire\'s is_empty, not a recomputed count', async () => {
    apiMock.checkRegistryUpdate.mockResolvedValue(makeCheck(true));
    await renderGameSettings({ runner: editorRunner, settings: editorSettings });
    openRegistryDisclosure();
    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    await flush();
    expect(screen.getByText('Up to date')).toBeInTheDocument();
    expect(screen.getByText(/Nothing new/)).toBeInTheDocument();
  });

  it('Discard clears the backend\'s cached pending check, not just local state', async () => {
    apiMock.checkRegistryUpdate.mockResolvedValue(makeCheck(false));
    apiMock.discardRegistryUpdate.mockResolvedValue(
      makeAppState({ runner: editorRunner, settings: editorSettings }),
    );
    await renderGameSettings({ runner: editorRunner, settings: editorSettings });
    openRegistryDisclosure();
    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    await flush();
    expect(screen.getByText('1 change')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Discard' }));
    await flush();
    // The review panel is gone locally…
    expect(screen.queryByText('Look it over')).not.toBeInTheDocument();
    // …and the backend command that clears the cached pending check was called.
    expect(apiMock.discardRegistryUpdate).toHaveBeenCalledTimes(1);
  });

  it('invalidates the review panel when the active runner changes mid-review', async () => {
    // Each runner has its own cached pending check; a diff reviewed for
    // VODKA must not keep showing (or be Apply-able) once LARPCity becomes
    // the active runner.
    apiMock.checkRegistryUpdate.mockResolvedValue(makeCheck(false));
    apiMock.getState.mockResolvedValue(makeAppState({ runner: editorRunner, settings: editorSettings }));
    const afterRunnerSwitch = makeAppState({ runner: editorRunnerCity, settings: editorSettings });
    const result = render(
      <StoreProvider>
        <GameSettings />
        <ApplyStateProbe next={afterRunnerSwitch} />
      </StoreProvider>,
    );
    await flush();

    openRegistryDisclosure();
    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    await flush();
    expect(result.getByText('Look it over')).toBeInTheDocument();

    fireEvent.click(result.getByRole('button', { name: 'apply-external-state' }));
    await flush();
    expect(result.queryByText('Look it over')).not.toBeInTheDocument();
  });

  it('shows the freshness badge when the background pass found updates', async () => {
    // The background pass reports per-layer freshness; the active runner's
    // row drives the badge — the user hears about a pending update without
    // clicking Check first.
    apiMock.layerFreshness.mockResolvedValue([
      {
        runner: 'vodka',
        display_name: 'VODKA',
        status: 'update_available',
        checked_at: '2026-12-21T12:00:00+00:00',
        source_url: 'https://example.test/settings.rs',
        setting_count: 42,
        change_count: 3,
        error: null,
      },
      {
        runner: 'larpcity',
        display_name: 'LARPCity',
        status: 'up_to_date',
        checked_at: '2026-12-21T12:00:00+00:00',
        source_url: 'https://example.test/settings.rs',
        setting_count: 42,
        change_count: 0,
        error: null,
      },
    ]);
    await renderGameSettings({ runner: editorRunner, settings: editorSettings });
    openRegistryDisclosure();
    expect(screen.getByText('Update available')).toBeInTheDocument();
    expect(screen.getByText(/3 changes to its settings/)).toBeInTheDocument();
  });

  it('keeps the badge quiet when every layer is up to date', async () => {
    apiMock.layerFreshness.mockResolvedValue([
      {
        runner: 'vodka',
        display_name: 'VODKA',
        status: 'up_to_date',
        checked_at: '2026-12-21T12:00:00+00:00',
        source_url: 'https://example.test/settings.rs',
        setting_count: 42,
        change_count: 0,
        error: null,
      },
    ]);
    await renderGameSettings({ runner: editorRunner, settings: editorSettings });
    openRegistryDisclosure();
    expect(screen.queryByText('Update available')).not.toBeInTheDocument();
  });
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

describe('GameSettings save bar visibility', () => {
  it('the save/reset bar stays hidden until a setting is changed', async () => {
    // Runner picked + settings.ini found → the editor renders, but nothing is staged.
    await renderGameSettings({ runner: editorRunner, settings: editorSettings });
    expect(screen.queryByRole('button', { name: 'Save settings.ini' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Reset to Defaults' })).toBeNull();
  });

  it('staging an edit reveals the bar with Save enabled', async () => {
    // Staging a pending edit returns a dirty AppState; the bar must appear.
    apiMock.setSettingPending.mockResolvedValue(
      makeAppState({
        runner: editorRunner,
        settings: { ...editorSettings, pending: { hdr_quality: '1' } },
      }),
    );
    await renderGameSettings({ runner: editorRunner, settings: editorSettings });
    expect(screen.queryByRole('button', { name: 'Save settings.ini' })).toBeNull();

    // Drive the row's dropdown: open it, pick the '1' token.
    fireEvent.click(screen.getByRole('button', { name: 'HDR Quality' }));
    fireEvent.click(screen.getByRole('option', { name: '1' }));
    await flush();

    const save = screen.getByRole('button', { name: /^Save .*settings\.ini$/ });
    expect(save).toBeEnabled();
    // Enabled → no leftover disabled-reason title.
    expect(save).not.toHaveAttribute('title');
    expect(screen.getByRole('button', { name: 'Reset to Defaults' })).toBeInTheDocument();
  });
});

describe('GameSettings developer surfaces', () => {
  // An Experimental row: page 'untested' → the Experimental group renders.
  const experimentalRow = {
    key: 'ray_tracing',
    label: 'Ray tracing',
    about: 'Experimental ray tracing.',
    page: 'untested' as const,
    choices: [
      { text: '0', value: 0 },
      { text: '1', value: 1 },
    ],
    when: { kind: 'now' as const, reason: null },
    env: null,
  };

  it('starts the Experimental group collapsed, with the caveat visible in the head', async () => {
    // The "change one at a time" caveat invites paralysis when the group sits
    // open mid-flow — it starts collapsed, caveat still visible in the head,
    // so opening it is a deliberate step. So does HDR tuning, unless it comes first.
    const settings = { ...editorSettings, registry: [...editorSettings.registry, experimentalRow] };
    await renderGameSettings({ runner: editorRunner, settings });
    const head = screen.getByRole('button', { name: /Experimental/ });
    expect(head).toHaveAttribute('aria-expanded', 'false');
    expect(head.textContent).toContain('change one at a time');
    fireEvent.click(head);
    expect(head).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByRole('button', { name: /HDR tuning/ })).toHaveAttribute('aria-expanded', 'true');
  });

  it('collapses the ini preview under "Show what will be written" by default', async () => {
    // The raw ini preview is a developer-facing surface; it starts collapsed
    // behind the disclosure instead of sitting mid-tuning-flow.
    await renderGameSettings({ runner: editorRunner, settings: editorSettings });
    const head = screen.getByRole('button', { name: 'Show what will be written' });
    expect(head).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(head);
    expect(head).toHaveAttribute('aria-expanded', 'true');
  });
});

describe('GameSettings at a glance', () => {
  const setting = (key: string, label: string, about: string) => ({
    ...experimentalRow('picture'),
    key,
    label,
    about,
  });
  function experimentalRow(page: 'picture' | 'untested') {
    return {
      page,
      choices: [{ text: 'a', value: 0 }],
      when: { kind: 'now' as const, reason: null },
      env: 'LARP_SOMETHING',
    };
  }
  const registry = [
    setting('odd_one', 'Gamma', "The picture's gamma. More about it."),
    setting('crowd_density', 'Crowd density', 'Scales ambient spawn density.'),
    setting('upscaler', 'Upscaler', 'Long words about upscaling.'),
  ];

  it('puts what moves the FPS first, one line each, the rest behind the info button', async () => {
    await renderGameSettings({ runner: editorRunner, settings: { ...editorSettings, registry } });
    const names = [...document.querySelectorAll('.gs-row .key')].map(e => e.textContent);
    expect(names).toEqual(['Upscaler', 'Crowd density', 'Gamma']);
    expect(screen.getByRole('button', { name: /Affects your FPS most/ })).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByRole('button', { name: /Picture and the rest/ })).toHaveAttribute('aria-expanded', 'false');
    // Its own first sentence, for one without a line of ours.
    expect(screen.getByText("The picture's gamma")).toBeInTheDocument();
    expect(screen.queryByText('LARP_SOMETHING')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'More about Upscaler' }));
    expect(screen.getByText(/Long words about upscaling/)).toBeInTheDocument();
    expect(screen.getByText('LARP_SOMETHING')).toBeInTheDocument();
  });

  it('marks what was changed, and shows only that when asked', async () => {
    await renderGameSettings({
      runner: editorRunner,
      settings: { ...editorSettings, registry, values: { odd_one: 'a' }, pending: { odd_one: 'a' } },
    });
    expect(screen.getAllByText('Changed')).toHaveLength(1);
    fireEvent.click(screen.getByRole('button', { name: 'Only what I changed' }));
    expect([...document.querySelectorAll('.gs-row .key')].map(e => e.textContent)).toEqual(['Gamma']);
    // Where it is opens up by itself.
    expect(screen.getByRole('button', { name: /Picture and the rest/ })).toHaveAttribute('aria-expanded', 'true');
  });
});

describe('GameSettings for a layer whose file describes itself', () => {
  it('has its menus, and nothing to fetch', async () => {
    const darner = { id: 'darner' as const, display_name: 'Darner', blurb: '' };
    await renderGameSettings({
      settings: editorSettings,
      runner: { pick: null, auto: 'darner', options: [darner] },
    });
    expect(screen.getByText('HDR Quality')).toBeInTheDocument();
    expect(screen.getByText(/These come from Darner's own settings file/)).toBeInTheDocument();
    expect(screen.queryByText(/New settings from the layer/)).not.toBeInTheDocument();
  });
});

describe('GameSettings raw editor fallback (no registry)', () => {
  /** A registry-less layer's settings: no typed surface → raw editor fallback. */
  const rawSettings = {
    path: 'C:\\games\\raw-settings.ini',
    values: {},
    pending: {},
    registry: [],
    launch_only: [],
    has_registry: false,
  };

  it('renders the raw editor instead of the typed surface when has_registry is false', async () => {
    apiMock.readSettingsRaw.mockResolvedValue('[Settings]\nhdr=on\n');
    await renderGameSettings({ runner: editorRunner, settings: rawSettings });
    await flush();

    const editor = screen.getByRole('textbox', { name: /settings\.ini contents$/ }) as HTMLTextAreaElement;
    expect(editor.value).toBe('[Settings]\nhdr=on\n');
    // No typed surface: no search box, no typed save/reset bar.
    expect(screen.queryByRole('textbox', { name: 'Search settings' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Reset to Defaults' })).toBeNull();
    // The registry-update card stays: applying an upstream registry flips the
    // layer to the typed editor on the next state snapshot.
    expect(screen.getByRole('button', { name: 'New settings from the layer' })).toBeInTheDocument();
  });

  it('enables Save once the raw text changes and writes it back byte-for-byte', async () => {
    apiMock.readSettingsRaw.mockResolvedValue('[Settings]\nhdr=off\n');
    apiMock.writeSettingsRaw.mockResolvedValue(
      makeAppState({ runner: editorRunner, settings: rawSettings }),
    );
    await renderGameSettings({ runner: editorRunner, settings: rawSettings });
    await flush();

    const save = screen.getByRole('button', { name: /^Save .*settings\.ini$/ });
    expect(save).toBeDisabled();

    const editor = screen.getByRole('textbox', { name: /settings\.ini contents$/ });
    fireEvent.change(editor, { target: { value: '[Settings]\nhdr=on\n' } });
    expect(save).toBeEnabled();

    fireEvent.click(save);
    await flush();
    expect(apiMock.writeSettingsRaw).toHaveBeenCalledWith('[Settings]\nhdr=on\n');
  });

  it('shows the read error inline when the raw read fails', async () => {
    apiMock.readSettingsRaw.mockRejectedValue(new Error("Couldn't read settings.ini: denied"));
    await renderGameSettings({ runner: editorRunner, settings: rawSettings });
    await flush();

    expect(screen.getByText(/Couldn't read settings\.ini: denied/)).toBeInTheDocument();
    expect(screen.queryByRole('textbox', { name: /settings\.ini contents$/ })).toBeNull();
  });
});