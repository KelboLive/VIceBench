// @vitest-environment jsdom
/**
 * Dropdown — the themed custom select: trigger toggle, option selection,
 * Escape / outside-click close, focus hand-back, the unknown-value fallback
 * and the disabled guard. Self-contained (no store).
 */
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

import { Dropdown, type DDOption } from './Dropdown';

const OPTIONS: DDOption[] = [
  { value: 'low', label: 'Low' },
  { value: 'medium', label: 'Medium' },
  { value: 'high', label: 'High' },
];

function renderDropdown(overrides: Partial<{ value: string; disabled: boolean }> = {}) {
  const onChange = vi.fn();
  render(
    <Dropdown value="medium" options={OPTIONS} onChange={onChange} {...overrides} />,
  );
  // Options carry role="option", so the trigger is the only role=button.
  const trigger = screen.getByRole('button', { name: /Medium/ });
  return { onChange, trigger };
}

describe('Dropdown rendering', () => {
  it('shows the selected option label on the trigger', () => {
    const { trigger } = renderDropdown();
    expect(trigger).toHaveTextContent('Medium');
  });

  it('falls back to the raw token when the value is not in the options', () => {
    render(<Dropdown value="ultra" options={OPTIONS} onChange={vi.fn()} />);
    expect(screen.getByRole('button')).toHaveTextContent('ultra');
  });

  it('marks the selected option with aria-selected', () => {
    renderDropdown();
    expect(screen.getByRole('option', { name: 'Medium' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    expect(screen.getByRole('option', { name: 'Low' })).toHaveAttribute(
      'aria-selected',
      'false',
    );
  });
});

describe('Dropdown open/close', () => {
  it('toggles the popover from the trigger', () => {
    const { trigger } = renderDropdown();
    expect(trigger).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(trigger);
    expect(trigger).toHaveAttribute('aria-expanded', 'true');
    expect(trigger.closest('.dd')).toHaveClass('open');
    fireEvent.click(trigger);
    expect(trigger).toHaveAttribute('aria-expanded', 'false');
  });

  it('selecting an option fires onChange, closes and refocuses the trigger', () => {
    const { trigger, onChange } = renderDropdown();
    fireEvent.click(trigger);
    fireEvent.click(screen.getByRole('option', { name: 'High' }));
    expect(onChange).toHaveBeenCalledWith('high');
    expect(onChange).toHaveBeenCalledTimes(1);
    expect(trigger).toHaveAttribute('aria-expanded', 'false');
    expect(document.activeElement).toBe(trigger);
  });

  it('Escape closes the popover and hands focus back to the trigger', () => {
    const { trigger } = renderDropdown();
    fireEvent.click(trigger);
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(trigger).toHaveAttribute('aria-expanded', 'false');
    expect(document.activeElement).toBe(trigger);
  });

  it('an outside click closes the popover without stealing focus', () => {
    const { trigger } = renderDropdown();
    fireEvent.click(trigger);
    fireEvent.click(document.body);
    expect(trigger).toHaveAttribute('aria-expanded', 'false');
    expect(document.activeElement).not.toBe(trigger);
  });
});

describe('Dropdown keyboard model', () => {
  it('opening focuses the selected option; ArrowDown moves to the next', () => {
    renderDropdown();
    const trigger = screen.getByRole('button');
    fireEvent.click(trigger);
    const selected = screen.getByRole('option', { name: 'Medium' });
    expect(document.activeElement).toBe(selected);
    fireEvent.keyDown(document, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(screen.getByRole('option', { name: 'High' }));
    // Wraps around to the first option.
    fireEvent.keyDown(document, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(screen.getByRole('option', { name: 'Low' }));
  });
});

describe('Dropdown disabled', () => {
  it('disables the trigger and forces the popover shut', () => {
    const { trigger } = renderDropdown({ disabled: true });
    expect(trigger).toBeDisabled();
    fireEvent.click(trigger);
    expect(trigger).toHaveAttribute('aria-expanded', 'false');
  });
});

describe('Dropdown buttonLabel', () => {
  it('shows the override label on the trigger while selection stays on the value', () => {
    render(
      <Dropdown value="medium" options={OPTIONS} onChange={vi.fn()} buttonLabel="VODKA" />,
    );
    expect(screen.getByRole('button')).toHaveTextContent('VODKA');
    expect(screen.getByRole('option', { name: 'Medium' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });
});