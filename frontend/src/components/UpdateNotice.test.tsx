/** @vitest-environment jsdom */
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { UpdateNotice } from './UpdateNotice';
import { forgetUpdate } from '../lib/app-update';

const mocks = vi.hoisted(() => ({
  check: vi.fn(),
  install: vi.fn(),
  open: vi.fn(() => Promise.resolve()),
  wanted: true,
}));
vi.mock('../lib/api', () => ({
  api: { checkAppUpdate: mocks.check, installAppUpdate: mocks.install },
}));
vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: mocks.open }));
vi.mock('@tauri-apps/api/event', () => ({ listen: () => Promise.resolve(() => undefined) }));
vi.mock('../state', () => ({
  useStore: () => ({ state: { config: { check_for_updates: mocks.wanted } } }),
}));

const found = { version: '9.9.9', notes: '- **Faster** by far.', page: 'https://p', can_install: true };

beforeEach(() => {
  forgetUpdate();
  mocks.wanted = true;
  mocks.check.mockReset().mockResolvedValue(found);
  mocks.install.mockReset();
  mocks.open.mockClear();
});
afterEach(cleanup);

describe('UpdateNotice', () => {
  it('says what is new, and installs it when asked', async () => {
    mocks.install.mockReturnValue(new Promise(() => undefined));
    render(<UpdateNotice />);
    fireEvent.click(await screen.findByRole('button', { name: /Update available/ }));
    expect(screen.getByText('Faster')).toBeTruthy();
    expect(mocks.install).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Update and restart' }));
    await waitFor(() => expect(mocks.install).toHaveBeenCalledWith('9.9.9'));
    expect(screen.getByRole('progressbar')).toBeTruthy();
  });

  it('says why it did not work, and lets you try again', async () => {
    mocks.install.mockRejectedValue('A benchmark is running.');
    render(<UpdateNotice />);
    fireEvent.click(await screen.findByRole('button', { name: /Update available/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Update and restart' }));
    expect((await screen.findByRole('alert')).textContent).toBe('A benchmark is running.');
    expect(screen.getByRole('button', { name: 'Try again' })).toBeTruthy();
  });

  it('points at the download page when it cannot install it', async () => {
    mocks.check.mockResolvedValue({ ...found, can_install: false });
    render(<UpdateNotice />);
    fireEvent.click(await screen.findByRole('button', { name: /Update available/ }));
    fireEvent.click(screen.getByRole('button', { name: 'Open the download page' }));
    expect(mocks.open).toHaveBeenCalledWith('https://p');
  });

  it('stays out of the way: nothing new, offline, or switched off', async () => {
    mocks.check.mockResolvedValue(null);
    const { container, unmount } = render(<UpdateNotice />);
    await waitFor(() => expect(mocks.check).toHaveBeenCalledTimes(1));
    expect(container.innerHTML).toBe('');
    unmount();
    mocks.check.mockRejectedValue('offline');
    const second = render(<UpdateNotice />);
    await waitFor(() => expect(mocks.check).toHaveBeenCalledTimes(2));
    expect(second.container.innerHTML).toBe('');
    second.unmount();
    mocks.wanted = false;
    render(<UpdateNotice />);
    expect(mocks.check).toHaveBeenCalledTimes(2);
  });
});
