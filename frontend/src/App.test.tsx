// @vitest-environment jsdom
/**
 * App — shell smoke test. The store is real (StoreProvider ships inside App)
 * with the api module and both listen streams stubbed, so the whole shell
 * boots once against a fixture AppState: brand + tablist render, the default
 * tab is the dashboard, clicking a tab swaps the panel, arrow keys walk the
 * tablist, the setup hint jumps to App settings, and a failed bootstrap
 * surfaces the error banner with a working Retry.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import { makeAppState } from './test-fixtures';
import App from './App';

const { apiMock, listenMock, onboardingThrows } = vi.hoisted(() => ({
  apiMock: {
    getState: vi.fn(),
    pluginStatus: vi.fn(),
    keroseneStatus: vi.fn(),
    presentmonStatus: vi.fn(),
    checkContracts: vi.fn(),
    listAdapters: vi.fn(),
    takeOpenedScenes: vi.fn(),
  },
  listenMock: vi.fn(),
  // Flipped by the error-boundary test below; false renders exactly what the
  // real component renders for a null `onboarding` (nothing), so every other
  // test here is unaffected.
  onboardingThrows: { value: false },
}));

vi.mock('./lib/api', () => ({ api: apiMock }));
vi.mock('@tauri-apps/api/event', () => ({ listen: listenMock }));
// The dashboard/app-settings footers render DonateLink; stub the opener.
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: vi.fn(() => Promise.resolve()) }));
vi.mock('./components/OnboardingBanner', () => ({
  OnboardingBanner: () => {
    if (onboardingThrows.value) throw new Error('onboarding banner exploded');
    return null;
  },
}));

// History is only used to exercise the error boundary's tab reset, so stub it
// with a controllable throw (the flag is reset in beforeEach). No existing test
// navigates to History, so this mock is inert for them.
const { historyThrow } = vi.hoisted(() => ({ historyThrow: { current: false } }));
vi.mock('./tabs/History', () => ({
  History: () => {
    if (historyThrow.current) throw new Error('history boom');
    return <div>History tab content</div>;
  },
}));

/** Flush pending promise chains (bootstrap, mount fetches) under act. */
async function flush() {
  await act(async () => {
    await Promise.resolve();
  });
}

beforeEach(() => {
  for (const fn of Object.values(apiMock)) fn.mockReset();
  apiMock.getState.mockResolvedValue(makeAppState());
  apiMock.takeOpenedScenes.mockResolvedValue([]);
  apiMock.pluginStatus.mockResolvedValue({
    game_dir: null,
    game_dir_source: null,
    natives: { installed: false, asi_path: null },
    control: { installed: false, asi_path: null },
  });
  // Same "nothing set up" fixture as pluginStatus: no game folder found, so the
  // Kerosene row reports the missing folder and offers no install button.
  apiMock.keroseneStatus.mockResolvedValue({
    mods_dir: null,
    installed: false,
    asi_path: null,
    dll_installed: false,
    dll_path: null,
  });
  // Same "nothing set up" fixture: PresentMon not found anywhere, install
  // target path shown instead.
  apiMock.presentmonStatus.mockResolvedValue({
    installed: false,
    exe_path: 'C:\\VIceBench\\presentmon\\PresentMon.exe',
  });
  // Same "nothing set up" fixture: no layer in effect, so the contract check
  // reports the missing setup as a failed row rather than an error.
  apiMock.checkContracts.mockResolvedValue({
    runner: null,
    root: null,
    rows: [
      {
        check: 'Layer in effect',
        expected: 'a picked or auto-detected install folder',
        ok: false,
        detail: 'No layer picked and none found — pick a layer and set its folder in Paths.',
      },
    ],
    all_ok: false,
  });
  apiMock.listAdapters.mockResolvedValue([]);
  listenMock.mockReset();
  listenMock.mockResolvedValue(() => {});
  historyThrow.current = false;
});

