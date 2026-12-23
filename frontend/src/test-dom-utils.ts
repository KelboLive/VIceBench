/**
 * Shared DOM-interaction helpers for component tests.
 */
import { act, fireEvent } from '@testing-library/react';
import { vi } from 'vitest';

/** Hovers an element and reads its Tooltip bubble's text, past the
 *  component's flicker-guard show delay. */
export function tipTextOf(el: Element): string {
  vi.useFakeTimers();
  try {
    fireEvent.mouseEnter(el);
    act(() => {
      vi.advanceTimersByTime(350);
    });
    return document.querySelector('[role="tooltip"]')?.textContent ?? '';
  } finally {
    vi.useRealTimers();
  }
}
