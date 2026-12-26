// @vitest-environment jsdom
/**
 * FrameGraph — the big frame-time graph: empty state, the three spark styles,
 * snapped axis labels, and the hover crosshair/tip. Props only, no store.
 */
import { describe, expect, it } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

import type { Snapshot } from '../lib/api';
import { FrameGraph } from './FrameGraph';
import { downsample } from '../lib/frame-graph';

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
    vram_budget_mb: 8192,
    vram_valid: true,
    gpu: { util_percent: null, power_watts: null, core_clock_mhz: null, mem_clock_mhz: null, temp_c: null },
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
    expect(screen.getByText(/The graph starts/)).toBeInTheDocument();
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

  it('tells the time by the samples, not by how many there are', () => {
    // PresentMon at 250 frames a second, 40 minutes after opening VIceBench.
    const samples = Array.from({ length: 601 }, (_, i) => snapshot(4, 2_400_000 + i * 4));
    render(<FrameGraph samples={samples} mode="flow" />);
    const labels = Array.from(document.querySelectorAll('.axis-x span')).map(s => s.textContent);
    expect(labels).toEqual(['-2.4s', '-1.6s', '-0.8s', 'now']);
  });
});

describe('downsample', () => {
  it('passes small runs through unchanged (bucket size 1, index = position)', () => {
    const vals = [16.6, 17.2, 18.0];
    const { pts, bucketSize } = downsample(vals, 1000);
    expect(bucketSize).toBe(1);
    expect(pts).toEqual(vals.map((v, i) => ({ v, idx: i })));
  });

  it('caps a long run at the max and keeps the true extremes', () => {
    // 2,000 samples with a spike and a valley buried mid-run.
    const vals = Array.from({ length: 2000 }, (_, i) => 16 + (i % 7) * 0.1);
    vals[1234] = 99.9; // spike
    vals[567] = 8.0; // valley
    const { pts, bucketSize } = downsample(vals, 1000);
    expect(pts.length).toBeLessThanOrEqual(1000);
    expect(bucketSize).toBeGreaterThan(1);
    const vs = pts.map(p => p.v);
    expect(Math.min(...vs)).toBe(8.0);
    expect(Math.max(...vs)).toBe(99.9);
    // Every point keeps its ORIGINAL index, so the x-axis stays in real time.
    for (const p of pts) expect(p.idx).toBeGreaterThanOrEqual(0);
    expect(pts[pts.length - 1].idx).toBeLessThan(2000);
  });

  it('emits each bucket in time order, whichever extreme came first', () => {
    // 4 samples, maxPoints 2 → one bucket of all four. Min first: [10, 20, 5, 30]
    // → min at idx 2, max at idx 3 → emitted 5 then 30.
    expect(downsample([10, 20, 5, 30], 2).pts).toEqual([
      { v: 5, idx: 2 },
      { v: 30, idx: 3 },
    ]);
    // Max first: [30, 5, 20, 10] → max at idx 0, min at idx 1 → emitted 30 then 5.
    expect(downsample([30, 5, 20, 10], 2).pts).toEqual([
      { v: 30, idx: 0 },
      { v: 5, idx: 1 },
    ]);
  });
});

describe('FrameGraph long-run rendering', () => {
  it('bars mode caps the rendered bars at the downsample limit', () => {
    const samples = Array.from({ length: 3000 }, (_, i) => snapshot(16 + (i % 5) * 0.2, i * 100));
    render(<FrameGraph samples={samples} mode="bars" />);
    const bars = document.querySelectorAll('.sp-bar');
    expect(bars.length).toBeGreaterThan(0);
    expect(bars.length).toBeLessThanOrEqual(1000);
  });

  it('the hover tip reads the TRUE sample under the pointer, not a bucket extreme', () => {
    // Distinct value per sample so the tip can only match the exact index.
    const samples = Array.from({ length: 2000 }, (_, i) => snapshot(16 + i * 0.001, i * 100));
    const { container } = render(<FrameGraph samples={samples} mode="bars" />);
    const svg = container.querySelector('svg') as SVGSVGElement;
    svg.getBoundingClientRect = () => new DOMRect(0, 0, W, 200);

    const slot = (W - PAD_L - PAD) / samples.length;
    const target = 1500;
    fireEvent.mouseMove(svg, { clientX: PAD_L + target * slot + slot / 2, clientY: 50 });
    const tip = container.querySelector('.chart-tip') as HTMLElement;
    expect(tip).toHaveTextContent(`t ${(target * 0.1).toFixed(1)}s · ${(16 + target * 0.001).toFixed(2)} ms`);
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