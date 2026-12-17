// @vitest-environment jsdom
/**
 * Sparkline — the three render modes (flow / bars / dots), the empty-data
 * guard, per-instance gradient ids and custom sizing. Pure render, no store.
 */
import { describe, expect, it } from 'vitest';
import { render } from '@testing-library/react';

import { Sparkline } from './Sparkline';

const DATA = [10, 14, 12, 18, 16];

describe('Sparkline', () => {
  it('renders an empty, hidden svg for empty data without throwing', () => {
    render(<Sparkline data={[]} mode="bars" />);
    const svg = document.querySelector('svg') as SVGSVGElement;
    expect(svg).toBeInTheDocument();
    expect(svg.getAttribute('viewBox')).toBe('0 0 132 40');
    expect(svg.children).toHaveLength(0);
    expect(svg).toHaveAttribute('aria-hidden', 'true');
  });

  it('bars mode draws one bar per sample, a baseline and the head marker', () => {
    render(<Sparkline data={DATA} mode="bars" />);
    expect(document.querySelectorAll('.sp-bar')).toHaveLength(DATA.length);
    expect(document.querySelector('line')).not.toBeNull();
    // Two head circles: the glow ring and the solid dot.
    expect(document.querySelectorAll('circle')).toHaveLength(2);
    expect(document.querySelector('linearGradient')).not.toBeNull();
  });

  it('dots mode draws one circle per sample plus a faint connector', () => {
    render(<Sparkline data={DATA} mode="dots" />);
    expect(document.querySelectorAll('circle')).toHaveLength(DATA.length);
    expect(document.querySelector('path')).not.toBeNull();
    expect(document.querySelector('linearGradient')).toBeNull();
  });

  it('flow mode draws the area, the traveling dash and the pulsing head', () => {
    render(<Sparkline data={DATA} mode="flow" />);
    expect(document.querySelector('.sp-travel')).not.toBeNull();
    expect(document.querySelector('.sp-head')).not.toBeNull();
    // Area path + two polyline paths (faint base + traveling dash).
    expect(document.querySelectorAll('path')).toHaveLength(3);
    expect(document.querySelector('linearGradient')).not.toBeNull();
  });

  it('gives each instance a unique gradient id', () => {
    const { container } = render(
      <div>
        <Sparkline data={DATA} mode="flow" />
        <Sparkline data={DATA} mode="flow" />
      </div>,
    );
    const ids = Array.from(container.querySelectorAll('linearGradient')).map(g => g.id);
    expect(ids).toHaveLength(2);
    expect(ids[0]).not.toBe(ids[1]);
  });

  it('honors custom width/height in the viewBox', () => {
    render(<Sparkline data={DATA} mode="bars" width={200} height={60} />);
    expect(document.querySelector('svg')).toHaveAttribute('viewBox', '0 0 200 60');
  });

  it('renders a single sample without throwing', () => {
    render(<Sparkline data={[12]} mode="bars" />);
    expect(document.querySelectorAll('.sp-bar')).toHaveLength(1);
  });
});