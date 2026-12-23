// @vitest-environment jsdom
/**
 * StatTile — label/value/unit rendering, the signed delta chip (glyph, tone
 * and the `deltaGoodWhenNegative` flip), and the sparkline slot. Pure render,
 * no store.
 */
import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';

import { StatTile } from './StatTile';

describe('StatTile basics', () => {
  it('renders label, value and the unit as a <small>', () => {
    render(<StatTile label="FPS" value="59.9" unit="fps" />);
    expect(screen.getByText('FPS')).toBeInTheDocument();
    expect(screen.getByText('59.9')).toBeInTheDocument();
    expect(screen.getByText('fps').tagName).toBe('SMALL');
  });

  it('omits the unit element when no unit is given', () => {
    render(<StatTile label="Hitches" value="3" />);
    expect(document.querySelector('.value small')).toBeNull();
  });

  it('wraps the tile in a Tooltip carrying the title text', () => {
    render(<StatTile label="FPS" value="59.9" title="Average FPS" />);
    expect(document.querySelector('.tile')).not.toHaveAttribute('title');
    expect(document.querySelector('.tile')).toHaveAttribute('aria-describedby');
  });

  it('renders a plain tile with no Tooltip wiring when no title is given', () => {
    render(<StatTile label="FPS" value="59.9" />);
    expect(document.querySelector('.tile')).not.toHaveAttribute('aria-describedby');
  });
});

describe('StatTile delta chip', () => {
  it('renders no delta chip when delta is null or undefined', () => {
    const { rerender } = render(<StatTile label="FPS" value="59.9" delta={null} />);
    expect(document.querySelector('.delta')).toBeNull();
    rerender(<StatTile label="FPS" value="59.9" />);
    expect(document.querySelector('.delta')).toBeNull();
  });

  it('formats a positive delta with an up arrow and the up tone', () => {
    render(<StatTile label="FPS" value="59.9" delta={13.1} />);
    const delta = document.querySelector('.delta') as HTMLElement;
    expect(delta).toHaveTextContent('▲ +13.1');
    expect(delta).toHaveClass('up');
    expect(delta).not.toHaveClass('down');
  });

  it('formats a negative delta with a down arrow and the down tone', () => {
    render(<StatTile label="FPS" value="59.9" delta={-1.2} />);
    const delta = document.querySelector('.delta') as HTMLElement;
    expect(delta).toHaveTextContent('▼ −1.2');
    expect(delta).toHaveClass('down');
  });

  it('keeps integer deltas bare and renders zero as flat', () => {
    const { rerender } = render(<StatTile label="Hitches" value="3" delta={3} />);
    expect(document.querySelector('.delta')).toHaveTextContent('▲ +3');
    rerender(<StatTile label="Hitches" value="3" delta={0} />);
    const delta = document.querySelector('.delta') as HTMLElement;
    expect(delta).toHaveTextContent('±0');
    expect(delta).toHaveClass('flat');
  });

  it('flips the tone for stats where a drop is an improvement', () => {
    const { rerender } = render(
      <StatTile label="Frame" value="16.6" delta={-2} deltaGoodWhenNegative />,
    );
    expect(document.querySelector('.delta')).toHaveClass('up');
    rerender(<StatTile label="Frame" value="16.6" delta={2} deltaGoodWhenNegative />);
    expect(document.querySelector('.delta')).toHaveClass('down');
  });
});

describe('StatTile sparkline slot', () => {
  it('renders a sparkline only when data is provided', () => {
    const { rerender } = render(<StatTile label="FPS" value="59.9" />);
    expect(document.querySelector('svg')).toBeNull();
    rerender(<StatTile label="FPS" value="59.9" data={[58, 60, 59]} mode="dots" />);
    expect(document.querySelector('svg')).toBeInTheDocument();
  });

  it('observes the wrapper once and never tears it down on a new data array', () => {
    // jsdom has no ResizeObserver of its own, so the component's measurement
    // effect is otherwise unreachable in tests — stub one that counts
    // construction/disconnect, standing in for live telemetry re-renders
    // (a fresh `data` array ~10x/sec).
    let constructed = 0;
    let disconnected = 0;
    class FakeResizeObserver {
      constructor() {
        constructed++;
      }
      observe() {}
      disconnect() {
        disconnected++;
      }
    }
    const original = globalThis.ResizeObserver;
    globalThis.ResizeObserver = FakeResizeObserver as unknown as typeof ResizeObserver;
    try {
      const { rerender } = render(<StatTile label="FPS" value="59.9" data={[1, 2, 3]} />);
      expect(constructed).toBe(1);
      // A live telemetry batch hands a brand-new array reference every tick,
      // same or different values — the observer must survive all of them.
      rerender(<StatTile label="FPS" value="60.1" data={[2, 3, 4]} />);
      rerender(<StatTile label="FPS" value="61.0" data={[3, 4, 5]} />);
      expect(constructed).toBe(1);
      expect(disconnected).toBe(0);
    } finally {
      globalThis.ResizeObserver = original;
    }
  });
});