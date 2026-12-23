/**
 * Coherent synthetic frame-time series + run stats, mirroring the backend's
 * `metrics.rs` hitch rule shape and `run_record::Stats::compute`. Imports only
 * the leaf helpers (rng, constants), so nothing here can cycle.
 */

import type { BottleneckSummary, GpuStatsSummary, GpuTelemetry, Hitch, SegmentStats, Snapshot, Stats } from '../lib/api';
import { SAMPLE_MS } from './constants';
import { clamp, mulberry32, round1, round2 } from './rng';

/** The demo sim has no real NVIDIA hardware to read, so every GPU telemetry
 * field is always unavailable here — same shape a real run gets on a
 * non-NVIDIA machine (see `gpu_telemetry::GpuTelemetry`). */
export const NO_GPU_TELEMETRY: GpuTelemetry = {
  util_percent: null,
  power_watts: null,
  core_clock_mhz: null,
  mem_clock_mhz: null,
  temp_c: null,
};

/** The demo's fixed DXGI VRAM budget — mirrors a real driver budget sitting
 *  at (not above) the adapter's total dedicated VRAM, same `gpu_vram_total_mb`
 *  the demo's hardware picture reports (see `demo/data.ts`). */
export const DEMO_VRAM_BUDGET_MB = 16384;

/** See [`NO_GPU_TELEMETRY`] — mirrors `run_record::GpuStatsSummary::default()`. */
const NO_GPU_STATS: GpuStatsSummary = {
  avg_util_percent: null,
  peak_util_percent: null,
  avg_power_watts: null,
  peak_power_watts: null,
  avg_core_clock_mhz: null,
  peak_core_clock_mhz: null,
  avg_mem_clock_mhz: null,
  peak_mem_clock_mhz: null,
  avg_temp_c: null,
  peak_temp_c: null,
};

/** The demo sim never has GPU telemetry (see [`NO_GPU_TELEMETRY`]), so there's
 *  no honest bottleneck verdict to report either — mirrors
 *  `run_record::BottleneckSummary::default()`. */
const NO_BOTTLENECK: BottleneckSummary = {
  gpu_bound_percent: null,
  cpu_bound_percent: null,
  balanced_percent: null,
};

// ── Sample generation ───────────────────────────────────────────────────

export interface SeriesSpec {
  /** Seed for the series' RNG. */
  seed: number;
  /** Center of the frame-time distribution, in ms (~10.5 ≈ 95 fps). */
  frameMsCenter: number;
  /** Per-sample chance of a 20–60 ms spike. */
  spikeChance: number;
  /** How many samples to generate (120 s at 10 Hz = 1200). */
  count: number;
}

export interface Series {
  samples: Snapshot[];
  hitches: Hitch[];
}

/**
 * One coherent frame-time series: mostly 8–13 ms with a slow wander,
 * occasional 20–60 ms spikes, and CPU/RAM/VRAM drifting in their ranges.
 * Hitches follow the backend's rule shape — a frame over the larger of the
 * floor and `multiplier ×` the rolling baseline (metrics.rs `HitchDetector`)
 * — approximated here: a rolling mean over the last 30 samples instead of
 * the backend's rolling median over 120, and `over_baseline_ms` measured
 * against the baseline rather than the threshold. Synthetic data, so the
 * numbers are coherent rather than identical.
 */
