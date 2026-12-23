// @vitest-environment jsdom
/**
 * BottleneckBadge — render tests for every verdict, including the dimmed
 * "—" placeholder when GPU telemetry is unavailable.
 */
import { describe, expect, it } from 'vitest';
import { render, screen } from '@testing-library/react';

import { BottleneckBadge } from './BottleneckBadge';

describe('BottleneckBadge', () => {
  it('shows a dimmed dash when the verdict is Unknown (no GPU data)', () => {
    render(<BottleneckBadge verdict="Unknown" />);
    const badge = screen.getByText('—');
    expect(badge.className).toContain('pill');
    expect(badge.className).not.toContain('accent');
    expect(badge.className).not.toContain('warn');
    expect(badge.className).not.toContain('good');
  });

  it('labels GpuBound as "GPU-bound"', () => {
    render(<BottleneckBadge verdict="GpuBound" />);
    expect(screen.getByText('GPU-bound').className).toContain('accent');
  });

  it('labels CpuBound as "CPU-bound"', () => {
    render(<BottleneckBadge verdict="CpuBound" />);
    expect(screen.getByText('CPU-bound').className).toContain('warn');
  });

  it('labels Balanced as "Balanced"', () => {
    render(<BottleneckBadge verdict="Balanced" />);
    expect(screen.getByText('Balanced').className).toContain('good');
  });
});
