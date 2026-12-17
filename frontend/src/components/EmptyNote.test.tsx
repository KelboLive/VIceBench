// @vitest-environment jsdom
/**
 * EmptyNote — the dashed empty-state note and its two glyph icons. Pure
 * render, no store.
 */
import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';

import { CompareIcon, EmptyNote, SearchIcon } from './EmptyNote';

describe('EmptyNote', () => {
  it('renders its children inside the empty-note container', () => {
    render(<EmptyNote>Nothing here yet</EmptyNote>);
    const text = screen.getByText('Nothing here yet');
    expect(text).toBeInTheDocument();
    expect(text.closest('.empty-note')).not.toBeNull();
  });

  it('renders an optional icon before the text', () => {
    render(
      <EmptyNote icon={<CompareIcon />}>Pick two runs to compare</EmptyNote>,
    );
    const note = document.querySelector('.empty-note') as HTMLElement;
    expect(note.firstElementChild?.tagName).toBe('svg');
    expect(note.querySelector('span')).toHaveTextContent('Pick two runs to compare');
  });
});

describe('EmptyNote icons', () => {
  it('CompareIcon and SearchIcon each render one stroke glyph', () => {
    render(
      <>
        <CompareIcon />
        <SearchIcon />
      </>,
    );
    expect(document.querySelectorAll('svg')).toHaveLength(2);
  });
});