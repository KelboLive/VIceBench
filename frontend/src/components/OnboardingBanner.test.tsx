// @vitest-environment jsdom
/**
 * OnboardingBanner — the three-step "getting started" strip: step navigation
 * (valid tabs only), the "Next step" button, and ✕ dismissal through the
 * backend. The store and the command surface are stubbed at the module
 * boundary (no Tauri).
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';

import type { AppState, OnboardingState } from '../lib/api';
import { OnboardingBanner } from './OnboardingBanner';

const ONBOARDING: OnboardingState = {
  steps: [
    { label: 'Point at the folder', done: true, tab: 'app' },
    { label: 'Get a scene', done: false, tab: 'scenes' },
    { label: 'Run a benchmark', done: false, tab: 'dashboard' },
  ],
  next_tab: 'scenes',
};

const { dismissOnboarding, storeMock } = vi.hoisted(() => {
  const dismissOnboarding = vi.fn();
  return {
    dismissOnboarding,
    storeMock: {
      live: null as unknown,
      setTab: vi.fn(),
      applyState: vi.fn(),
      pushToast: vi.fn(),
    },
  };
});

vi.mock('../lib/api', () => ({ api: { dismissOnboarding } }));
vi.mock('../state', () => ({ useStore: () => storeMock }));

describe('OnboardingBanner', () => {
  beforeEach(() => {
    storeMock.live = { onboarding: ONBOARDING };
    storeMock.setTab.mockClear();
    storeMock.applyState.mockClear();
    storeMock.pushToast.mockClear();
    dismissOnboarding.mockReset();
  });

  it('renders nothing when the backend has no onboarding state', () => {
    storeMock.live = null;
    const { container } = render(<OnboardingBanner />);
    expect(container).toBeEmptyDOMElement();
  });

  it('renders the banner with one button per step', () => {
    render(<OnboardingBanner />);
    expect(screen.getByText('Getting started')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Point at the folder/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Get a scene/ })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /Run a benchmark/ })).toBeInTheDocument();
  });

  it('clicking an unfinished step jumps to its tab', () => {
    render(<OnboardingBanner />);
    fireEvent.click(screen.getByRole('button', { name: /Get a scene/ }));
    expect(storeMock.setTab).toHaveBeenCalledWith('scenes');
  });

  it('clicking a finished step does nothing', () => {
    render(<OnboardingBanner />);
    fireEvent.click(screen.getByRole('button', { name: /Point at the folder/ }));
    expect(storeMock.setTab).not.toHaveBeenCalled();
  });

  it('a step whose tab is not renderable is a harmless no-op', () => {
    storeMock.live = {
      onboarding: {
        steps: [{ label: 'Bogus step', done: false, tab: 'not-a-tab' }],
        next_tab: null,
      },
    };
    render(<OnboardingBanner />);
    fireEvent.click(screen.getByRole('button', { name: /Bogus step/ }));
    expect(storeMock.setTab).not.toHaveBeenCalled();
  });

  it('offers "Next step" only when next_tab points at a renderable tab', () => {
    const { rerender } = render(<OnboardingBanner />);
    const next = screen.getByRole('button', { name: 'Next step' });
    fireEvent.click(next);
    expect(storeMock.setTab).toHaveBeenCalledWith('scenes');

    storeMock.live = { onboarding: { steps: [], next_tab: null } };
    rerender(<OnboardingBanner />);
    expect(screen.queryByRole('button', { name: 'Next step' })).toBeNull();

    storeMock.live = { onboarding: { steps: [], next_tab: 'not-a-tab' } };
    rerender(<OnboardingBanner />);
    expect(screen.queryByRole('button', { name: 'Next step' })).toBeNull();
  });

  it('✕ dismisses through the backend and applies the returned state', async () => {
    const next = {} as AppState;
    dismissOnboarding.mockResolvedValue(next);
    render(<OnboardingBanner />);
    fireEvent.click(screen.getByLabelText('Dismiss getting started'));
    expect(dismissOnboarding).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(storeMock.applyState).toHaveBeenCalledWith(next));
    expect(storeMock.pushToast).not.toHaveBeenCalled();
  });

  it('surfaces a toast when dismissal fails', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    dismissOnboarding.mockRejectedValue(new Error('backend down'));
    render(<OnboardingBanner />);
    fireEvent.click(screen.getByLabelText('Dismiss getting started'));
    await waitFor(() =>
      expect(storeMock.pushToast).toHaveBeenCalledWith(
        'Could not dismiss the getting-started banner.',
        'Error',
      ),
    );
    errorSpy.mockRestore();
  });
});