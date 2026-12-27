// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import type { AppState, PluginNeed } from '../lib/api';
import { PluginNeedHint } from './PluginNeedHint';

const { install, store } = vi.hoisted(() => ({
  install: vi.fn(),
  store: { state: null as unknown, applyState: vi.fn(), pushToast: vi.fn() },
}));
vi.mock('../state', () => ({ useStore: () => store }));
vi.mock('../lib/api', () => ({ api: { installAllCompanionPlugins: install } }));

const show = (trouble: PluginNeed['trouble'], waiting = false) => {
  store.state = { plugin_need: { layer: 'Darner', trouble }, setup_waiting: waiting } as unknown as AppState;
  return render(<PluginNeedHint />);
};

beforeEach(() => {
  install.mockReset();
  install.mockResolvedValue({});
});

describe('PluginNeedHint', () => {
  it('names the layer, says why, and installs with one click', async () => {
    show('Missing');
    expect(screen.getByText('Darner')).toBeInTheDocument();
    expect(screen.getByText(/Every layer needs its own/)).toBeInTheDocument();
    await act(async () => {
      fireEvent.click(screen.getByRole('button', { name: 'Install the plugins' }));
    });
    expect(install).toHaveBeenCalledTimes(1);
  });

  it('stays away after "Not now", until something else is wrong', () => {
    const { rerender } = show('CannotLoad');
    fireEvent.click(screen.getByRole('button', { name: 'Not now' }));
    expect(screen.queryByRole('status')).toBeNull();
    store.state = { plugin_need: { layer: 'Darner', trouble: 'Twice' }, setup_waiting: false };
    rerender(<PluginNeedHint />);
    expect(screen.getByRole('button', { name: 'Keep one set' })).toBeInTheDocument();
  });

  it('asks for a restart when the game runs the ones from before', () => {
    show('NotLoaded');
    expect(screen.getByText(/Restart the game to use them/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /install/i })).toBeNull();
  });

  it('has nothing to press while the install waits for the game', () => {
    show('Outdated', true);
    expect(screen.getByText(/finishes by itself/)).toBeInTheDocument();
    expect(screen.queryByRole('button')).toBeNull();
  });
});
