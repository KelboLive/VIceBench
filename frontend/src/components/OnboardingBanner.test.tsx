// @vitest-environment jsdom
/**
 * OnboardingBanner — the "getting started" strip (the step count is whatever
 * the backend sends; the fixture below is a sample set): step navigation (valid
 * tabs only), the "Next step" button, the "N of M done" progress readout, and
 * ✕ dismissal through the backend. The store and the command surface are stubbed
 * at the module boundary (no Tauri).
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { AppState, OnboardingState } from '../lib/api';
import { OnboardingBanner } from './OnboardingBanner';

const ONBOARDING: OnboardingState = {
  steps: [
    { label: 'Point at the folder', done: true, tab: 'app', focus: { card: 'paths', row: 'vodka' } },
    { label: 'Install the plugins', done: false, tab: 'app', focus: { card: 'plugins', row: null } },
    { label: 'Get a scene', done: false, tab: 'scenes', focus: null },
    { label: 'Run a benchmark', done: false, tab: 'dashboard', focus: null },
  ],
  next_tab: 'app',
};

const { dismissOnboarding, storeMock } = vi.hoisted(() => {
  const dismissOnboarding = vi.fn();
  return {
    dismissOnboarding,
    storeMock: {
      live: null as unknown,
      setTab: vi.fn(),
      focusAppSettings: vi.fn(),
      applyState:
        vi.fn((s: AppState) => {
          storeMock.live = s;
        }),
    },
  };
});

vi.mock('../state', () => ({
  useStore: () => storeMock,
  // The banner reads its onboarding block from the live context; the mock
  // mirrors the same field split (storeMock.live stands in for the slice).
  useLive: () => ({ live: storeMock.live }),
}));

vi.mock('../lib/api', () => ({
  api: { dismissOnboarding: dismissOnboarding },
}));

/** A minimal AppState carrying the onboarding block (only what's asserted). */
function makeState(onboarding: OnboardingState | null): AppState {
  return { onboarding } as unknown as AppState;
}

beforeEach(() => {
  vi.clearAllMocks();
  storeMock.live = makeState(ONBOARDING);
});

describe('OnboardingBanner', () => {
  it('renders the steps and the "Next step" button when onboarding is present', () => {
    render(<OnboardingBanner />);
    expect(screen.getByText('Getting started')).toBeTruthy();
    expect(screen.getByText('1 of 4 done')).toBeTruthy();
    expect(screen.getByText('Point at the folder')).toBeTruthy();
    expect(screen.getByText('Install the plugins')).toBeTruthy();
    expect(screen.getByText('Get a scene')).toBeTruthy();
    expect(screen.getByText('Run a benchmark')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Next step' })).toBeTruthy();
  });

  it('the progress readout counts the done steps', () => {
    storeMock.live = makeState({
      ...ONBOARDING,
      steps: ONBOARDING.steps.map((s, i) => ({ ...s, done: i < 2 })),
    });
    render(<OnboardingBanner />);
    expect(screen.getByText('2 of 4 done')).toBeTruthy();
  });

  it('"Next step" jumps to the next tab', () => {
    storeMock.live = makeState({
      ...ONBOARDING,
      steps: ONBOARDING.steps.map((s, i) => ({ ...s, done: i < 2 })),
      next_tab: 'scenes',
    });
    render(<OnboardingBanner />);
    fireEvent.click(screen.getByRole('button', { name: 'Next step' }));
    expect(storeMock.setTab).toHaveBeenCalledWith('scenes');
    // The banner stays until the backend marks the step done — navigation is
    // the only side effect, so nothing is cleared or applied optimistically.
    expect(storeMock.live).not.toBeNull();
    expect(storeMock.applyState).not.toHaveBeenCalled();
  });

  it('"Next step" deep-links when the next step carries a focus', () => {
    // The first undone step ("Install the plugins") deep-links to the plugins
    // card — the button must land where the step itself would.
    render(<OnboardingBanner />);
    fireEvent.click(screen.getByRole('button', { name: 'Next step' }));
    expect(storeMock.focusAppSettings).toHaveBeenCalledWith('plugins', null);
    expect(storeMock.setTab).not.toHaveBeenCalled();
  });

  it('clicking an undone step deep-links to its focus card; a done step is inert', () => {
    render(<OnboardingBanner />);
    // "Install the plugins" is undone → deep-links to the plugins card.
    fireEvent.click(screen.getByRole('button', { name: /Install the plugins/ }));
    expect(storeMock.focusAppSettings).toHaveBeenCalledWith('plugins', null);
    // "Point at the folder" is done → a disabled, non-focusable no-op.
    const done = screen.getByRole('button', { name: /Point at the folder/ });
    expect(done).toBeDisabled();
    expect(done).toHaveAttribute('aria-disabled', 'true');
    fireEvent.click(done);
    expect(storeMock.focusAppSettings).toHaveBeenCalledTimes(1);
    expect(storeMock.setTab).toHaveBeenCalledTimes(0);
  });

  it('clicking an undone step jumps to its tab when it has no focus', () => {
    render(<OnboardingBanner />);
    // "Get a scene" is undone → jumps to its tab.
    fireEvent.click(screen.getByRole('button', { name: /Get a scene/ }));
    expect(storeMock.setTab).toHaveBeenCalledWith('scenes');
    expect(storeMock.focusAppSettings).not.toHaveBeenCalled();
  });

  it('the ✕ button dismisses via the backend and clears the banner', async () => {
    dismissOnboarding.mockResolvedValue(makeState(null));
    render(<OnboardingBanner />);
    // The button's accessible name is its aria-label, not the ✕ glyph.
    fireEvent.click(screen.getByRole('button', { name: 'Dismiss getting started' }));
    await waitFor(() => expect(dismissOnboarding).toHaveBeenCalled());
    expect(storeMock.applyState).toHaveBeenCalledWith(makeState(null));
  });

  it('renders nothing when onboarding is null (dismissed or complete)', () => {
    storeMock.live = makeState(null);
    const { container } = render(<OnboardingBanner />);
    expect(container.innerHTML).toBe('');
  });

  it('hides the "Next step" button when next_tab is null', () => {
    storeMock.live = makeState({ ...ONBOARDING, next_tab: null });
    render(<OnboardingBanner />);
    expect(screen.queryByRole('button', { name: 'Next step' })).toBeNull();
    expect(screen.getByRole('button', { name: 'Dismiss getting started' })).toBeTruthy();
  });

  it('hides the "Next step" button when next_tab points at an unknown tab', () => {
    storeMock.live = makeState({ ...ONBOARDING, next_tab: 'nope' });
    render(<OnboardingBanner />);
    expect(screen.queryByRole('button', { name: 'Next step' })).toBeNull();
  });
});
