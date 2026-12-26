// @vitest-environment jsdom
/**
 * AppSettings — the settings tab. The store is real (StoreProvider) with the
 * api module and the telemetry stream stubbed, like the other tab tests, so
 * the tab is exercised against real store semantics: the hardware snapshot,
 * the immediate runner pick, draft-only path/number edits with Browse fill-in,
 * the draft-driven frame-source picker, the companion-plugin card (status
 * pills, install, dir fill-in), the HUD tile arrangement, and the single
 * save_app_config call.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, within, waitFor } from '@testing-library/react';

import type {
  AppState,
  CompanionPluginStatus,
  CheckRow,
  KeroseneStatus,
  PresentMonStatus,
} from '../lib/api';
import { Toasts } from '../components/Toasts';
import { StoreProvider, useStore } from '../state';
import { makeAppState } from '../test-fixtures';
import { AppSettings } from './AppSettings';

const { apiMock, listenMock } = vi.hoisted(() => ({
  apiMock: {
    getState: vi.fn(),
    setBuildLabel: vi.fn(),
    setDriverLabel: vi.fn(),
    refreshHardware: vi.fn(),
    setRunnerPick: vi.fn(),
    pickFolder: vi.fn(),
    pickFile: vi.fn(),
    pluginStatus: vi.fn(),
    checkSetup: vi.fn(),
    allowFrameTimes: vi.fn(),
    problemReport: vi.fn(),
    exportTextFileDialog: vi.fn(),
    installCompanionPlugin: vi.fn(),
    installAllCompanionPlugins: vi.fn(),
    keroseneStatus: vi.fn(),
    installKerosene: vi.fn(),
    presentmonStatus: vi.fn(),
    installPresentmon: vi.fn(),
    listAdapters: vi.fn(),
    saveAppConfig: vi.fn(),
    reopenOnboarding: vi.fn(),
  },
  listenMock: vi.fn(),
}));

vi.mock('../lib/api', () => ({ api: apiMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn(() => Promise.resolve()) }));

const RUNNER_OPTIONS = [
  { id: 'vodka' as const, display_name: 'VODKA', blurb: '' },
  { id: 'larpcity' as const, display_name: 'LARPCity', blurb: '' },
];

function makePluginStatus(overrides?: Partial<CompanionPluginStatus>): CompanionPluginStatus {
  return {
    game_dir: 'C:/games/coming soon',
    game_dir_source: 'running process',
    natives: { installed: false, asi_path: null, verified: null },
    control: { installed: false, asi_path: null, verified: null },
    ...overrides,
  };
}

/** Default KeroseneStatus: fully installed (the demo's complete-setup state). */
function makeKeroseneStatus(overrides?: Partial<KeroseneStatus>): KeroseneStatus {
  return {
    mods_dir: 'C:/games/coming soon/mods',
    installed: true,
    asi_path: 'C:/games/coming soon/mods/Kerosene.asi',
    dll_installed: true,
    dll_path: 'C:/games/coming soon/xinput1_4.dll',
    ...overrides,
  };
}

/** Default PresentMonStatus: already installed (the complete-setup state). */
function makePresentMonStatus(overrides?: Partial<PresentMonStatus>): PresentMonStatus {
  return {
    installed: true,
    exe_path: 'C:/Program Files/PresentMon/PresentMon.exe',
    ...overrides,
  };
}

const works: CheckRow = { id: 'Layer', state: 'Good', says: 'Darner, in D:/Darner', fix: null };
const refused: CheckRow = { id: 'FrameTimes', state: 'Bad', says: 'Windows says no.', fix: 'AllowFrameTimes' };

/** Flush pending promise chains (bootstrap, mount fetches, commands). */
async function flush() {
  await act(async () => {
    await Promise.resolve();
  });
}

/** Render the tab inside a real store and flush the bootstrap fetch. */
async function renderAppSettings(overrides?: Partial<AppState>, page?: string) {
  apiMock.getState.mockResolvedValue(makeAppState(overrides));
  const result = render(
    <StoreProvider>
      <AppSettings />
      {/* Mounted alongside the tab so command-failure toasts are observable. */}
      <Toasts />
    </StoreProvider>,
  );
  await flush();
  if (page !== undefined) openPage(page);
  return result;
}

/** Opens one of the five pages. */
function openPage(name: string) {
  fireEvent.click(screen.getByRole('button', { name }));
}

const PAGES = ['Benchmarks', 'HUD', 'Keys', 'Game and plugins', 'Troubleshooting'];

/** The `.kv` row whose key cell carries the given label, with its page open. */
function kvRow(label: string): HTMLElement {
  const row = screen.getByText(label, { selector: '.key' }).closest<HTMLElement>('.kv');
  if (!row) throw new Error(`no .kv row for ${label}`);
  const page = row.closest<HTMLElement>('.as-page');
  if (page?.hidden) openPage(PAGES[[...document.querySelectorAll('.as-page')].indexOf(page)]);
  return row;
}

beforeEach(() => {
  for (const fn of Object.values(apiMock)) fn.mockReset();
  apiMock.getState.mockResolvedValue(makeAppState());
  for (const key of Object.keys(apiMock)) {
    if (key !== 'getState') apiMock[key as keyof typeof apiMock].mockResolvedValue(makeAppState());
  }
  apiMock.pluginStatus.mockResolvedValue(makePluginStatus());
  apiMock.keroseneStatus.mockResolvedValue(makeKeroseneStatus());
  apiMock.presentmonStatus.mockResolvedValue(makePresentMonStatus());
  apiMock.checkSetup.mockResolvedValue({ rows: [works] });
  apiMock.listAdapters.mockResolvedValue([]);
  apiMock.pickFolder.mockResolvedValue(null);
  apiMock.pickFile.mockResolvedValue(null);
  listenMock.mockReset();
  listenMock.mockResolvedValue(() => {});
});

