// @vitest-environment jsdom
/**
 * DonateLink — the footer "support the project" button. The opener plugin is
 * stubbed, so the test covers the button's rendering and its click behavior:
 * open the Buy Me a Coffee page through `openUrl`, and log (never toast) a
 * failed open.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import { DonateLink } from './DonateLink';

const { openUrlMock } = vi.hoisted(() => ({ openUrlMock: vi.fn() }));

vi.mock('@tauri-apps/plugin-opener', () => ({ openUrl: openUrlMock }));

beforeEach(() => {
  openUrlMock.mockReset();
  openUrlMock.mockResolvedValue(undefined);
});

describe('DonateLink', () => {
  it('renders the coffee button with a browser hint', () => {
    render(<DonateLink />);
    const button = screen.getByRole('button', { name: '☕ Buy me a coffee' });
    expect(button).toHaveAttribute('type', 'button');
    expect(button).toHaveAttribute('title', 'Opens buymeacoffee.com in your browser');
  });

  it('opens the project page in the default browser on click', () => {
    render(<DonateLink />);
    fireEvent.click(screen.getByRole('button', { name: '☕ Buy me a coffee' }));
    expect(openUrlMock).toHaveBeenCalledWith('https://buymeacoffee.com/kelbolive');
    expect(openUrlMock).toHaveBeenCalledTimes(1);
  });

  it('logs a failed open instead of surfacing anything else', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    openUrlMock.mockRejectedValue(new Error('no browser handler'));
    render(<DonateLink />);
    fireEvent.click(screen.getByRole('button', { name: '☕ Buy me a coffee' }));
    // The rejection lands on the fire-and-forget promise chain — flush it.
    await act(async () => {
      await Promise.resolve();
    });
    expect(errorSpy).toHaveBeenCalledWith('open_url failed', expect.any(Error));
    errorSpy.mockRestore();
  });
});