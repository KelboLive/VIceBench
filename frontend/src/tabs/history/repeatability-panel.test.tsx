// @vitest-environment jsdom
/**
 * RepeatabilityCard — the per-scene CV table fetched from the backend's
 * `repeatability_report` command. Mocks the api module directly (the
 * component owns its own fetch, unlike the other History cards which are
 * pure presentational).
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, render, screen, within } from '@testing-library/react';

import type { RepeatabilityReport } from '../../lib/api';
import { RepeatabilityCard } from './repeatability-panel';

const { apiMock } = vi.hoisted(() => ({
  apiMock: { repeatabilityReport: vi.fn() },
}));

vi.mock('../../lib/api', () => ({ api: apiMock }));

function metricVariance(mean: number, cv: number) {
  const std_dev = mean * cv;
  return {
    run_count: 2,
    mean,
    median: mean,
    min: mean - std_dev,
    max: mean + std_dev,
    spread: std_dev * 2,
    std_dev,
    cv,
  };
}

beforeEach(() => {
  apiMock.repeatabilityReport.mockReset();
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('RepeatabilityCard', () => {
  it('renders nothing while the report has no multi-run groups', async () => {
    apiMock.repeatabilityReport.mockResolvedValue({
      groups: [],
      single_run_scenes: 3,
      contaminated_runs_excluded: 0,
      avg_fps_cv_median: null,
    } satisfies RepeatabilityReport);

    const { container } = render(<RepeatabilityCard historyCount={3} />);
    await act(async () => {});
    expect(container).toBeEmptyDOMElement();
  });

  it('shows a table row per scene, tone-coloring low and high CV, and flags mixed hardware', async () => {
    const report: RepeatabilityReport = {
      groups: [
        {
          scene_name: 'Quiet Highway',
          scene_macro_hash: 'h1',
          run_count: 4,
          excluded_contaminated: 0,
          avg_fps: metricVariance(100, 0.01), // below the "good" cut point
          low_1pct_fps: metricVariance(70, 0.01),
          hitch_count: metricVariance(2, 0.01),
          mixed_hardware: false,
        },
        {
          scene_name: 'Noisy Downtown',
          scene_macro_hash: 'h2',
          run_count: 3,
          excluded_contaminated: 1,
          avg_fps: metricVariance(80, 0.15), // above the "warn" cut point
          low_1pct_fps: metricVariance(50, 0.15),
          hitch_count: metricVariance(5, 0.15),
          mixed_hardware: true,
        },
      ],
      single_run_scenes: 1,
      contaminated_runs_excluded: 1,
      avg_fps_cv_median: 0.08,
    };
    apiMock.repeatabilityReport.mockResolvedValue(report);

    render(<RepeatabilityCard historyCount={8} />);
    await act(async () => {});

    expect(screen.getByText('Repeatability')).toBeInTheDocument();
    expect(screen.getByText('Quiet Highway')).toBeInTheDocument();
    expect(screen.getByText('Noisy Downtown')).toBeInTheDocument();

    const quietRow = screen.getByText('Quiet Highway').closest('tr');
    expect(quietRow).not.toBeNull();
    const quietCv = within(quietRow as HTMLElement).getAllByText('1.0%')[0];
    expect(quietCv).toHaveClass('pill', 'good');

    const noisyRow = screen.getByText('Noisy Downtown').closest('tr');
    expect(noisyRow).not.toBeNull();
    const noisyCv = within(noisyRow as HTMLElement).getAllByText('15.0%')[0];
    expect(noisyCv).toHaveClass('pill', 'warn');
    expect(within(noisyRow as HTMLElement).getByText('Mixed HW')).toBeInTheDocument();
    expect(within(noisyRow as HTMLElement).getByText(/contaminated run/)).toBeInTheDocument();

    // The headline median CV, and the single-run-scene footnote.
    expect(screen.getByText('8.0%')).toBeInTheDocument();
    expect(screen.getByText(/1 scene\(s\) run only once/)).toBeInTheDocument();
  });

  it('refetches when the history count changes', async () => {
    apiMock.repeatabilityReport.mockResolvedValue({
      groups: [],
      single_run_scenes: 0,
      contaminated_runs_excluded: 0,
      avg_fps_cv_median: null,
    } satisfies RepeatabilityReport);

    const { rerender } = render(<RepeatabilityCard historyCount={5} />);
    await act(async () => {});
    expect(apiMock.repeatabilityReport).toHaveBeenCalledTimes(1);

    rerender(<RepeatabilityCard historyCount={6} />);
    await act(async () => {});
    expect(apiMock.repeatabilityReport).toHaveBeenCalledTimes(2);
  });
});