/** Leaves the field being typed in, and waits for the save that follows. */
async function saved(times = 1) {
  if (document.activeElement instanceof HTMLElement) fireEvent.blur(document.activeElement);
  await waitFor(() => expect(apiMock.saveAppConfig).toHaveBeenCalledTimes(times));
  await flush();
}

describe('AppSettings hardware card', () => {
  it('renders the hardware snapshot and refreshes on demand', async () => {
    apiMock.refreshHardware.mockResolvedValue(makeAppState());
    await renderAppSettings({}, 'Troubleshooting');
    expect(screen.getByText('Your hardware')).toBeInTheDocument();
    expect(screen.getByText('Test CPU')).toBeInTheDocument();
    expect(screen.getByText('Test GPU · 8 GB')).toBeInTheDocument();
    expect(screen.getByText('32 GB')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    await flush();
    expect(apiMock.refreshHardware).toHaveBeenCalledTimes(1);
  });
});

describe('AppSettings runner card', () => {
  it('applies the runner pick immediately via set_runner_pick', async () => {
    apiMock.setRunnerPick.mockResolvedValue(
      makeAppState({ runner: { pick: 'vodka', auto: 'vodka', options: RUNNER_OPTIONS } }),
    );
    await renderAppSettings({ runner: { pick: null, auto: 'vodka', options: RUNNER_OPTIONS } }, 'Game and plugins');
    const trigger = screen.getByRole('button', { name: 'Layer' });
    expect(trigger.textContent).toContain('Auto-detect');
    expect(screen.getByText('Detected: VODKA')).toBeInTheDocument();
    fireEvent.click(trigger);
    fireEvent.click(screen.getByRole('option', { name: 'VODKA' }));
    await flush();
    expect(apiMock.setRunnerPick).toHaveBeenCalledWith('vodka');
    expect(trigger.textContent).toContain('VODKA');
  });
});

describe('AppSettings paths card', () => {
  it('waits with saving while typing, and Browse fills the field', async () => {
    apiMock.pickFolder.mockResolvedValue('C:/picked/vodka');
    await renderAppSettings();
    const row = kvRow('VODKA Continued folder');
    const input = row.querySelector('input');
    if (!input) throw new Error('no input in the VODKA folder row');
    input.focus();
    fireEvent.change(input, { target: { value: 'C:/typed' } });
    // Half a folder name is never saved.
    await act(() => new Promise(done => setTimeout(done, 400)));
    expect(apiMock.saveAppConfig).not.toHaveBeenCalled();
    fireEvent.click(within(row).getByRole('button', { name: 'Browse…' }));
    await flush();
    expect(apiMock.pickFolder).toHaveBeenCalledTimes(1);
    expect(input).toHaveValue('C:/picked/vodka');
  });

  it('Browse cancels leave the field untouched', async () => {
    await renderAppSettings();
    const row = kvRow('VODKA Continued folder');
    const input = row.querySelector('input');
    if (!input) throw new Error('no input in the VODKA folder row');
    fireEvent.click(within(row).getByRole('button', { name: 'Browse…' }));
    await flush();
    expect(input).toHaveValue('');
  });

  it('surfaces a failed Browse (pick_folder) as an error toast instead of going silent', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.pickFolder.mockRejectedValue(new Error('dialog plugin unavailable'));
    await renderAppSettings();
    const row = kvRow('VODKA Continued folder');
    fireEvent.click(within(row).getByRole('button', { name: 'Browse…' }));
    await flush();
    expect(screen.getByText('dialog plugin unavailable')).toBeInTheDocument();
    expect(document.querySelector('.toast.error')).not.toBeNull();
    errorSpy.mockRestore();
  });

  it('surfaces a failed Browse (pick_file) as an error toast instead of going silent', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.pickFile.mockRejectedValue(new Error('dialog plugin unavailable'));
    await renderAppSettings();
    const row = kvRow('Target exe');
    fireEvent.click(within(row).getByRole('button', { name: 'Browse…' }));
    await flush();
    expect(screen.getByText('dialog plugin unavailable')).toBeInTheDocument();
    expect(document.querySelector('.toast.error')).not.toBeNull();
    errorSpy.mockRestore();
  });

  it('renders a folder row for a runtime layer from runner.options and saves its root', async () => {
    const options = [
      { id: 'vodka', display_name: 'VODKA', blurb: '' },
      { id: 'larpmorebetter', display_name: 'larp-more-better', blurb: '' },
      { id: 'larpcity', display_name: 'LARPCity', blurb: '' },
      { id: 'runtime_generic', display_name: 'Runtime Generic', blurb: '' },
    ];
    const config = {
      ...makeAppState().config,
      layer_roots: { vodka: 'C:/games/VODKA', runtime_generic: 'C:/games/Runtime' },
    };
    apiMock.pickFolder.mockResolvedValue('C:/picked/runtime');
    apiMock.saveAppConfig.mockResolvedValue(
      makeAppState({ config, runner: { pick: null, auto: 'vodka', options } }),
    );
    await renderAppSettings({
      config,
      runner: { pick: null, auto: 'vodka', options },
    });
    const row = kvRow('Runtime Generic folder');
    expect(row).toHaveAttribute('data-focus-row', 'layer:runtime_generic');
    const input = row.querySelector('input');
    if (!input) throw new Error('no input in the Runtime Generic folder row');
    expect(input).toHaveValue('C:/games/Runtime');
    fireEvent.change(input, { target: { value: 'C:/typed/runtime' } });
    expect(apiMock.saveAppConfig).not.toHaveBeenCalled();
    fireEvent.click(within(row).getByRole('button', { name: 'Browse…' }));
    await flush();
    expect(apiMock.pickFolder).toHaveBeenCalledTimes(1);
    expect(input).toHaveValue('C:/picked/runtime');
    await saved();
    expect(apiMock.saveAppConfig).toHaveBeenCalledWith(
      expect.objectContaining({
        layer_roots: expect.objectContaining({
          vodka: 'C:/games/VODKA',
          runtime_generic: 'C:/picked/runtime',
        }),
      }),
    );
  });
});

