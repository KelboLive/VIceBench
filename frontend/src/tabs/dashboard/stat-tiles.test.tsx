// @vitest-environment jsdom
/**
 * StatTiles — pure render tests for the GPU tile's unavailable-state
 * handling, mirroring the HUD's Vram/Gpu 'n/a' + explanatory-tooltip
 * contract (see hud.test.ts). Other tiles are covered indirectly through
 * Dashboard.test.tsx; this file exists for the GPU n/a/tooltip distinction
 * that test doesn't exercise.
 */
import { describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';

import type { Snapshot } from '../../lib/api';
import { StatTiles } from './stat-tiles';
import { GPU_TIP, GPU_UNAVAILABLE_TIP, VRAM_TIP, VRAM_UNAVAILABLE_TIP } from './meta';

/** Hovers a tile and reads its Tooltip bubble's text, past the component's
 *  flicker-guard show delay. */
function tipTextOf(tile: Element): string {
  vi.useFakeTimers();
  try {
    fireEvent.mouseEnter(tile);
    act(() => {
      vi.advanceTimersByTime(350);
    });
    return document.querySelector('[role="tooltip"]')?.textContent ?? '';
  } finally {
    vi.useRealTimers();
  }
}

function snapshot(overrides: Partial<Snapshot> = {}): Snapshot {
  return {
    t_ms: 1000,
    fps: 60,
    frame_ms: 16.6,
    cpu_process_percent: 25,
    cpu_system_percent: 10,
    ram_process_mb: 4096,
    ram_system_used_mb: 16384,
    vram_used_mb: 6144,
    vram_budget_mb: 8192,
    vram_valid: true,
    gpu: { util_percent: null, power_watts: null, core_clock_mhz: null, mem_clock_mhz: null, temp_c: null },
    ...overrides,
  };
}

const baseProps = {
  fpsSeries: [],
  cpuSeries: [],
  vramSeries: [],
  ramSeries: [],
  gpuUtilSeries: [],
  low1pct: 0,
  low01pct: 0,
  sparkMode: 'bars' as const,
};

describe('StatTiles GPU tile — no data yet', () => {
  it('shows the dash placeholder before the first snapshot, with the generic tip', () => {
    render(<StatTiles {...baseProps} latest={null} />);
    expect(tipTextOf(screen.getByText('GPU').closest('.tile') as HTMLElement)).toBe(GPU_TIP);
    const value = screen.getByText('GPU').closest('.tile')!.querySelector('.value')!;
    expect(value.textContent).toBe('—');
  });
});

describe('StatTiles GPU tile — unavailable (non-NVIDIA GPU, no NVML, or a failed query)', () => {
  it('shows a clear "n/a", not a bare dash, with an explanatory tooltip', () => {
    render(<StatTiles {...baseProps} latest={snapshot()} />);
    const tile = screen.getByText('GPU').closest('.tile')!;
    expect(tipTextOf(tile)).toBe(GPU_UNAVAILABLE_TIP);
    expect(tile.querySelector('.value')!.textContent).toBe('n/a');
    // No '%' unit rendered alongside an unavailable reading.
    expect(tile.querySelector('.value small')).toBeNull();
  });
});

describe('StatTiles GPU tile — telemetry available', () => {
  it('rounds the utilization percent and renders the generic tip', () => {
    render(
      <StatTiles
        {...baseProps}
        latest={snapshot({ gpu: { util_percent: 42.6, power_watts: 120, core_clock_mhz: 1800, mem_clock_mhz: 7000, temp_c: 67 } })}
      />,
    );
    const tile = screen.getByText('GPU').closest('.tile')!;
    expect(tipTextOf(tile)).toBe(GPU_TIP);
    expect(tile.querySelector('.value')!.textContent).toBe('43%');
  });
});

describe('StatTiles VRAM tile — no data yet', () => {
  it('shows the dash placeholder before the first snapshot, with the generic tip', () => {
    render(<StatTiles {...baseProps} latest={null} />);
    const tile = screen.getByText('VRAM').closest('.tile')!;
    expect(tipTextOf(tile)).toBe(VRAM_TIP);
    expect(tile.querySelector('.value')!.textContent).toBe('—');
  });
});

describe('StatTiles VRAM tile — unavailable (monitor down or a failed poll)', () => {
  it('shows a clear "n/a", not 0.0/0.0, with an explanatory tooltip', () => {
    render(<StatTiles {...baseProps} latest={snapshot({ vram_valid: false, vram_used_mb: 0, vram_budget_mb: 0 })} />);
    const tile = screen.getByText('VRAM').closest('.tile')!;
    expect(tipTextOf(tile)).toBe(VRAM_UNAVAILABLE_TIP);
    expect(tile.querySelector('.value')!.textContent).toBe('n/a');
    expect(tile.querySelector('.value small')).toBeNull();
  });
});

describe('StatTiles VRAM tile — real reading', () => {
  it('renders used/budget in GB with the generic tip', () => {
    render(<StatTiles {...baseProps} latest={snapshot({ vram_used_mb: 6144, vram_budget_mb: 8192 })} />);
    const tile = screen.getByText('VRAM').closest('.tile')!;
    expect(tipTextOf(tile)).toBe(VRAM_TIP);
    expect(tile.querySelector('.value')!.textContent).toBe('6.0 / 8.0GB');
  });

  it('colors the value warn as usage nears budget, and bad once at/over it', () => {
    const { rerender } = render(
      <StatTiles {...baseProps} latest={snapshot({ vram_used_mb: 7500, vram_budget_mb: 8192 })} />,
    );
    let value = screen.getByText('VRAM').closest('.tile')!.querySelector('.value') as HTMLElement;
    expect(value.style.color).toBe('var(--warn)');

    rerender(<StatTiles {...baseProps} latest={snapshot({ vram_used_mb: 8100, vram_budget_mb: 8192 })} />);
    value = screen.getByText('VRAM').closest('.tile')!.querySelector('.value') as HTMLElement;
    expect(value.style.color).toBe('var(--bad)');

    rerender(<StatTiles {...baseProps} latest={snapshot({ vram_used_mb: 4000, vram_budget_mb: 8192 })} />);
    value = screen.getByText('VRAM').closest('.tile')!.querySelector('.value') as HTMLElement;
    expect(value.style.color).toBe('');
  });
});

describe('StatTiles — bottleneck badge', () => {
  it('defaults to the dimmed "—" placeholder when no verdict is passed', () => {
    render(<StatTiles {...baseProps} latest={snapshot()} />);
    const tile = screen.getByText('GPU').closest('.tile')!;
    expect(tile.querySelector('.pill')!.textContent).toBe('—');
  });

  it('renders the GPU-bound badge next to the GPU tile', () => {
    render(<StatTiles {...baseProps} latest={snapshot()} bottleneckVerdict="GpuBound" />);
    const tile = screen.getByText('GPU').closest('.tile')!;
    expect(tile.querySelector('.pill')!.textContent).toBe('GPU-bound');
  });

  it('renders the CPU-bound badge next to the GPU tile', () => {
    render(<StatTiles {...baseProps} latest={snapshot()} bottleneckVerdict="CpuBound" />);
    const tile = screen.getByText('GPU').closest('.tile')!;
    expect(tile.querySelector('.pill')!.textContent).toBe('CPU-bound');
  });
});