export function generateSeries(spec: SeriesSpec): Series {
  const rng = mulberry32(spec.seed);
  const samples: Snapshot[] = [];
  const hitches: Hitch[] = [];
  let t = 0;
  let framePhase = rng() * 6.283;
  let cpuPhase = rng() * 6.283;
  let ramPhase = rng() * 6.283;
  let vramPhase = rng() * 6.283;
  let spikeCooldown = 0;
  const recent: number[] = [];

  for (let i = 0; i < spec.count; i++) {
    const wander = Math.sin(framePhase) * 1.1 + Math.sin(framePhase * 2.7) * 0.45;
    framePhase += 0.011;
    let frameMs = spec.frameMsCenter + wander + (rng() - 0.5) * 1.6;
    if (spikeCooldown > 0) {
      spikeCooldown -= 1;
    } else if (rng() < spec.spikeChance) {
      frameMs = 20 + rng() * 40;
      spikeCooldown = 2;
    }
    frameMs = clamp(frameMs, 8, 60);

    recent.push(frameMs);
    if (recent.length > 30) recent.shift();
    let baseline = 0;
    for (const v of recent) baseline += v;
    baseline /= recent.length;
    if (frameMs > Math.max(8, baseline * 2)) {
      hitches.push({ t_ms: t, frame_ms: round2(frameMs), over_baseline_ms: round2(frameMs - baseline) });
    }

    cpuPhase += 0.006;
    ramPhase += 0.0025;
    vramPhase += 0.0035;
    samples.push({
      t_ms: t,
      fps: round1(1000 / frameMs),
      frame_ms: round2(frameMs),
      cpu_process_percent: round1(clamp(46 + Math.sin(cpuPhase) * 9 + (rng() - 0.5) * 7, 35, 60)),
      cpu_system_percent: round1(clamp(29 + Math.sin(cpuPhase * 1.31 + 2.1) * 7 + (rng() - 0.5) * 5, 20, 40)),
      ram_process_mb: Math.round(clamp(7400 + Math.sin(ramPhase) * 1100 + (rng() - 0.5) * 220, 6000, 9000)),
      ram_system_used_mb: Math.round(clamp(15800 + Math.sin(ramPhase * 0.71 + 1.3) * 3200 + (rng() - 0.5) * 380, 12000, 20000)),
      vram_used_mb: Math.round(clamp(7300 + Math.sin(vramPhase) * 1050 + (rng() - 0.5) * 160, 6000, 9000)),
      vram_budget_mb: DEMO_VRAM_BUDGET_MB,
      vram_valid: true,
      gpu: NO_GPU_TELEMETRY,
    });
    t += SAMPLE_MS;
  }
  return { samples, hitches };
}

// ── Stats — mirrors `run_record::Stats::compute` ────────────────────────

function percentile(sorted: number[], fraction: number): number {
  return sorted[Math.round((sorted.length - 1) * fraction)];
}

/** The slowest `fraction` of frames, averaged — the "1% low" a player feels.
 * Exported so the live sim's `RunStatus` (sim.ts) reports the same figure the
 * end-of-run `Stats` does, mirroring the backend's shared
 * `run_record::percentile_low_of_sorted`. */
export function percentileLow(sorted: number[], fraction: number): number {
  const count = Math.max(1, Math.ceil(sorted.length * fraction));
  let sum = 0;
  for (let i = 0; i < count; i++) sum += sorted[i];
  return sum / count;
}