describe('AppSettings daily/advanced split', () => {
  it('keeps the daily path rows visible and collapses the rest under "Advanced paths"', async () => {
    await renderAppSettings({}, 'Game and plugins');
    // The daily rows render outside the disclosure, so they're always reachable.
    expect(kvRow('VODKA Continued folder')).not.toBeNull();
    expect(kvRow('Kerosene addon dir')).not.toBeNull();
    const head = screen.getByRole('button', { name: 'Advanced paths' });
    expect(head).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(head);
    expect(head).toHaveAttribute('aria-expanded', 'true');
  });

  it('collapses the frame-timing tuning panel until opened', async () => {
    await renderAppSettings({}, 'Troubleshooting');
    const head = screen.getByRole('button', { name: 'Frame timing and stutters' });
    expect(head).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(head);
    expect(head).toHaveAttribute('aria-expanded', 'true');
  });
});

describe('AppSettings pages', () => {
  const cards = () =>
    [...document.querySelectorAll<HTMLElement>('.as-page:not([hidden]) h3')].map(h => h.textContent?.trim());

  it('shows one kind of settings at a time', async () => {
    await renderAppSettings();
    expect(cards()).toEqual(['Every benchmark', 'Updates']);
    openPage('HUD');
    expect(cards()).toEqual(['HUD in the game']);
    openPage('Game and plugins');
    expect(cards()).toContain('Layer');
    expect(screen.getByRole('button', { name: 'Game and plugins' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('finds a setting on any of them by its name or what it does', async () => {
    await renderAppSettings();
    const find = screen.getByRole('textbox', { name: 'Find a setting' });
    const found = () =>
      [...document.querySelectorAll('.kv:not([data-miss]) .key')].filter(k => k.closest('.as-page > [data-miss]') === null);
    fireEvent.change(find, { target: { value: 'Repeat SHORT' } });
    expect(found().map(k => k.textContent)).toEqual(['Repeat short scenes']);
    fireEvent.change(find, { target: { value: 'screen' } });
    expect(found().map(k => k.textContent)).toContain('Corner');
    fireEvent.change(find, { target: { value: 'qqq' } });
    expect(found()).toEqual([]);
    expect(document.querySelector('[data-nothing]')).not.toBeNull();
    // A page's own button ends the search.
    openPage('Keys');
    expect(find).toHaveValue('');
    expect(document.querySelector('[data-miss], [data-nothing]')).toBeNull();
    expect(cards()).toEqual(['Hotkeys']);
  });

  it('keeps the build and driver names when their field is left', async () => {
    await renderAppSettings({ build_label: 'v1' });
    const build = screen.getByRole('textbox', { name: 'Build' });
    fireEvent.blur(build);
    expect(apiMock.setBuildLabel).not.toHaveBeenCalled();
    fireEvent.change(build, { target: { value: 'v2' } });
    fireEvent.blur(build);
    const driver = screen.getByRole('textbox', { name: 'Driver' });
    fireEvent.change(driver, { target: { value: '581.29' } });
    fireEvent.blur(driver);
    await flush();
    expect(apiMock.setBuildLabel).toHaveBeenCalledWith('v2');
    expect(apiMock.setDriverLabel).toHaveBeenCalledWith('581.29');
  });
});

describe('AppSettings frame source', () => {
  it('goes from PresentMon to the window title and back without losing the path', async () => {
    await renderAppSettings({
      config: { ...makeAppState().config, presentmon_exe: 'C:/PresentMon.exe' },
    }, 'Troubleshooting');
    const trigger = screen.getByRole('button', { name: 'Frame times from' });
    expect(trigger.textContent).toContain('PresentMon (every frame)');
    fireEvent.click(trigger);
    fireEvent.click(screen.getByRole('option', { name: 'Window title (coarse)' }));
    await flush();
    expect(trigger.textContent).toContain('Window title (coarse)');
    fireEvent.click(trigger);
    fireEvent.click(screen.getByRole('option', { name: 'PresentMon (every frame)' }));
    await flush();
    expect(trigger.textContent).toContain('PresentMon (every frame)');
    expect(kvRow('PresentMon exe').querySelector('input')).toHaveValue('C:/PresentMon.exe');
    expect(apiMock.saveAppConfig).not.toHaveBeenCalled();
  });
});

describe('AppSettings numeric fields', () => {
  it('clamps on commit and reverts empty or invalid drafts', async () => {
    await renderAppSettings();
    const multInput = kvRow('A stutter is').querySelector('input');
    if (!multInput) throw new Error('no input in the stutter row');
    expect(multInput).toHaveValue(2);
    // Below the minimum clamps up on commit.
    fireEvent.change(multInput, { target: { value: '0.5' } });
    fireEvent.blur(multInput);
    expect(multInput).toHaveValue(1.1);
    // An empty draft reverts to the last committed value.
    fireEvent.change(multInput, { target: { value: '' } });
    fireEvent.blur(multInput);
    expect(multInput).toHaveValue(1.1);
    // Nor is anything sent at once.
    expect(apiMock.saveAppConfig).not.toHaveBeenCalled();
  });

  it('shows the benchmark duration in rounded minutes and commits min × 60', async () => {
    await renderAppSettings({
      config: { ...makeAppState().config, benchmark_duration_s: 120 },
    });
    const row = kvRow('Length');
    const input = row.querySelector('input');
    if (!input) throw new Error('no input in the Length row');
    expect(input).toHaveValue(2);
    fireEvent.change(input, { target: { value: '3' } });
    fireEvent.blur(input);
    expect(input).toHaveValue(3);
    expect(apiMock.saveAppConfig).not.toHaveBeenCalled();
  });
});

describe('AppSettings VRAM adapter auto-detect', () => {
  const adapters = [
    { index: 0, name: 'NVIDIA GeForce RTX 4080', dedicated_vram_mb: 16384 },
    { index: 1, name: 'Intel UHD Graphics', dedicated_vram_mb: 0 },
  ];

  it('shows "Auto-detect" selected and the auto-pick blurb while the toggle is on', async () => {
    apiMock.listAdapters.mockResolvedValue(adapters);
    await renderAppSettings({
      config: { ...makeAppState().config, auto_detect_vram_adapter: true, vram_adapter_index: 0 },
    }, 'Troubleshooting');
    expect(screen.getByRole('button', { name: 'GPU for VRAM readings' })).toHaveTextContent(
      'Auto-detect',
    );
    expect(screen.getByText(/takes the one with the most/)).toBeInTheDocument();
  });

  it('picking an adapter turns auto-detect off and pins the index', async () => {
    apiMock.listAdapters.mockResolvedValue(adapters);
    await renderAppSettings({
      config: { ...makeAppState().config, auto_detect_vram_adapter: true, vram_adapter_index: 0 },
    }, 'Troubleshooting');
    fireEvent.click(screen.getByRole('button', { name: 'GPU for VRAM readings' }));
    fireEvent.click(within(kvRow('GPU for VRAM readings')).getByRole('option', { name: /Intel UHD Graphics/ }));
    expect(screen.getByRole('button', { name: 'GPU for VRAM readings' })).toHaveTextContent(
      'Intel UHD Graphics',
    );
    expect(screen.queryByText(/takes the one with the most/)).toBeNull();
    await saved();
    expect(apiMock.saveAppConfig).toHaveBeenCalledWith(
      expect.objectContaining({ vram_adapter_index: 1, auto_detect_vram_adapter: false }),
    );
  });

  it('picking "Auto-detect" after a manual pick turns the toggle back on', async () => {
    apiMock.listAdapters.mockResolvedValue(adapters);
    await renderAppSettings({
      config: { ...makeAppState().config, auto_detect_vram_adapter: false, vram_adapter_index: 1 },
    }, 'Troubleshooting');
    expect(screen.getByRole('button', { name: 'GPU for VRAM readings' })).toHaveTextContent(
      'Intel UHD Graphics',
    );
    fireEvent.click(screen.getByRole('button', { name: 'GPU for VRAM readings' }));
    fireEvent.click(within(kvRow('GPU for VRAM readings')).getByRole('option', { name: 'Auto-detect' }));
    expect(screen.getByText(/takes the one with the most/)).toBeInTheDocument();
    await saved();
    expect(apiMock.saveAppConfig).toHaveBeenCalledWith(
      expect.objectContaining({ vram_adapter_index: 0, auto_detect_vram_adapter: true }),
    );
  });
});

describe('AppSettings companion plugins', () => {
  it('offers install when the game folder is known and mirrors the plugin dir into the draft', async () => {
    const fresh = makeAppState({
      config: {
        ...makeAppState().config,
        vicehook_plugin_dir: 'C:/plugins/natives',
        kerosene_addon_dir: 'C:/addons/control',
      },
    });
    apiMock.installCompanionPlugin.mockResolvedValue(fresh);
    apiMock.pluginStatus
      .mockResolvedValueOnce(makePluginStatus())
      .mockResolvedValue(
        makePluginStatus({
          natives: {
            installed: true,
            asi_path: 'C:/plugins/natives/ViceBenchNatives.asi',
            // A fresh install re-verifies the hash right after the write.
            verified: true,
          },
        }),
      );
    await renderAppSettings({}, 'Game and plugins');
    expect(screen.getByText('C:/games/coming soon')).toBeInTheDocument();
    // Both plugin rows render; scope the assertions to the natives row.
    const nativesRow = kvRow('ViceBenchNatives');
    expect(within(nativesRow).getByText('Not Installed')).toBeInTheDocument();
    fireEvent.click(within(nativesRow).getByRole('button', { name: 'Download & Install' }));
    await flush();
    expect(apiMock.installCompanionPlugin).toHaveBeenCalledWith('natives');
    // The backend's plugin-dir fill-in shows up in the Paths rows immediately.
    expect(kvRow('ViceBenchNatives plugin dir').querySelector('input')).toHaveValue(
      'C:/plugins/natives',
    );
    // Status refreshed after the install → the pill flips to Installed.
    expect(apiMock.pluginStatus).toHaveBeenCalledTimes(2);
    expect(within(nativesRow).getByText('Installed')).toBeInTheDocument();
    expect(within(nativesRow).queryByRole('button', { name: 'Download & Install' })).toBeNull();
  });

  it('offers an update for a plugin from another version', async () => {
    apiMock.pluginStatus.mockResolvedValue(
      makePluginStatus({
        natives: { installed: true, asi_path: 'C:/mods/ViceBenchNatives.asi', verified: false },
      }),
    );
    await renderAppSettings({}, 'Game and plugins');
    const row = kvRow('ViceBenchNatives');
    expect(within(row).getByText('Needs Updating')).toBeInTheDocument();
    fireEvent.click(within(row).getByRole('button', { name: 'Update' }));
    await flush();
    expect(apiMock.installCompanionPlugin).toHaveBeenCalledWith('natives');
  });

  it('installs both companion plugins in one click and mirrors the dirs into the draft', async () => {
    // The bundled install is the fast path: ONE call installs both plugins,
    // and the backend's plugin-dir fill-ins for the successes land in the
    // Paths rows immediately (same draft merge as the single install). The
    // backend's summary notify (0/1/2 failures) arrives as a telemetry toast,
    // so no extra toast is pushed here.
    const fresh = makeAppState({
      config: {
        ...makeAppState().config,
        vicehook_plugin_dir: 'C:/plugins/natives',
        kerosene_addon_dir: 'C:/addons/control',
      },
    });
    apiMock.installAllCompanionPlugins.mockResolvedValue(fresh);
    await renderAppSettings({}, 'Game and plugins');
    fireEvent.click(screen.getByRole('button', { name: 'Install everything' }));
    await flush();
    expect(apiMock.installAllCompanionPlugins).toHaveBeenCalledTimes(1);
    // The backend's plugin-dir fill-ins show up in the Paths rows immediately.
    expect(kvRow('ViceBenchNatives plugin dir').querySelector('input')).toHaveValue(
      'C:/plugins/natives',
    );
    expect(kvRow('Kerosene addon dir').querySelector('input')).toHaveValue('C:/addons/control');
  });

  it('hides the install button when the game folder is not found', async () => {
    apiMock.pluginStatus.mockResolvedValue(
      makePluginStatus({ game_dir: null, game_dir_source: null }),
    );
    await renderAppSettings({}, 'Game and plugins');
    // Both rows report the missing folder; neither offers an install button.
    expect(screen.getAllByText('Game Folder Not Found')).toHaveLength(2);
    expect(screen.queryAllByRole('button', { name: 'Download & Install' })).toHaveLength(0);
  });

  it("describes a launcher-config discovery generically instead of naming VODKA", async () => {
    apiMock.pluginStatus.mockResolvedValue(makePluginStatus({ game_dir_source: 'launcher config' }));
    await renderAppSettings({}, 'Game and plugins');
    expect(screen.getByText("Found via the layer's launcher config.")).toBeInTheDocument();
    expect(screen.queryByText("Found via VODKA's launcher config.")).toBeNull();
  });

  it('surfaces a failed plugin_status fetch as an error toast instead of going silent', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.pluginStatus.mockRejectedValue(new Error('status check failed'));
    await renderAppSettings({}, 'Game and plugins');
    await flush();
    expect(screen.getByText('status check failed')).toBeInTheDocument();
    expect(document.querySelector('.toast.error')).not.toBeNull();
    errorSpy.mockRestore();
  });
});

describe('AppSettings setup check', () => {
  const start = async (rows: CheckRow[]) => {
    apiMock.checkSetup.mockResolvedValue({ rows });
    await renderAppSettings({}, 'Troubleshooting');
    // Not before it's asked for: it tries things out in the game.
    expect(apiMock.checkSetup).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Check it' }));
    await flush();
  };

  it('says that everything works', async () => {
    await start([works]);
    expect(screen.getByText('Everything works')).toBeInTheDocument();
    expect(screen.getByText('Darner, in D:/Darner')).toBeInTheDocument();
  });

  it('counts what is wrong, fixes it, and checks again', async () => {
    await start([works, refused]);
    expect(screen.getByText('1 thing doesn’t work')).toBeInTheDocument();
    apiMock.allowFrameTimes.mockResolvedValue(null);
    apiMock.checkSetup.mockResolvedValue({ rows: [works, { ...refused, state: 'Warn', says: 'Sign in again.', fix: null }] });
    fireEvent.click(screen.getByRole('button', { name: 'Allow it' }));
    await flush();
    expect(apiMock.allowFrameTimes).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(screen.getByText('It works, and 1 thing could be better')).toBeInTheDocument());
    expect(screen.queryByRole('button', { name: 'Allow it' })).toBeNull();
  });

  it('says why a fix did not happen, and keeps the button', async () => {
    await start([refused]);
    apiMock.allowFrameTimes.mockRejectedValue('Nothing changed.');
    fireEvent.click(screen.getByRole('button', { name: 'Allow it' }));
    await flush();
    expect(screen.getByText('Nothing changed.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Allow it' })).toBeEnabled();
    expect(apiMock.checkSetup).toHaveBeenCalledTimes(1);
  });

  it('goes to where a layer is picked', async () => {
    await start([{ id: 'Layer', state: 'Bad', says: 'No layer picked.', fix: 'PickLayer' }]);
    fireEvent.click(screen.getByRole('button', { name: 'Pick a layer' }));
    await flush();
    expect(screen.getByRole('button', { name: 'Game and plugins' })).toHaveAttribute('aria-pressed', 'true');
  });
});

describe('AppSettings problem report', () => {
  it('shows the text, takes changes, and copies it on the way to GitHub', async () => {
    const writeText = vi.fn(() => Promise.resolve());
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    apiMock.problemReport.mockResolvedValue('all of it');
    await renderAppSettings({}, 'Troubleshooting');
    fireEvent.click(screen.getByRole('button', { name: 'Make a report' }));
    await flush();
    const text = screen.getByRole('textbox', { name: 'Problem report' });
    expect(text).toHaveValue('all of it');
    fireEvent.change(text, { target: { value: 'most of it' } });
    fireEvent.click(screen.getByRole('button', { name: 'Copy it and open GitHub' }));
    await flush();
    expect(writeText).toHaveBeenCalledWith('most of it');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  });
});

describe('AppSettings Kerosene', () => {
  it('offers install when the mods folder is known and installs on click', async () => {
    // First status call (on mount): not installed, mods folder known → the
    // install button shows. After install: installed → pill flips, button gone.
    apiMock.keroseneStatus
      .mockResolvedValueOnce(
        makeKeroseneStatus({
          installed: false,
          asi_path: null,
          dll_installed: false,
          dll_path: null,
        }),
      )
      .mockResolvedValue(makeKeroseneStatus());
    apiMock.installKerosene.mockResolvedValue(makeAppState());
    await renderAppSettings({}, 'Game and plugins');
    const keroseneRow = kvRow('Kerosene');
    expect(within(keroseneRow).getByText('Not Installed')).toBeInTheDocument();
    fireEvent.click(within(keroseneRow).getByRole('button', { name: 'Download & Install' }));
    await flush();
    expect(apiMock.installKerosene).toHaveBeenCalledTimes(1);
    // Status refreshed after the install → pill flips to Installed, button gone.
    expect(apiMock.keroseneStatus).toHaveBeenCalledTimes(2);
    const afterRow = kvRow('Kerosene');
    expect(within(afterRow).getByText('Installed')).toBeInTheDocument();
    expect(within(afterRow).queryByRole('button', { name: 'Download & Install' })).toBeNull();
  });

  it('is not all set when nothing loads the plugins', async () => {
    apiMock.keroseneStatus.mockResolvedValue(makeKeroseneStatus({ dll_installed: false }));
    await renderAppSettings({}, 'Game and plugins');
    expect(screen.queryByText('All Set')).toBeNull();
    const row = kvRow('Kerosene');
    expect(within(row).getByText('Loader Missing')).toBeInTheDocument();
    expect(within(row).getByRole('button', { name: 'Download & Install' })).toBeInTheDocument();
  });

  it('hides the install button when the mods folder is not found', async () => {
    apiMock.keroseneStatus.mockResolvedValue(
      makeKeroseneStatus({
        mods_dir: null,
        installed: false,
        asi_path: null,
        dll_installed: false,
        dll_path: null,
      }),
    );
    await renderAppSettings({}, 'Game and plugins');
    const keroseneRow = kvRow('Kerosene');
    expect(within(keroseneRow).getByText('Game Folder Not Found')).toBeInTheDocument();
    expect(within(keroseneRow).queryByRole('button', { name: 'Download & Install' })).toBeNull();
  });

  it('surfaces a failed kerosene_status fetch as an error toast instead of going silent', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.keroseneStatus.mockRejectedValue(new Error('kerosene check failed'));
    await renderAppSettings({}, 'Game and plugins');
    await flush();
    expect(screen.getByText('kerosene check failed')).toBeInTheDocument();
    expect(document.querySelector('.toast.error')).not.toBeNull();
    errorSpy.mockRestore();
  });
});

describe('AppSettings PresentMon', () => {
  it('offers install when not installed and installs on click', async () => {
    // First status call (on mount): not installed → the install button
    // shows. After install: installed → pill flips, button gone.
    apiMock.presentmonStatus
      .mockResolvedValueOnce(
        makePresentMonStatus({ installed: false, exe_path: 'C:/VIceBench/presentmon/PresentMon.exe' }),
      )
      .mockResolvedValue(makePresentMonStatus());
    apiMock.installPresentmon.mockResolvedValue(makeAppState());
    await renderAppSettings({}, 'Game and plugins');
    const presentMonRow = kvRow('PresentMon');
    expect(within(presentMonRow).getByText('Not Installed')).toBeInTheDocument();
    fireEvent.click(within(presentMonRow).getByRole('button', { name: 'Download & Install' }));
    await flush();
    expect(apiMock.installPresentmon).toHaveBeenCalledTimes(1);
    // Status refreshed after the install → pill flips to Installed, button gone.
    expect(apiMock.presentmonStatus).toHaveBeenCalledTimes(2);
    const afterRow = kvRow('PresentMon');
    expect(within(afterRow).getByText('Installed')).toBeInTheDocument();
    expect(within(afterRow).queryByRole('button', { name: 'Download & Install' })).toBeNull();
  });

  it('surfaces a failed presentmon_status fetch as an error toast instead of going silent', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.presentmonStatus.mockRejectedValue(new Error('presentmon check failed'));
    await renderAppSettings({}, 'Game and plugins');
    await flush();
    expect(screen.getByText('presentmon check failed')).toBeInTheDocument();
    expect(document.querySelector('.toast.error')).not.toBeNull();
    errorSpy.mockRestore();
  });
});

