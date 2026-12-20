// @vitest-environment jsdom
/**
 * FrameGraph — the big frame-time graph: empty state, the three spark styles,
 * snapped axis labels, and the hover crosshair/tip. Props only, no store.
 */
import { describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

import type { Snapshot } from '../lib/api';
import { FrameGraph } from './FrameGraph';

function snapshot(frame_ms: number, t_ms: number): Snapshot {
  return {
    t_ms,
    fps: 1000 / frame_ms,
    frame_ms,
    cpu_process_percent: 25,
    cpu_system_percent: 10,
    ram_process_mb: 4096,
    ram_system_used_mb: 16384,
    vram_used_mb: 6144,
    vram_valid: true,
  };
}

const SAMPLES = [snapshot(16.6, 0), snapshot(17.2, 100), snapshot(18.0, 200)];

// Drawing-surface constants mirrored from FrameGraph (not exported).
const W = 1120;
const PAD_L = 34;
const PAD = 10;

describe('FrameGraph empty state', () => {
  it('shows the compare hint when there are no samples', () => {
    render(<FrameGraph samples={[]} mode="bars" />);
    expect(screen.getByText(/No frame samples yet/)).toBeInTheDocument();
    expect(document.querySelector('.chart-wrap')).toBeNull();
  });
});

describe('FrameGraph series styles', () => {
  it('bars mode draws one bar per sample; only the newest pops', () => {
    render(<FrameGraph samples={SAMPLES} mode="bars" />);
    const bars = document.querySelectorAll('.sp-bar');
    expect(bars).toHaveLength(3);
    expect(bars[0]).toHaveClass('live');
    expect(bars[1]).toHaveClass('live');
    expect(bars[2]).toHaveClass('pop');
    expect(document.querySelector('linearGradient')).not.toBeNull();
  });

  it('dots mode draws one circle per sample plus the connector', () => {
    render(<FrameGraph samples={SAMPLES} mode="dots" />);
    // 3 sample circles + the 2 latest-point marker circles.
    expect(document.querySelectorAll('circle')).toHaveLength(5);
    expect(document.querySelector('path')).not.toBeNull();
    expect(document.querySelector('linearGradient')).toBeNull();
  });

  it('flow mode draws a gradient-filled area and the line', () => {
    render(<FrameGraph samples={SAMPLES} mode="flow" />);
    const gradient = document.querySelector('linearGradient');
    expect(gradient).not.toBeNull();
    expect(gradient?.id).toMatch(/area$/);
    expect(document.querySelector('path[fill^="url(#"]')).not.toBeNull();
  });
});

describe('FrameGraph axes', () => {
  it('renders y gridline labels snapped to round ms values', () => {
    render(<FrameGraph samples={SAMPLES} mode="bars" />);
    const labels = Array.from(document.querySelectorAll('.axis-y span')).map(s => s.textContent);
    expect(labels).toEqual(['16', '18']);
  });

  it('renders x time labels ending in "now"', () => {
    render(<FrameGraph samples={SAMPLES} mode="bars" />);
    const labels = Array.from(document.querySelectorAll('.axis-x span')).map(s => s.textContent);
    expect(labels).toHaveLength(4);
    expect(labels[3]).toBe('now');
  });
});

describe('FrameGraph hover', () => {
  it('crosshair + tip follow the pointer and hide on leave', () => {
    const { container } = render(<FrameGraph samples={SAMPLES} mode="bars" />);
    const svg = container.querySelector('svg') as SVGSVGElement;
    // jsdom does no layout — give the SVG a real box so the pointer maps
    // into viewBox space 1:1.
    svg.getBoundingClientRect = () => new DOMRect(0, 0, W, 200);

    const tip = container.querySelector('.chart-tip') as HTMLElement;
    expect(tip).toHaveStyle({ display: 'none' });

    const slot = (W - PAD_L - PAD) / SAMPLES.length;
    fireEvent.mouseMove(svg, { clientX: PAD_L + slot / 2, clientY: 50 });
    expect(tip).toHaveTextContent('t 0.0s · 16.60 ms');
    expect(tip).toHaveStyle({ display: 'block' });
    expect(container.querySelector('line[stroke-dasharray="3 3"]')).not.toBeNull();
    expect(container.querySelector('circle[r="4"]')).not.toBeNull();

    // Hover the newest slot instead.
    fireEvent.mouseMove(
      svg,
      { clientX: PAD_L + (SAMPLES.length - 1) * slot + slot / 2, clientY: 50 },
    );
    expect(tip).toHaveTextContent('t 0.2s · 18.00 ms');

    fireEvent.mouseLeave(svg);
    expect(tip).toHaveStyle({ display: 'none' });
    expect(container.querySelector('line[stroke-dasharray="3 3"]')).toBeNull();
  });
});