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
}

const store = vi.hoisted(() => ({
  toasts: [] as ToastFixture[],
  dismissToast: vi.fn(),
}));

vi.mock('../state', () => ({ useStore: () => store }));

describe('Toasts', () => {
  beforeEach(() => {
    store.toasts = [];
    store.dismissToast.mockClear();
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
});