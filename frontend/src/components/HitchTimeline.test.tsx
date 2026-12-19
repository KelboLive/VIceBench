// @vitest-environment jsdom
/**
 * HitchTimeline — marker placement by t_ms, severity toning against the run
 * median (with the configured multiplier), the worst-hitch emphasis, the
 * hover tip and the adaptive axis ticks. Props only, no store.
 */
import { describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

import type { Hitch } from '../lib/api';
import { HitchTimeline } from './HitchTimeline';

function hitch(t_ms: number, frame_ms: number): Hitch {
  return { t_ms, frame_ms, over_baseline_ms: frame_ms - 16.6 };
}

const HITCHES: Hitch[] = [
  hitch(0, 20), // within the multiplier band → unclassified
  hitch(2000, 40), // > 1×median×2 → minor
  hitch(5000, 60), // > 1.5× that → severe, and the worst
];

function renderTimeline(
  hitches: Hitch[] = HITCHES,
  medianMs = 16.6,
  multiplier = 2,
) {
  return render(<HitchTimeline hitches={hitches} medianMs={medianMs} multiplier={multiplier} />);
}

describe('HitchTimeline empty state', () => {
  it('shows a note when no hitches were detected', () => {
    renderTimeline([]);
    // The shared EmptyNote wraps the text in a span; the dashed styling sits
    // on the container, so walk up from the text node.
    expect(screen.getByText('No hitches detected').closest('.empty-note')).not.toBeNull();
    expect(document.querySelector('.hitch-track')).toBeNull();
  });
});

describe('HitchTimeline markers', () => {
  it('renders one marker per hitch, positioned across the run span', () => {
    renderTimeline();
    const markers = document.querySelectorAll('.hitch');
    expect(markers).toHaveLength(3);
    // Span is the largest t_ms (5000 ms): positions are 0%, 40%, 100%.
    expect((markers[0] as HTMLElement).style.left).toBe('0%');
    expect((markers[1] as HTMLElement).style.left).toBe('40%');
    expect((markers[2] as HTMLElement).style.left).toBe('100%');
  });

  it('tones markers by severity against the median and multiplier', () => {
    renderTimeline();
    const markers = document.querySelectorAll('.hitch');
    expect(markers[0]).not.toHaveClass('bad');
    expect(markers[0]).not.toHaveClass('warn');
    expect(markers[1]).toHaveClass('warn');
    expect(markers[2]).toHaveClass('bad');
  });

  it('emphasizes the single worst hitch', () => {
    renderTimeline();
    const markers = document.querySelectorAll('.hitch');
    expect(markers[2]).toHaveClass('worst');
    expect(markers[0]).not.toHaveClass('worst');
    expect(markers[1]).not.toHaveClass('worst');
  });

  it('leaves hitches unclassified when there is no valid median', () => {
    renderTimeline(HITCHES, 0);
    for (const marker of document.querySelectorAll('.hitch')) {
      expect(marker).not.toHaveClass('bad');
      expect(marker).not.toHaveClass('warn');
    }
  });

  it('describes each marker for assistive tech', () => {
    renderTimeline();
    const severe = screen.getByLabelText(/Hitch at 0:05: 60\.0 milliseconds, severe/);
    expect(severe).toHaveClass('bad', 'worst');
    expect(screen.getByLabelText(/Hitch at 0:02: 40\.0 milliseconds, minor/)).toBeInTheDocument();
    expect(screen.getByLabelText(/^Hitch at 0:00: 20\.0 milliseconds$/)).toBeInTheDocument();
  });
});

describe('HitchTimeline hover tip', () => {
  it('shows time, frame time and severity on hover', () => {
    renderTimeline();
    const markers = document.querySelectorAll('.hitch');
    expect(document.querySelector('.hitch-tip')).toBeNull();
    fireEvent.mouseOver(markers[2]);
    const tip = document.querySelector('.hitch-tip') as HTMLElement;
    expect(tip).toBeInTheDocument();
    expect(tip).toHaveTextContent('0:05');
    expect(tip).toHaveTextContent('60.0 ms');
    expect(tip).toHaveTextContent('Severe');
    fireEvent.mouseOut(markers[2]);
    expect(document.querySelector('.hitch-tip')).toBeNull();
  });

  it('keeps tracking the hovered hitch by identity, not array position, after the buffer trims', () => {
    // The rolling hitch buffer drops from the front once it hits its cap —
    // simulate that: hover the middle hitch, then re-render with the oldest
    // one trimmed off, shifting every later hitch's index down by one. An
    // index-keyed hover would now silently point at the hitch that slid into
    // the old index instead.
    const { rerender } = renderTimeline();
    const markers = document.querySelectorAll('.hitch');
    fireEvent.mouseOver(markers[1]); // hitch(2000, 40) — "minor"
    expect(document.querySelector('.hitch-tip')).toHaveTextContent('40.0 ms');

    rerender(
      <HitchTimeline hitches={[HITCHES[1], HITCHES[2]]} medianMs={16.6} multiplier={2} />,
    );
    // Still the same hitch's data, now at index 0 — not hitch(5000, 60),
    // which an index-0/1 mismatch would have shown instead.
    const tip = document.querySelector('.hitch-tip');
    expect(tip).toHaveTextContent('40.0 ms');
    expect(tip).not.toHaveTextContent('60.0 ms');
  });
});

describe('HitchTimeline axis', () => {
  it('uses seconds labels for short runs', () => {
    renderTimeline();
    const ticks = document.querySelectorAll('.hitch-axis span');
    expect(ticks).toHaveLength(5);
    expect(ticks[0]).toHaveTextContent('0.0s');
    expect(ticks[4]).toHaveTextContent('5.0s');
  });

  it('uses clock labels once the span reaches ten seconds', () => {
    renderTimeline([hitch(0, 20), hitch(15000, 60)]);
    const ticks = document.querySelectorAll('.hitch-axis span');
    expect(ticks[0]).toHaveTextContent('0:00');
    expect(ticks[4]).toHaveTextContent('0:15');
  });
});