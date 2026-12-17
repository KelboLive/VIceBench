// @vitest-environment jsdom
/**
 * Pill — quiet data-chip tones: the tone class set, className merging and
 * title passthrough. Pure render, no store.
 */
import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';

import { Pill } from './Pill';

describe('Pill', () => {
  it('renders children inside a default-toned pill', () => {
    render(<Pill>Good</Pill>);
    const el = screen.getByText('Good');
    expect(el.tagName).toBe('SPAN');
    expect(el).toHaveClass('pill');
    expect(el).not.toHaveClass('good');
  });

  it('adds the tone class for non-default tones', () => {
    render(<Pill tone="warn">Caution</Pill>);
    expect(screen.getByText('Caution')).toHaveClass('pill', 'warn');
  });

  it('merges an extra className after the tone classes', () => {
    render(
      <Pill tone="bad" className="tight">
        Bad
      </Pill>,
    );
    const el = screen.getByText('Bad');
    expect(el).toHaveClass('pill', 'bad', 'tight');
    expect(el.getAttribute('class')).toBe('pill bad tight');
  });

  it('passes the title through to the span', () => {
    render(<Pill title="More detail">Hover</Pill>);
    expect(screen.getByText('Hover')).toHaveAttribute('title', 'More detail');
  });
});