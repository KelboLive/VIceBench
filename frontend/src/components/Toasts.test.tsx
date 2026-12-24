// @vitest-environment jsdom
/**
 * Toasts — the bottom-right toast stack: kind classes, the slide-out state
 * and click/keyboard dismissal. Store-bound, so the store is stubbed at the
 * module boundary (no Tauri, no real provider).
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

import type { MessageKind } from '../lib/api';
import { Toasts } from './Toasts';

interface ToastFixture {
  id: number;
  text: string;
  kind: MessageKind;
  out: boolean;
  action?: { label: string; onClick: () => void } | null;
}

const store = vi.hoisted(() => ({
  toasts: [] as ToastFixture[],
  dismissToast: vi.fn(),
  focusAppSettings: vi.fn(),
}));

vi.mock('../state', () => ({ useStore: () => store }));

describe('Toasts', () => {
  beforeEach(() => {
    store.toasts = [];
    store.dismissToast.mockClear();
    store.focusAppSettings.mockClear();
  });

  it('renders nothing when the queue is empty', () => {
    render(<Toasts />);
    expect(document.getElementById('toasts')).toBeInTheDocument();
    expect(document.querySelector('.toast')).toBeNull();
  });

  it('renders each toast with its kind class and text', () => {
    store.toasts = [
      { id: 1, text: 'Saved the scene.', kind: 'Info', out: false },
      { id: 2, text: 'Something went wrong.', kind: 'Error', out: false },
    ];
    render(<Toasts />);
    expect(screen.getByText('Saved the scene.')).toHaveClass('toast', 'info');
    expect(screen.getByText('Something went wrong.')).toHaveClass('toast', 'error');
    expect(screen.getByRole('status')).toBeInTheDocument();
  });

  it('marks a dismissing toast with the out class', () => {
    store.toasts = [{ id: 7, text: 'Leaving.', kind: 'Warn', out: true }];
    render(<Toasts />);
    expect(screen.getByText('Leaving.')).toHaveClass('toast', 'warn', 'out');
  });

  it('offers to install the plugin a message asks for', () => {
    store.toasts = [
      { id: 5, text: 'Capturing a vehicle needs Kerosene. Install it in App settings.', kind: 'Warn', out: false, action: null },
    ];
    render(<Toasts />);
    fireEvent.click(screen.getByRole('button', { name: /^Install:/ }));
    expect(store.focusAppSettings).toHaveBeenCalledWith('plugins', 'plugin-kerosene');
    expect(store.dismissToast).toHaveBeenCalledWith(5);
  });

  it('clicking a toast dismisses it by id', () => {
    store.toasts = [{ id: 3, text: 'Click me.', kind: 'Info', out: false }];
    render(<Toasts />);
    fireEvent.click(screen.getByText('Click me.'));
    expect(store.dismissToast).toHaveBeenCalledWith(3);
  });

  it('Enter and Space dismiss the focused toast', () => {
    store.toasts = [{ id: 4, text: 'Key me.', kind: 'Info', out: false }];
    render(<Toasts />);
    const toast = screen.getByText('Key me.');
    fireEvent.keyDown(toast, { key: 'Enter' });
    expect(store.dismissToast).toHaveBeenCalledWith(4);
    fireEvent.keyDown(toast, { key: ' ' });
    expect(store.dismissToast).toHaveBeenCalledWith(4);
    expect(store.dismissToast).toHaveBeenCalledTimes(2);
  });

  it('only error toasts carry the Details link', () => {
    store.toasts = [
      { id: 1, text: 'Saved the scene.', kind: 'Info', out: false },
      { id: 2, text: 'Heads up.', kind: 'Warn', out: false },
      { id: 3, text: 'It broke.', kind: 'Error', out: false },
    ];
    render(<Toasts />);
    expect(screen.getAllByRole('button', { name: 'Details' })).toHaveLength(1);
    expect(screen.getByRole('button', { name: 'Details' })).toHaveClass('toast-details');
  });

  it('Details jumps to the error-log card without dismissing the toast', () => {
    store.toasts = [{ id: 5, text: 'It broke.', kind: 'Error', out: false }];
    render(<Toasts />);
    // The whole toast is a dismiss button; the nested link must stop the click
    // so it belongs to the link, not the dismiss.
    fireEvent.click(screen.getByRole('button', { name: 'Details' }));
    expect(store.focusAppSettings).toHaveBeenCalledWith('errorlog');
    expect(store.dismissToast).not.toHaveBeenCalled();
  });

  it('Enter on Details belongs to the link, not the toast dismiss', () => {
    store.toasts = [{ id: 6, text: 'It broke.', kind: 'Error', out: false }];
    render(<Toasts />);
    // Enter on a nested button fires click AND bubbles keydown to the toast's
    // dismiss handler unless stopped — both paths must stay on the link.
    fireEvent.keyDown(screen.getByRole('button', { name: 'Details' }), { key: 'Enter' });
    expect(store.dismissToast).not.toHaveBeenCalled();
  });

  it('a toast with an action renders its label as a click-through link with a contextual aria-label', () => {
    const onClick = vi.fn();
    store.toasts = [
      { id: 8, text: 'Downtown Drive drifted.', kind: 'Warn', out: false, action: { label: 'View', onClick } },
    ];
    render(<Toasts />);
    const button = screen.getByRole('button', { name: 'View: Downtown Drive drifted.' });
    expect(button).toHaveClass('toast-details');
    expect(button).toHaveTextContent('View');
  });

  it('clicking a toast action runs onClick and also dismisses the toast', () => {
    const onClick = vi.fn();
    store.toasts = [
      { id: 8, text: 'Downtown Drive drifted.', kind: 'Warn', out: false, action: { label: 'View', onClick } },
    ];
    render(<Toasts />);
    fireEvent.click(screen.getByRole('button', { name: 'View: Downtown Drive drifted.' }));
    expect(onClick).toHaveBeenCalledTimes(1);
    expect(store.dismissToast).toHaveBeenCalledWith(8);
  });

  it('Enter on the action button stays on the link, not the toast dismiss', () => {
    const onClick = vi.fn();
    store.toasts = [{ id: 10, text: 'Drifted.', kind: 'Warn', out: false, action: { label: 'View', onClick } }];
    render(<Toasts />);
    const button = screen.getByRole('button', { name: 'View: Drifted.' });
    // The browser fires the action button's own click on Enter/Space; this
    // keydown must not also bubble to the toast's dismiss handler.
    fireEvent.keyDown(button, { key: 'Enter' });
    expect(store.dismissToast).not.toHaveBeenCalled();
  });

  it('Escape on the toast body dismisses it', () => {
    store.toasts = [{ id: 11, text: 'Dismiss me.', kind: 'Info', out: false }];
    render(<Toasts />);
    fireEvent.keyDown(screen.getByText('Dismiss me.'), { key: 'Escape' });
    expect(store.dismissToast).toHaveBeenCalledWith(11);
  });

  it('Escape on a focused action button still dismisses the toast', () => {
    const onClick = vi.fn();
    store.toasts = [
      { id: 12, text: 'Drifted again.', kind: 'Warn', out: false, action: { label: 'View', onClick } },
    ];
    render(<Toasts />);
    fireEvent.keyDown(screen.getByRole('button', { name: 'View: Drifted again.' }), { key: 'Escape' });
    expect(store.dismissToast).toHaveBeenCalledWith(12);
    expect(onClick).not.toHaveBeenCalled();
  });

  it('Escape on a focused Details link still dismisses the toast', () => {
    store.toasts = [{ id: 13, text: 'It broke.', kind: 'Error', out: false }];
    render(<Toasts />);
    fireEvent.keyDown(screen.getByRole('button', { name: 'Details' }), { key: 'Escape' });
    expect(store.dismissToast).toHaveBeenCalledWith(13);
  });

  it('a toast with no action renders no extra link', () => {
    store.toasts = [{ id: 9, text: 'Plain toast.', kind: 'Info', out: false, action: null }];
    render(<Toasts />);
    expect(document.querySelector('.toast-details')).toBeNull();
  });
});