export function computeStats(samples: Snapshot[], hitches: Hitch[]): Stats {
  const n = samples.length;
  if (n === 0) {
    return {
      sample_count: 0, duration_s: 0, avg_fps: 0, min_fps: 0, max_fps: 0,
      low_1pct_fps: 0, low_0_1pct_fps: 0, frame_ms_p50: 0, frame_ms_p95: 0, frame_ms_p99: 0,
      avg_cpu_process_percent: 0, peak_cpu_process_percent: 0, avg_cpu_system_percent: 0,
      avg_vram_mb: 0, peak_vram_mb: 0, vram_budget_mb: null, vram_available: false, avg_ram_process_mb: 0, peak_ram_process_mb: 0,
      hitch_count: 0, hitch_total_extra_ms: 0, worst_hitch_ms: 0, gpu: NO_GPU_STATS,
      bottleneck: NO_BOTTLENECK,
    };
  }
  const fpsSorted = samples.map((s) => s.fps).sort((a, b) => a - b);
  const frameSorted = samples.map((s) => s.frame_ms).sort((a, b) => a - b);
  const mean = (f: (s: Snapshot) => number) => samples.reduce((a, s) => a + f(s), 0) / n;
  const max = (f: (s: Snapshot) => number) => samples.reduce((a, s) => Math.max(a, f(s)), -Infinity);
  // VRAM stats come only from samples whose poll returned a real reading —
  // mirrors `run_record::Stats::compute` (failed polls carry a degraded 0.0
  // and must not drag the average down).
  const vramReadings = samples.filter((s) => s.vram_valid).map((s) => s.vram_used_mb);
  const vramMean = vramReadings.length === 0 ? 0 : vramReadings.reduce((a, v) => a + v, 0) / vramReadings.length;
  const vramPeak = vramReadings.length === 0 ? 0 : Math.max(...vramReadings);
  // Latest valid reading, mirroring `run_record::Stats::compute` — the
  // budget is effectively constant per run, not something to average/peak.
  const lastValidVram = [...samples].reverse().find((s) => s.vram_valid);
  const vramBudget = lastValidVram === undefined ? null : lastValidVram.vram_budget_mb;
  return {
    sample_count: n,
    duration_s: round2((samples[n - 1].t_ms - samples[0].t_ms) / 1000),
    avg_fps: round1(mean((s) => s.fps)),
    min_fps: round1(fpsSorted[0]),
    max_fps: round1(fpsSorted[n - 1]),
    low_1pct_fps: round1(percentileLow(fpsSorted, 0.01)),
    low_0_1pct_fps: round1(percentileLow(fpsSorted, 0.001)),
    frame_ms_p50: round2(percentile(frameSorted, 0.5)),
    frame_ms_p95: round2(percentile(frameSorted, 0.95)),
    frame_ms_p99: round2(percentile(frameSorted, 0.99)),
    avg_cpu_process_percent: round1(mean((s) => s.cpu_process_percent)),
    peak_cpu_process_percent: round1(max((s) => s.cpu_process_percent)),
    avg_cpu_system_percent: round1(mean((s) => s.cpu_system_percent)),
    avg_vram_mb: round1(vramMean),
    peak_vram_mb: round1(vramPeak),
    vram_budget_mb: vramBudget,
    vram_available: vramReadings.length > 0,
    avg_ram_process_mb: round1(mean((s) => s.ram_process_mb)),
    peak_ram_process_mb: round1(max((s) => s.ram_process_mb)),
    hitch_count: hitches.length,
    hitch_total_extra_ms: round1(hitches.reduce((a, h) => a + h.over_baseline_ms, 0)),
    worst_hitch_ms: round1(hitches.reduce((a, h) => Math.max(a, h.frame_ms), 0)),
    gpu: NO_GPU_STATS,
    bottleneck: NO_BOTTLENECK,
  };
}

/** How many equal-duration segments a run splits into — mirrors the backend's
 *  `run_record::SEGMENT_COUNT` (four, VIrage's "quarter phases"). */
const SEGMENT_COUNT = 4;

/**
 * Splits a run's samples into four equal-duration segments by timestamp and
 * computes per-segment stats — mirrors `run_record::compute_segments`. The
 * demo's stand-in so the detail panel exercises the per-pass breakdown.
 */
export function computeSegments(samples: Snapshot[], hitches: Hitch[]): SegmentStats[] {
  if (samples.length === 0) return [];
  const firstT = samples[0].t_ms;
  const lastT = samples[samples.length - 1].t_ms;
  const totalMs = lastT - firstT;
  const totalFrames = samples.reduce((a, s) => a + s.frame_ms, 0);
  const segments: SegmentStats[] = [];
  for (let i = 0; i < SEGMENT_COUNT; i++) {
    const start = firstT + (totalMs * i) / SEGMENT_COUNT;
    const end = i + 1 === SEGMENT_COUNT ? lastT : firstT + (totalMs * (i + 1)) / SEGMENT_COUNT;
    const segSamples = samples.filter((s) => s.t_ms >= start && (i + 1 === SEGMENT_COUNT || s.t_ms < end));
    const segHitches = hitches.filter((h) => h.t_ms >= start && (i + 1 === SEGMENT_COUNT || h.t_ms < end));
    const share = totalFrames > 0 ? (100 * segSamples.reduce((a, s) => a + s.frame_ms, 0)) / totalFrames : 0;
    segments.push({ index: i, frame_share_percent: round1(share), stats: computeStats(segSamples, segHitches) });
  }
  return segments;
}