describe('AppSettings HUD tiles', () => {
  it('moves tiles by dragging or with the arrow keys, and shows and hides them', async () => {
    await renderAppSettings({
      config: {
        ...makeAppState().config,
        hud: {
          corner: 'BottomRight',
          opacity: 0.8,
          scale: 1,
          show_graphics: true,
          tiles: [
            { id: 'Fps', visible: true },
            { id: 'Frame', visible: false },
          ],
        },
      },
    }, 'HUD');
    apiMock.saveAppConfig.mockImplementation(async (config: AppState['config']) => makeAppState({ config }));
    const order = () => screen.getAllByRole('button', { name: /^Move / }).map(b => b.getAttribute('aria-label')?.split(':')[0]);
    expect(order()).toEqual(['Move FPS', 'Move Frame time']);
    const data = { setData: () => {}, setDragImage: () => {}, effectAllowed: '' };
    fireEvent.dragStart(screen.getByRole('button', { name: /^Move Frame time/ }), { dataTransfer: data });
    const fps = kvRow('FPS');
    fireEvent.dragOver(fps, { dataTransfer: data });
    fireEvent.drop(fps, { dataTransfer: data });
    expect(order()).toEqual(['Move Frame time', 'Move FPS']);
    fireEvent.keyDown(screen.getByRole('button', { name: /^Move Frame time/ }), { key: 'ArrowDown' });
    expect(order()).toEqual(['Move FPS', 'Move Frame time']);
    // At the end already.
    fireEvent.keyDown(screen.getByRole('button', { name: /^Move Frame time/ }), { key: 'ArrowDown' });
    expect(order()).toEqual(['Move FPS', 'Move Frame time']);
    fireEvent.click(screen.getByLabelText('Show the Frame time tile'));
    await saved();
    expect(apiMock.saveAppConfig.mock.calls[0][0].hud.tiles).toEqual([
      { id: 'Fps', visible: true },
      { id: 'Frame', visible: true },
    ]);
  });
});

