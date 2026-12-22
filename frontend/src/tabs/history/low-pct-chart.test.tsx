// @vitest-environment jsdom
/**
 * LowPctHistoryChart — the "Lows over time" view: empty state, that both
 * series render, that the x-axis spans the true bucket range, and that each
 * point's native tooltip reports its own bucket's value (not a cumulative
 * one — see run_record.rs's low_pct_over_time doc comment for why that
 * matters).
 */
import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';

import type { LowPctPoint } from '../../lib/api';
import { LowPctHistoryChart } from './low-pct-chart';

function point(t_ms: number, low1: number, low01: number): LowPctPoint {
  return { t_ms, low_1pct_fps: low1, low_0_1pct_fps: low01 };
}

describe('LowPctHistoryChart empty state', () => {
  it('shows a note instead of a chart when a run predates this history', () => {
    render(<LowPctHistoryChart history={[]} />);
    expect(screen.getByText(/recorded before this chart existed/)).toBeInTheDocument();
    expect(document.querySelector('.chart-wrap')).toBeNull();
  });
});

describe('LowPctHistoryChart with data', () => {
  const history = [point(0, 58, 50), point(5_000, 60, 55), point(10_000, 20, 15), point(15_000, 59, 52)];

  it('draws both series as separate paths in their own colors', () => {
    render(<LowPctHistoryChart history={history} />);
    const paths = document.querySelectorAll('svg > path');
    expect(paths).toHaveLength(2);
    const strokes = Array.from(paths).map(p => (p as SVGPathElement).style.stroke);
    expect(strokes).toContain('var(--accent)');
    expect(strokes).toContain('var(--accent2)');
  });

  it('draws one point per bucket for each series', () => {
    render(<LowPctHistoryChart history={history} />);
    expect(document.querySelectorAll('svg circle')).toHaveLength(history.length * 2);
  });

  it("labels the x-axis from the run's own start and end, not a fixed window", () => {
    render(<LowPctHistoryChart history={history} />);
    // First tick is the run's first bucket (t=0s); last is its last (15s).
    expect(screen.getByText('0s')).toBeInTheDocument();
    expect(screen.getByText('15s')).toBeInTheDocument();
  });

  it("reports each bucket's own low in its tooltip, not diluted by the rest of the run", () => {
    render(<LowPctHistoryChart history={history} />);
    // The rough third bucket (20/15 fps) must read as rough on its own
    // point, not some blended figure closer to the calm 58-60 fps buckets.
    expect(screen.getByText(/1% low 20\.0 fps/)).toBeInTheDocument();
    expect(screen.getByText(/0\.1% low 15\.0 fps/)).toBeInTheDocument();
  });

  it('shows a legend naming both series and the bucket width', () => {
    render(<LowPctHistoryChart history={history} />);
    expect(screen.getByText('1% low')).toBeInTheDocument();
    expect(screen.getByText('0.1% low')).toBeInTheDocument();
    expect(screen.getByText(/5s bucket/)).toBeInTheDocument();
  });
});
