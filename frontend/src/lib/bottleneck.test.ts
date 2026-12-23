/**
 * Pure-logic tests for the CPU/GPU-bound bottleneck classification in
 * lib/bottleneck.ts — the classify/windowed-majority steps that mirror
 * `src-tauri/src/bottleneck.rs`, plus the live badge's flip-after-3-windows
 * hysteresis that only exists on this (frontend) side.
 */
import { describe, expect, it } from 'vitest';

import {
  classifyTick,
  liveBottleneckVerdict,
  windowedMajorities,
  type BottleneckTick,
  type TickClass,
} from './bottleneck';

function tick(cpuProcessPercent: number, gpuUtilPercent: number | null): BottleneckTick {
  return { cpu_process_percent: cpuProcessPercent, gpu: { util_percent: gpuUtilPercent } };
}

describe('classifyTick', () => {
  it('classifies GpuBound at or above the 95% threshold', () => {
    expect(classifyTick(10, 95)).toBe('GpuBound');
    expect(classifyTick(10, 99.9)).toBe('GpuBound');
  });

  it('classifies CpuBound when GPU is low and CPU is high', () => {
    expect(classifyTick(80, 69.9)).toBe('CpuBound');
    expect(classifyTick(100, 0)).toBe('CpuBound');
  });

  it('a low GPU reading alone is not enough for CpuBound', () => {
    expect(classifyTick(50, 40)).toBe('Balanced');
  });

  it('classifies Balanced for everything else with GPU data', () => {
    expect(classifyTick(50, 80)).toBe('Balanced');
    expect(classifyTick(0, 94.9)).toBe('Balanced');
  });

  it('classifies Unknown when GPU util is absent', () => {
    expect(classifyTick(99, null)).toBe('Unknown');
  });

  it('the 95 / 70+80 boundaries are exact', () => {
    expect(classifyTick(0, 95)).toBe('GpuBound');
    expect(classifyTick(100, 70)).toBe('Balanced');
    expect(classifyTick(80, 69)).toBe('CpuBound');
    expect(classifyTick(79.9, 69)).toBe('Balanced');
  });
});

describe('windowedMajorities', () => {
  it('buckets ticks into fixed-size windows and takes each one\'s majority', () => {
    const classes: TickClass[] = [
      'GpuBound', 'GpuBound', 'GpuBound',
      'CpuBound', 'CpuBound', 'CpuBound',
    ];
    expect(windowedMajorities(classes, 3)).toEqual(['GpuBound', 'CpuBound']);
  });

  it('keeps a short trailing window', () => {
    const classes: TickClass[] = ['GpuBound', 'GpuBound', 'CpuBound'];
    expect(windowedMajorities(classes, 2)).toEqual(['GpuBound', 'CpuBound']);
  });

  it('smooths a single spike within one window', () => {
    const classes: TickClass[] = [...Array(19).fill('GpuBound' as TickClass), 'CpuBound'];
    expect(windowedMajorities(classes, 20)).toEqual(['GpuBound']);
  });

  it('is empty for empty input', () => {
    expect(windowedMajorities([], 20)).toEqual([]);
  });

  it('is empty for a zero window size', () => {
    expect(windowedMajorities(['GpuBound'], 0)).toEqual([]);
  });

  it('breaks ties in favor of a real class over Unknown', () => {
    expect(windowedMajorities(['CpuBound', 'Unknown'], 2)).toEqual(['CpuBound']);
  });
});

describe('liveBottleneckVerdict', () => {
  it('is Unknown for an empty sample series', () => {
    expect(liveBottleneckVerdict([])).toBe('Unknown');
  });

  it('is Unknown until GPU telemetry is seen at all', () => {
    const samples = Array.from({ length: 100 }, () => tick(90, null));
    expect(liveBottleneckVerdict(samples)).toBe('Unknown');
  });

  it('flips to GpuBound after 3 consecutive matching windows', () => {
    // 3 full windows (20 ticks each) of clean GpuBound data.
    const samples = Array.from({ length: 60 }, () => tick(10, 99));
    expect(liveBottleneckVerdict(samples)).toBe('GpuBound');
  });

  it('does not flip on only 2 consecutive matching windows', () => {
    const samples = Array.from({ length: 40 }, () => tick(10, 99));
    expect(liveBottleneckVerdict(samples)).toBe('Unknown');
  });

  it('a one-off noisy window does not toggle an established verdict', () => {
    // 3 windows of GpuBound (flips to GpuBound), then 1 window of CpuBound
    // (not enough on its own to flip again), then back to GpuBound.
    const gpuWindow = () => Array.from({ length: 20 }, () => tick(10, 99));
    const cpuWindow = () => Array.from({ length: 20 }, () => tick(95, 10));
    const samples = [...gpuWindow(), ...gpuWindow(), ...gpuWindow(), ...cpuWindow(), ...gpuWindow()];
    expect(liveBottleneckVerdict(samples)).toBe('GpuBound');
  });

  it('does flip once a new class holds for 3 consecutive windows', () => {
    const gpuWindow = () => Array.from({ length: 20 }, () => tick(10, 99));
    const cpuWindow = () => Array.from({ length: 20 }, () => tick(95, 10));
    const samples = [
      ...gpuWindow(), ...gpuWindow(), ...gpuWindow(),
      ...cpuWindow(), ...cpuWindow(), ...cpuWindow(),
    ];
    expect(liveBottleneckVerdict(samples)).toBe('CpuBound');
  });
});