describe('AppSettings save', () => {
  it('sends the changes on top of the config in effect, and no hotkey as null', async () => {
    const fresh = makeAppState({
      config: {
        ...makeAppState().config,
        layer_roots: { vodka: 'C:/saved/vodka' },
        runner: 'vodka',
        recording_hotkey: 'F10',
      },
      runner: { pick: 'vodka', auto: 'vodka', options: RUNNER_OPTIONS },
    });
    apiMock.saveAppConfig.mockResolvedValue(fresh);
    await renderAppSettings({
      config: { ...makeAppState().config, recording_hotkey: 'Slash', runner: 'vodka' },
      runner: { pick: 'vodka', auto: 'vodka', options: RUNNER_OPTIONS },
    });
    // Edit the draft: a path and a hotkey that's turned off.
    fireEvent.change(kvRow('VODKA Continued folder').querySelector('input')!, {
      target: { value: 'C:/saved/vodka' },
    });
    openPage('Keys');
    fireEvent.click(screen.getByRole('button', { name: 'Turn off Record a scene' }));
    await saved();
    expect(apiMock.saveAppConfig).toHaveBeenCalledWith(
      expect.objectContaining({
        layer_roots: expect.objectContaining({ vodka: 'C:/saved/vodka' }),
        runner: 'vodka',
        // Off is null on the wire.
        recording_hotkey: null,
      }),
    );
    // The fresh state lands in the store and the inputs.
    expect(screen.getByText('Test CPU')).toBeInTheDocument();
  });
});

