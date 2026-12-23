/**
 * CPU/GPU-bound bottleneck classification, computed frontend-side from the
 * per-tick `cpu_process_percent`/`gpu.util_percent` telemetry the Dashboard
 * already receives every tick — so the LIVE badge needs no new wire field
 * (see `src-tauri/src/bottleneck.rs`, which this mirrors for the classify +
 * windowed-majority steps). The per-run summary (`Stats.bottleneck`,
 * `BottleneckSummary` in `api.generated.ts`) is computed by that Rust module
 * instead, using the identical thresholds and window size, so the live badge
 * and the saved run's one-line summary never disagree about what counts as
 * "GPU-bound" for the same data.
 *
 * `liveBottleneckVerdict` additionally applies the hysteresis the live badge
 * needs but the per-run summary doesn't: a verdict only "flips" to a new
 * class once `CONSECUTIVE_WINDOWS_TO_FLIP` windows in a row agree on it, so
 * a single noisy ~1s window can't toggle the badge back and forth.
 */

/** Mirrors `crate::bottleneck::TickClass`. */
export type TickClass = 'GpuBound' | 'CpuBound' | 'Balanced' | 'Unknown';

/** The dashboard polls the backend at ~20 Hz (`Monitor::poll`'s 50ms
 *  `min_interval`) — one window's worth of ticks for an ~1s bucket. */
export const TICK_HZ = 20;

/** Ticks per ~1s classification window. */
export const WINDOW_TICKS = TICK_HZ;

/** Consecutive majority-matching windows (~3s) required before the live
 *  verdict flips to a different class. */
export const CONSECUTIVE_WINDOWS_TO_FLIP = 3;

/** One tick's classification — see `TickClass`'s Rust-side doc for the exact
 *  thresholds this mirrors. */
export function classifyTick(cpuProcessPercent: number, gpuUtilPercent: number | null): TickClass {
  if (gpuUtilPercent === null) return 'Unknown';
  if (gpuUtilPercent >= 95.0) return 'GpuBound';
  if (gpuUtilPercent < 70.0 && cpuProcessPercent >= 80.0) return 'CpuBound';
  return 'Balanced';
}

const REAL_CLASSES: TickClass[] = ['GpuBound', 'CpuBound', 'Balanced'];

/** The majority classification of one bucket of ticks, matching the Rust
 *  side's `majority`: `Unknown` only wins when there isn't a single
 *  real-class tick in the bucket at all — even a 1-tick real-class count
 *  beats any number of `Unknown` ticks. Among the real classes, ties are
 *  broken by a fixed priority (GpuBound > CpuBound > Balanced). An empty
 *  bucket has no ticks to judge, so it's `Unknown`. */
function majorityOf(classes: TickClass[]): TickClass {
  const counts: Record<TickClass, number> = { GpuBound: 0, CpuBound: 0, Balanced: 0, Unknown: 0 };
  for (const c of classes) counts[c]++;
  let best: TickClass = 'Unknown';
  let bestCount = 0;
  for (const c of REAL_CLASSES) {
    if (counts[c] > bestCount) {
      best = c;
      bestCount = counts[c];
    }
  }
  return best;
}

/** Buckets `classes` into fixed `windowTicks`-wide windows (the last window
 *  may be shorter) and returns each window's own majority classification. */
export function windowedMajorities(classes: TickClass[], windowTicks = WINDOW_TICKS): TickClass[] {
  if (windowTicks <= 0 || classes.length === 0) return [];
  const windows: TickClass[] = [];
  for (let i = 0; i < classes.length; i += windowTicks) {
    windows.push(majorityOf(classes.slice(i, i + windowTicks)));
  }
  return windows;
}

/** The subset of a `Snapshot` this module reads — kept narrow so callers
 *  (and tests) don't have to construct a full `Snapshot`. */
export interface BottleneckTick {
  cpu_process_percent: number;
  gpu: { util_percent: number | null };
}

/** The live, spike-resistant bottleneck verdict for a run-so-far sample
 * series: classifies every tick, buckets into ~1s windows, takes each
 * window's majority, and only flips the displayed verdict once
 * `consecutiveToFlip` windows in a row agree on a class different from the
 * one currently shown — so a single noisy window can't toggle the badge.
 * `'Unknown'` (rendered as a dimmed "—") until that happens at least once,
 * including for an empty series. */
export function liveBottleneckVerdict(
  samples: BottleneckTick[],
  windowTicks = WINDOW_TICKS,
  consecutiveToFlip = CONSECUTIVE_WINDOWS_TO_FLIP,
): TickClass {
  const classes = samples.map(s => classifyTick(s.cpu_process_percent, s.gpu.util_percent));
  const windows = windowedMajorities(classes, windowTicks);

  let current: TickClass = 'Unknown';
  let streakClass: TickClass | null = null;
  let streak = 0;
  for (const w of windows) {
    streak = w === streakClass ? streak + 1 : 1;
    streakClass = w;
    if (streak >= consecutiveToFlip) {
      current = w;
    }
  }
  return current;
}