describe('App shell', () => {
  it('renders the brand, the six tabs and the dashboard by default', async () => {
    render(<App />);
    await flush();
    // The brand glyph is a child span; the div's text is "VIceBench".
    expect(document.querySelector('.brand')?.textContent).toBe('VIceBench');
    expect(screen.getAllByRole('tab')).toHaveLength(6);
    for (const label of ['Dashboard', 'Scenes', 'History', 'Tests', 'Game settings', 'App settings']) {
      expect(screen.getByRole('tab', { name: label })).toBeInTheDocument();
    }
    expect(screen.getByRole('tab', { name: 'Dashboard' })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByRole('tabpanel')).toHaveAttribute('aria-labelledby', 'tab-dashboard');
    // The dashboard tab's content is live.
    expect(screen.getByRole('button', { name: 'Start benchmark' })).toBeInTheDocument();
  });

  it('reports the window status once bootstrapped', async () => {
    render(<App />);
    await flush();
    // The fixture is not attached to a window.
    expect(screen.getByText('Game not running')).toBeInTheDocument();
  });

  it('switches tabs and swaps the panel', async () => {
    render(<App />);
    await flush();
    fireEvent.click(screen.getByRole('tab', { name: 'App settings' }));
    expect(screen.getByRole('tab', { name: 'App settings' })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByRole('tab', { name: 'Dashboard' })).toHaveAttribute('aria-selected', 'false');
    expect(screen.getByRole('tabpanel')).toHaveAttribute('aria-labelledby', 'tab-app');
    expect(screen.getByText('Your hardware')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Start benchmark' })).toBeNull();
  });

  it('walks the tablist with arrow keys', async () => {
    render(<App />);
    await flush();
    fireEvent.keyDown(screen.getByRole('tablist', { name: 'Sections' }), { key: 'ArrowRight' });
    expect(screen.getByRole('tab', { name: 'Scenes' })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByRole('tabpanel')).toHaveAttribute('aria-labelledby', 'tab-scenes');
  });

  it('jumps to App settings from the setup hint', async () => {
    render(<App />);
    await flush();
    // No layer folder detected → the first-run hint is up.
    expect(screen.getByRole('button', { name: 'Choose the folder' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Choose the folder' }));
    expect(screen.getByRole('tab', { name: 'App settings' })).toHaveAttribute('aria-selected', 'true');
    expect(screen.getByText('Your hardware')).toBeInTheDocument();
    // The deep-link lands on the Paths card with a one-shot flash. No layer is
    // detected, so there's no row to focus — the card itself is the target.
    const card = document.querySelector('[data-focus-card="paths"]');
    expect(card).not.toBeNull();
    expect(card).toHaveClass('focus-flash');
  });

  it('the setup hint focuses the detected layer\'s own folder row', async () => {
    // A layer is detected (auto = vodka) but its settings.ini isn't found yet,
    // so the hint is up and the jump is layer-aware: vodka's row.
    apiMock.getState.mockResolvedValue(
      makeAppState({
        runner: { pick: null, auto: 'vodka', options: [{ id: 'vodka', display_name: 'VODKA', blurb: '' }] },
      }),
    );
    render(<App />);
    await flush();
    expect(screen.getByRole('button', { name: 'Choose the folder' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Choose the folder' }));
    const row = document.querySelector('[data-focus-row="vodka"]');
    expect(row).not.toBeNull();
    // The row's input is focused so the folder can be typed/pasted straight in.
    expect(row?.querySelector('input')).toBe(document.activeElement);
  });

  it('surfaces a failed bootstrap with a working Retry', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    apiMock.getState
      .mockRejectedValueOnce(new Error('backend offline'))
      .mockResolvedValue(makeAppState());
    render(<App />);
    await flush();
    expect(screen.getByRole('alert')).toBeInTheDocument();
    expect(screen.getByText('Could not load VIceBench state — backend offline')).toBeInTheDocument();
    // Every tab renders null while !ready — no silent blank.
    expect(screen.queryByRole('button', { name: 'Start benchmark' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    await flush();
    expect(apiMock.getState).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.getByRole('button', { name: 'Start benchmark' })).toBeInTheDocument();
    errorSpy.mockRestore();
  });

  it('a throw in the topbar/onboarding area shows its own fallback without blanking the tab content', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    onboardingThrows.value = true;
    render(<App />);
    await flush();
    expect(screen.getByRole('alert')).toBeInTheDocument();
    expect(screen.getByText('Something went wrong')).toBeInTheDocument();
    // The tab content (main) is a separate boundary — still live.
    expect(screen.getByRole('button', { name: 'Start benchmark' })).toBeInTheDocument();
    // The rail (brand + tab nav) is its own boundary too, separate from the
    // topbar/onboarding area that threw — the redesign splits chrome and
    // navigation into independent regions, so a crash in one doesn't take
    // the other down with it. The tabs stay usable even while the onboarding
    // banner's fallback is showing.
    expect(screen.queryAllByRole('tab')).toHaveLength(6);
    onboardingThrows.value = false;
    errorSpy.mockRestore();
  });

  it('resets the error boundary when the tab changes, without needing "Try again"', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    historyThrow.current = true;
    render(<App />);
    await flush();
    // Navigate to the throwing History tab: the boundary catches the render
    // throw and shows the fallback panel.
    fireEvent.click(screen.getByRole('tab', { name: 'History' }));
    expect(screen.getByRole('alert')).toBeInTheDocument();
    expect(screen.getByText('Something went wrong')).toBeInTheDocument();
    // Switch to another tab WITHOUT clicking "Try again".
    fireEvent.click(screen.getByRole('tab', { name: 'App settings' }));
    // The boundary is keyed by the active tab, so switching remounts it fresh:
    // the new tab renders and the stale fallback is gone. Pre-fix (no key) the
    // caught error's state survives the tab change and the fallback persists.
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.getByText('Your hardware')).toBeInTheDocument();
    errorSpy.mockRestore();
  });
});