describe('AppSettings saving by itself', () => {
  const echo = async (config: AppState['config']) => makeAppState({ config });

  it('saves a switch right away, and undoes it', async () => {
    apiMock.saveAppConfig.mockImplementation(echo);
    await renderAppSettings();
    const box = () => screen.getByLabelText('Show the graphics pills');
    const was = (box() as HTMLInputElement).checked;
    fireEvent.click(box());
    await saved();
    expect(screen.getByText('Saved')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Undo' }));
    await saved(2);
    expect((box() as HTMLInputElement).checked).toBe(was);
    expect(screen.getByText('Changed back')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Undo' })).toBeNull();
  });

  it('keeps a change that could not be saved, and tries again', async () => {
    const quiet = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.saveAppConfig.mockRejectedValueOnce(new Error('disk full'));
    await renderAppSettings();
    const box = () => screen.getByLabelText('Show the graphics pills') as HTMLInputElement;
    const was = box().checked;
    fireEvent.click(box());
    await saved();
    expect(screen.getByText('Not saved')).toBeInTheDocument();
    expect(box().checked).toBe(!was);
    apiMock.saveAppConfig.mockImplementation(echo);
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await saved(2);
    expect(box().checked).toBe(!was);
    quiet.mockRestore();
  });

  it('saves what was typed when the tab is left', async () => {
    apiMock.saveAppConfig.mockImplementation(echo);
    const { unmount } = await renderAppSettings();
    const input = kvRow('VODKA Continued folder').querySelector('input')!;
    input.focus();
    fireEvent.change(input, { target: { value: 'C:/typed' } });
    unmount();
    expect(apiMock.saveAppConfig).toHaveBeenCalledWith(
      expect.objectContaining({ layer_roots: expect.objectContaining({ vodka: 'C:/typed' }) }),
    );
  });
});

describe('AppSettings internal deep-links', () => {
  it('the runner card links to the Paths card when no layer is detected', async () => {
    // Default fixture: runner.auto null → "Still looking" branch.
    await renderAppSettings({}, 'Game and plugins');
    expect(
      screen.getByText(/Still looking\. Start the game and it’s found right away, or choose its folder in/),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Paths' }));
    await flush();
    // Already on the app tab: the jump lands on the Paths card with a flash.
    const card = document.querySelector('[data-focus-card="paths"]');
    expect(card).not.toBeNull();
    expect(card).toHaveClass('focus-flash');
  });

  it('the plugins card links to the Paths card when the game folder is not found', async () => {
    apiMock.pluginStatus.mockResolvedValue(
      makePluginStatus({ game_dir: null, game_dir_source: null }),
    );
    // A detected layer keeps the runner card's link out, so the only "Paths"
    // link is the plugins card's.
    await renderAppSettings({ runner: { pick: null, auto: 'vodka', options: RUNNER_OPTIONS } }, 'Game and plugins');
    fireEvent.click(screen.getByRole('button', { name: 'Paths' }));
    await flush();
    const card = document.querySelector('[data-focus-card="paths"]');
    expect(card).not.toBeNull();
    expect(card).toHaveClass('focus-flash');
  });

  it('marks the plugin a link asked for, with Install everything ready', async () => {
    function Jump() {
      const { focusAppSettings } = useStore();
      return <button onClick={() => focusAppSettings('plugins', 'plugin-kerosene')}>jump</button>;
    }
    render(
      <StoreProvider>
        <Jump />
        <AppSettings />
      </StoreProvider>,
    );
    await flush();
    fireEvent.click(screen.getByRole('button', { name: 'jump' }));
    await flush();
    expect(kvRow('Kerosene')).toHaveClass('focus-row');
    expect(kvRow('ViceBenchNatives')).not.toHaveClass('focus-row');
    expect(screen.getByRole('button', { name: 'Install everything' })).toHaveFocus();
  });

  it('opens Advanced paths for a link to a plugin folder', async () => {
    function Jump() {
      const { focusAppSettings } = useStore();
      return <button onClick={() => focusAppSettings('paths', 'natives')}>jump</button>;
    }
    apiMock.getState.mockResolvedValue(makeAppState());
    render(
      <StoreProvider>
        <Jump />
        <AppSettings />
      </StoreProvider>,
    );
    await flush();
    const row = kvRow('ViceBenchNatives plugin dir');
    expect(row.closest('.collapsed')).not.toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'jump' }));
    await flush();
    expect(row.closest('.collapsed')).toBeNull();
    expect(row.querySelector('input')).toHaveFocus();
  });
});

