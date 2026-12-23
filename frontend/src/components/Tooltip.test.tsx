// @vitest-environment jsdom
/**
 * Tooltip — the themed replacement for the native `title=` tooltip: renders
 * its anchor untouched, shows the bubble on hover/focus after the flicker
 * guard delay, hides it on mouseleave/blur, and skips the delay/fade under
 * `prefers-reduced-motion`.
 */
import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { Tooltip } from './Tooltip';

/** Stubs `window.matchMedia` for `(prefers-reduced-motion: reduce)`. jsdom
 *  doesn't implement it at all, and the component treats "unavailable" the
 *  same as "not reduced" — so a plain `matches: reduced` stub exercises both
 *  branches the reduced-motion tests need. */
function stubReducedMotion(reduced: boolean) {
  window.matchMedia = vi.fn().mockImplementation((query: string) => ({
    matches: reduced,
    media: query,
    addEventListener: () => {},
    removeEventListener: () => {},
  })) as unknown as typeof window.matchMedia;
}

describe('Tooltip', () => {
  afterEach(() => {
    vi.useRealTimers();
    // @ts-expect-error - undo the stub so other suites see jsdom's own (lack of) matchMedia
    delete window.matchMedia;
  });

  it('renders the anchor child as-is', () => {
    render(
      <Tooltip content="More detail">
        <button type="button">Drive route</button>
      </Tooltip>,
    );
    expect(screen.getByRole('button', { name: 'Drive route' })).toBeInTheDocument();
    expect(screen.queryByRole('tooltip')).toBeNull();
  });

  it('shows the content on hover, after the flicker-guard delay', () => {
    vi.useFakeTimers();
    render(
      <Tooltip content="Average FPS">
        <button type="button">FPS</button>
      </Tooltip>,
    );
    fireEvent.mouseEnter(screen.getByRole('button'));
    expect(screen.queryByRole('tooltip')).toBeNull();
    act(() => {
      vi.advanceTimersByTime(350);
    });
    expect(screen.getByRole('tooltip')).toHaveTextContent('Average FPS');
  });

  it('shows the content on focus', () => {
    vi.useFakeTimers();
    render(
      <Tooltip content="Average FPS">
        <button type="button">FPS</button>
      </Tooltip>,
    );
    fireEvent.focus(screen.getByRole('button'));
    act(() => {
      vi.advanceTimersByTime(350);
    });
    expect(screen.getByRole('tooltip')).toHaveTextContent('Average FPS');
  });

  it('hides on mouseleave', () => {
    vi.useFakeTimers();
    render(
      <Tooltip content="Average FPS">
        <button type="button">FPS</button>
      </Tooltip>,
    );
    const btn = screen.getByRole('button');
    fireEvent.mouseEnter(btn);
    act(() => {
      vi.advanceTimersByTime(350);
    });
    expect(screen.getByRole('tooltip')).toBeInTheDocument();
    fireEvent.mouseLeave(btn);
    act(() => {
      vi.advanceTimersByTime(200);
    });
    expect(screen.queryByRole('tooltip')).toBeNull();
  });

  it('hides on blur', () => {
    vi.useFakeTimers();
    render(
      <Tooltip content="Average FPS">
        <button type="button">FPS</button>
      </Tooltip>,
    );
    const btn = screen.getByRole('button');
    fireEvent.focus(btn);
    act(() => {
      vi.advanceTimersByTime(350);
    });
    expect(screen.getByRole('tooltip')).toBeInTheDocument();
    fireEvent.blur(btn);
    act(() => {
      vi.advanceTimersByTime(200);
    });
    expect(screen.queryByRole('tooltip')).toBeNull();
  });

  describe('prefers-reduced-motion', () => {
    beforeEach(() => stubReducedMotion(true));

    it('shows and hides immediately, with no delay', () => {
      render(
        <Tooltip content="Average FPS">
          <button type="button">FPS</button>
        </Tooltip>,
      );
      const btn = screen.getByRole('button');
      fireEvent.mouseEnter(btn);
      expect(screen.getByRole('tooltip')).toHaveTextContent('Average FPS');
      fireEvent.mouseLeave(btn);
      expect(screen.queryByRole('tooltip')).toBeNull();
    });
  });
});
