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

  // Regression guard, split per mode so each render gets its own timeout
  // budget and a failure names the mode. toPoints()/dots-mode used to find
  // the min/max via Math.min(...data)/Math.max(...data) — spreading a large
  // array as call arguments overflows the engine's argument-count limit well
  // before GRAPH_WINDOW's 600-sample cap would ever let an array get this
  // big. The 150k size is load-bearing: V8 throws above ~125k spread
  // arguments (measured), so the array keeps a safe margin — do not shrink it.
  //
  // Rendering 150k samples in jsdom (dots mode alone builds 150k <circle>
  // elements) takes ~2s bare, but several times that under coverage
  // instrumentation on a slow CI runner — which blew the old shared 20s
  // budget on CI's coverage step (informational, continue-on-error) on
  // consecutive runs. 60s per mode is headroom for the instrumented render;
  // the coverage is unchanged.
  it(
    'flow mode renders a very large data array without blowing the call stack',
    () => {
      const large = Array.from({ length: 150_000 }, (_, i) => i);
      expect(() => render(<Sparkline data={large} mode="flow" />)).not.toThrow();
    },
    60_000,
  );

  it(
    'dots mode renders a very large data array without blowing the call stack',
    () => {
      const large = Array.from({ length: 150_000 }, (_, i) => i);
      expect(() => render(<Sparkline data={large} mode="dots" />)).not.toThrow();
    },
    60_000,
  );

  it('bars mode draws one bar per sample, a baseline and the head marker', () => {
    render(<Sparkline data={DATA} mode="bars" />);
    expect(document.querySelectorAll('.sp-bar')).toHaveLength(DATA.length);
    expect(document.querySelector('line')).not.toBeNull();
    // Two head circles: the glow ring and the solid dot.
    expect(document.querySelectorAll('circle')).toHaveLength(2);
    expect(document.querySelector('linearGradient')).not.toBeNull();
  });

  it('keeps every bar on the baseline — the minimum stub never dips below it', () => {
    render(<Sparkline data={DATA} mode="bars" />);
    const baseline = 40 - 3; // height - PAD
    // barPath starts at the bar's bottom-left corner (M{x},{y+bh}), so the
    // first y in each path is the bar's bottom edge. The window minimum maps
    // onto the baseline; its 2px stub must sit ON the line, not sink through
    // it (the old Math.max(2, ...) stub sank 2px below, reading as a dip
    // below zero).
    const bottoms = Array.from(document.querySelectorAll('.sp-bar')).map(bar => {
      const m = bar.getAttribute('d')?.match(/^M[\d.-]+,([\d.]+)/);
      return m?.[1] === undefined ? NaN : Number(m[1]);
    });
    expect(bottoms).toHaveLength(DATA.length);
    for (const bottom of bottoms) {
      expect(bottom).toBeLessThanOrEqual(baseline);
    }
  });

  it('keeps the solid head dot above the baseline when the newest sample is the minimum', () => {
    // A series whose LAST sample is the window minimum, so the head marker
    // rides the clamped stub instead of sinking below the line.
    render(<Sparkline data={[18, 16, 10]} mode="bars" />);
    const baseline = 40 - 3;
    // Second circle is the solid dot (r=2.4); the first is the faint glow ring.
    const solid = document.querySelectorAll('circle')[1];
    const cy = Number(solid.getAttribute('cy'));
    const r = Number(solid.getAttribute('r'));
    expect(cy + r).toBeLessThanOrEqual(baseline);
  });

  it('pops the newest bar and its marker only after the first paint', () => {
    const { rerender } = render(<Sparkline data={DATA} mode="bars" />);
    // First paint: staggered intro rise only, nothing popped yet.
    expect(document.querySelector('.sp-bar.pop')).toBeNull();
    expect(document.querySelector('.sp-head-pop')).toBeNull();
    // A new batch arrives → exactly the newest bar and both ball circles pop.
    rerender(<Sparkline data={[...DATA, 20]} mode="bars" />);
    expect(document.querySelectorAll('.sp-bar.pop')).toHaveLength(1);
    expect(document.querySelectorAll('.sp-head-pop')).toHaveLength(2);
    // Older bars keep their plain class (no pop) — only the newest pops.
    expect(document.querySelectorAll('.sp-bar:not(.pop)')).toHaveLength(DATA.length);
  });

  it('welds the ball to the newest bar through the pop/rise animation', () => {
    const { rerender } = render(<Sparkline data={DATA} mode="bars" />);
    // First paint: the ball group rides the staggered intro rise — it waits
    // the newest bar's delay ((n−1)·10ms = 40ms) and carries the bar's full
    // height, so it starts on the flat stub and rises with the bar instead
    // of hovering above it.
    const riseBall = document.querySelector('g.sp-head-ride-rise') as SVGElement | null;
    expect(riseBall).not.toBeNull();
    // DATA = [10,14,12,18,16]: lo=10, hi=18 → sy = 34/8 = 4.25; the newest
    // sample 16 sits at 37 − 6·4.25 = 11.5, so the bar is 37 − 11.5 = 25.5.
    expect(riseBall?.style.getPropertyValue('--sp-bar-h')).toBe('25.5px');
    expect(riseBall?.style.animationDelay).toBe('40ms');
    // A new batch: the group switches to the pop ride. The appended sample 20
    // is the new max (37 − 10·3.4 = 3), so the bar height is 34.
    rerender(<Sparkline data={[...DATA, 20]} mode="bars" />);
    const popBall = document.querySelector('g.sp-head-ride-pop') as SVGElement | null;
    expect(popBall).not.toBeNull();
    expect(popBall?.style.getPropertyValue('--sp-bar-h')).toBe('34.0px');
    expect(document.querySelector('g.sp-head-ride-rise')).toBeNull();
    // The ride is a group transform — the ball's resting cy still sits 1px
    // above the newest bar's top (3 − 1), unchanged by the animation.
    const solid = document.querySelectorAll('circle')[1];
    expect(Number(solid.getAttribute('cy'))).toBe(2);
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