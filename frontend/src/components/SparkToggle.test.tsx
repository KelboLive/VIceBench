// @vitest-environment jsdom
/**
 * SparkToggle — the Flow / Bars / Dots switch. Store-bound, so the store is
 * stubbed at the module boundary (no Tauri, no real provider).
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';

import { SparkToggle } from './SparkToggle';

const store = vi.hoisted(() => ({
  sparkMode: 'bars' as 'flow' | 'bars' | 'dots',
  setSparkMode: vi.fn(),
}));

vi.mock('../state', () => ({ useStore: () => store }));

describe('SparkToggle', () => {
  beforeEach(() => {
    store.sparkMode = 'bars';
    store.setSparkMode.mockClear();
  });

  it('renders the Flow / Bars / Dots buttons', () => {
    render(<SparkToggle />);
    expect(screen.getByRole('button', { name: 'Flow' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Bars' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Dots' })).toBeInTheDocument();
  });

  it('marks the active mode with aria-pressed and the on class', () => {
    render(<SparkToggle />);
    const bars = screen.getByRole('button', { name: 'Bars' });
    expect(bars).toHaveAttribute('aria-pressed', 'true');
    expect(bars).toHaveClass('on');
    const flow = screen.getByRole('button', { name: 'Flow' });
    expect(flow).toHaveAttribute('aria-pressed', 'false');
    expect(flow).not.toHaveClass('on');
  });

  it('clicking a mode calls setSparkMode with its id', () => {
    render(<SparkToggle />);
    screen.getByRole('button', { name: 'Flow' }).click();
    expect(store.setSparkMode).toHaveBeenCalledWith('flow');
    expect(store.setSparkMode).toHaveBeenCalledTimes(1);
  });
});