describe('AppSettings getting-started card', () => {
  // The card is the inverse of the banner's ✕: it only exists while the
  // banner is dismissed, and brings it back via reopen_onboarding.
  it('is hidden while the banner is still showing', async () => {
    await renderAppSettings({}, 'Troubleshooting');
    expect(screen.queryByText('Getting started')).not.toBeInTheDocument();
  });

  it('brings the dismissed checklist back via reopen_onboarding', async () => {
    apiMock.reopenOnboarding.mockResolvedValue(
      makeAppState({ config: { ...makeAppState().config, onboarding_dismissed: false } }),
    );
    await renderAppSettings({
      config: { ...makeAppState().config, onboarding_dismissed: true },
    }, 'Troubleshooting');
    expect(screen.getByText('Getting started')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Show the checklist' }));
    await flush();
    expect(apiMock.reopenOnboarding).toHaveBeenCalledTimes(1);
    // The fresh state lands in the store: the banner is back, the card is not.
    expect(screen.queryByText('Getting started')).not.toBeInTheDocument();
  });
});

describe('AppSettings command failures', () => {
  // Command-level `Err` never reaches the telemetry toast slot, so each
  // catch must surface its own toast — otherwise the failure is silent.
  it('surfaces a failed plugin_status refresh as an error toast', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.pluginStatus.mockRejectedValue(new Error('plugin status boom'));
    await renderAppSettings();
    expect(screen.getByText('plugin status boom')).toBeInTheDocument();
    expect(document.querySelector('.toast.error')).not.toBeNull();
    errorSpy.mockRestore();
  });

  it('surfaces a failed pick_folder as an error toast', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.pickFolder.mockRejectedValue(new Error('folder picker boom'));
    await renderAppSettings();
    const row = kvRow('VODKA Continued folder');
    fireEvent.click(within(row).getByRole('button', { name: 'Browse…' }));
    await flush();
    expect(screen.getByText('folder picker boom')).toBeInTheDocument();
    expect(document.querySelector('.toast.error')).not.toBeNull();
    errorSpy.mockRestore();
  });

  it('surfaces a failed pick_file as an error toast', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.pickFile.mockRejectedValue(new Error('file picker boom'));
    await renderAppSettings();
    const row = kvRow('Target exe');
    fireEvent.click(within(row).getByRole('button', { name: 'Browse…' }));
    await flush();
    expect(screen.getByText('file picker boom')).toBeInTheDocument();
    expect(document.querySelector('.toast.error')).not.toBeNull();
    errorSpy.mockRestore();
  });
});

describe('AppSettings hotkeys', () => {
  it('takes the next key pressed, and says when it does two things', async () => {
    await renderAppSettings({
      config: { ...makeAppState().config, recording_hotkey: 'Slash', hud_hotkey: null },
    }, 'Keys');
    const hud = screen.getByRole('button', { name: 'Show the HUD: off' });
    fireEvent.click(hud);
    // On its own, not a hotkey: keeps waiting.
    fireEvent.keyDown(hud, { code: 'ShiftLeft', key: 'Shift' });
    expect(hud).toHaveTextContent('Press a key…');
    fireEvent.keyDown(hud, { code: 'Slash', key: '/' });
    expect(hud).toHaveTextContent('/');
    expect(screen.getByText(/Also used for Record a scene\./)).toBeInTheDocument();
    fireEvent.click(hud);
    fireEvent.keyDown(hud, { code: 'F9', key: 'F9' });
    expect(hud).toHaveTextContent('F9');
    expect(screen.queryByText(/Also used for/)).toBeNull();
    // Escape changes nothing.
    fireEvent.click(hud);
    fireEvent.keyDown(hud, { code: 'Escape', key: 'Escape' });
    expect(hud).toHaveTextContent('F9');
  });
});
