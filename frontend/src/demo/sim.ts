/**
 * The live benchmark simulation — the in-flight run's sample/hitch series,
 * advanced in real time. Owns the mutable `sim` binding (only `startRun`
 * reassigns it). Imports rng/constants/data downward; it deliberately does NOT
 * import the demo state or IPC modules, so the sim ↔ state cycle is broken
 * (`finishRun`, which needs the demo state, lives in demoState.ts instead).
 */

import type { Hitch, RunStatus, SceneRow, Snapshot } from '../lib/api';
import { SAMPLE_MS, SIM_SAMPLE_CAP } from './constants';
import { CONFIG, SCENES } from './data';
import { clamp, mulberry32, round1, round2 } from './rng';
import { DEMO_VRAM_BUDGET_MB, NO_GPU_TELEMETRY, percentileLow } from './series';

// ── Live simulation ─────────────────────────────────────────────────────

export interface Sim {
  /** Scene index of the run in flight (or the last one, while idle). */
  sceneIndex: number;
  /** Wall-clock ms when the current run started. */
  runStartedAt: number;
  /** When the idle gap ends (0 while running). */
  idleUntil: number;
  /** The run's sample/hitch series so far, capped to `SIM_SAMPLE_CAP` (oldest
   * entries drop first) so an unusually long run can't grow these without
   * bound. `sampleCount`/`hitchCount` keep the true running totals regardless
   * of capping, so progress reporting (`RunStatus`) stays accurate even past
   * the cap. */
  samples: Snapshot[];
  hitches: Hitch[];
  /** True running counts — NOT `samples.length`/`hitches.length`, which stop
   * growing once the cap trims the stored arrays. */
  sampleCount: number;
  hitchCount: number;
  /** t_ms of the last generated sample (0 when the run has none yet). */
  lastSampleT: number;
  /** Generator state carried between batches. */
  rng: () => number;
  framePhase: number;
  cpuPhase: number;
  ramPhase: number;
  vramPhase: number;
  spikeCooldown: number;
  recentFrames: number[];
}

export let sim: Sim | null = null;

/**
 * The mutable generator state shared by the preseed loop and the live tick —
 * everything that advances from sample to sample. Extracted so both loops call
 * one `nextSample` instead of carrying two near-identical copies of the math
 * (the duplication is what let them drift; a single source keeps them in step).
 */
interface GenState {
  rng: () => number;
  framePhase: number;
  cpuPhase: number;
  ramPhase: number;
  vramPhase: number;
  spikeCooldown: number;
  recentFrames: number[];
}

/**
 * Advance the generator one sample and return it (plus the hitch it triggered,
 * if any). Mutates `g`'s phases/cooldown/recent window in place. The frame time
 * wanders around a ~10.5 ms center with occasional spikes; cpu/ram/vram ride
 * slow sine phases with noise; a frame more than 2× the rolling 30-sample
 * baseline is a hitch.
 */
function nextSample(g: GenState, t: number): { sample: Snapshot; hitch: Hitch | null } {
  const wander = Math.sin(g.framePhase) * 1.1 + Math.sin(g.framePhase * 2.7) * 0.45;
  g.framePhase += 0.011;
  let frameMs = 10.5 + wander + (g.rng() - 0.5) * 1.6;
  if (g.spikeCooldown > 0) g.spikeCooldown -= 1;
  else if (g.rng() < 0.008) {
    frameMs = 20 + g.rng() * 40;
    g.spikeCooldown = 2;
  }
  frameMs = clamp(frameMs, 8, 60);

  g.recentFrames.push(frameMs);
  if (g.recentFrames.length > 30) g.recentFrames.shift();
  let baseline = 0;
  for (const v of g.recentFrames) baseline += v;
  baseline /= g.recentFrames.length;
  let hitch: Hitch | null = null;
  if (frameMs > Math.max(8, baseline * 2)) {
    hitch = { t_ms: t, frame_ms: round2(frameMs), over_baseline_ms: round2(frameMs - baseline) };
  }

  g.cpuPhase += 0.006;
  g.ramPhase += 0.0025;
  g.vramPhase += 0.0035;
  const sample: Snapshot = {
    t_ms: t,
    fps: round1(1000 / frameMs),
    frame_ms: round2(frameMs),
    cpu_process_percent: round1(clamp(46 + Math.sin(g.cpuPhase) * 9 + (g.rng() - 0.5) * 7, 35, 60)),
    cpu_system_percent: round1(clamp(29 + Math.sin(g.cpuPhase * 1.31 + 2.1) * 7 + (g.rng() - 0.5) * 5, 20, 40)),
    ram_process_mb: Math.round(clamp(7400 + Math.sin(g.ramPhase) * 1100 + (g.rng() - 0.5) * 220, 6000, 9000)),
    ram_system_used_mb: Math.round(clamp(15800 + Math.sin(g.ramPhase * 0.71 + 1.3) * 3200 + (g.rng() - 0.5) * 380, 12000, 20000)),
    vram_used_mb: Math.round(clamp(7300 + Math.sin(g.vramPhase) * 1050 + (g.rng() - 0.5) * 160, 6000, 9000)),
    vram_budget_mb: DEMO_VRAM_BUDGET_MB,
    vram_valid: true,
    gpu: NO_GPU_TELEMETRY,
  };
  return { sample, hitch };
}

/** Start (or continue) a run on the given scene, `elapsedS` seconds in. */
/** A run with no scene selected: whatever the person does themselves. */
export const FREE_DRIVE = -1;

export function sceneOf(index: number): SceneRow | undefined {
  if (index !== FREE_DRIVE) return SCENES[index];
  return {
    ...SCENES[0],
    name: 'Free Drive',
    category: '',
    starting_checkpoint: '',
    requires_mods: [],
    scene_state: null,
  };
}

export function startRun(sceneIndex: number, elapsedS: number, seed: number): void {
  const rng = mulberry32(seed);
  const samples: Snapshot[] = [];
  const hitches: Hitch[] = [];
  let t = 0;
  const g: GenState = {
    rng,
    framePhase: rng() * 6.283,
    cpuPhase: rng() * 6.283,
    ramPhase: rng() * 6.283,
    vramPhase: rng() * 6.283,
    spikeCooldown: 0,
    recentFrames: [],
  };

  const preCount = Math.floor((elapsedS * 1000) / SAMPLE_MS);
  for (let i = 0; i < preCount; i++) {
    const { sample, hitch } = nextSample(g, t);
    samples.push(sample);
    if (hitch !== null) hitches.push(hitch);
    t += SAMPLE_MS;
  }

  // Defensive cap (see `SIM_SAMPLE_CAP`): `preCount` only ever reflects the
  // seeded elapsed time (today just the 60 s preseed), far under the cap, but
  // apply it here too so a future caller passing a larger `elapsedS` can't
  // seed an uncapped array. `sampleCount`/`hitchCount` keep the true count
  // seeded, independent of any trimming.
  const sampleCount = samples.length;
  const hitchCount = hitches.length;
  const cappedSamples = samples.length > SIM_SAMPLE_CAP ? samples.slice(-SIM_SAMPLE_CAP) : samples;
  const cappedHitches = hitches.length > SIM_SAMPLE_CAP ? hitches.slice(-SIM_SAMPLE_CAP) : hitches;

  sim = {
    sceneIndex,
    runStartedAt: Date.now() - elapsedS * 1000,
    idleUntil: 0,
    samples: cappedSamples,
    hitches: cappedHitches,
    sampleCount,
    hitchCount,
    lastSampleT: t,
    rng: g.rng,
    framePhase: g.framePhase,
    cpuPhase: g.cpuPhase,
    ramPhase: g.ramPhase,
    vramPhase: g.vramPhase,
    spikeCooldown: g.spikeCooldown,
    recentFrames: g.recentFrames,
  };
}

/** Generate the samples due between the last batch and now. */
export function advanceSamples(s: Sim, nowMs: number): Snapshot[] {
  const fresh: Snapshot[] = [];
  const targetT = Math.floor((nowMs - s.runStartedAt) / SAMPLE_MS) * SAMPLE_MS;
  // A `GenState` view over the live sim so `nextSample` drives it the same way
  // it drives the preseed loop. `recentFrames` is the shared array (its
  // mutations carry over); the scalar phases are written back after each call.
  const g: GenState = {
    rng: s.rng,
    framePhase: s.framePhase,
    cpuPhase: s.cpuPhase,
    ramPhase: s.ramPhase,
    vramPhase: s.vramPhase,
    spikeCooldown: s.spikeCooldown,
    recentFrames: s.recentFrames,
  };
  while (s.lastSampleT < targetT) {
    const t = s.lastSampleT + SAMPLE_MS;
    const { sample, hitch } = nextSample(g, t);
    s.framePhase = g.framePhase;
    s.cpuPhase = g.cpuPhase;
    s.ramPhase = g.ramPhase;
    s.vramPhase = g.vramPhase;
    s.spikeCooldown = g.spikeCooldown;
    if (hitch !== null) {
      s.hitches.push(hitch);
      s.hitchCount += 1;
      // Cap the stored series (see `SIM_SAMPLE_CAP`): drop the oldest hitch
      // once over the cap so an unusually long run can't grow this array
      // without bound. `hitchCount` keeps the true running total.
      if (s.hitches.length > SIM_SAMPLE_CAP) s.hitches.shift();
    }
    s.samples.push(sample);
    s.sampleCount += 1;
    // Cap the stored series (see `SIM_SAMPLE_CAP`): drop the oldest sample
    // once over the cap so an unusually long run can't grow this array
    // without bound. `sampleCount` keeps the true running total.
    if (s.samples.length > SIM_SAMPLE_CAP) s.samples.shift();
    s.lastSampleT = t;
    fresh.push(sample);
  }
  return fresh;
}

export function runStatusOf(s: Sim | null): RunStatus | null {
  if (!s || s.idleUntil !== 0) return null;
  // The scene backing this run can vanish mid-run (`delete_scene` has no
  // busy guard, so the Scenes tab can delete the very scene a benchmark or
  // suite is currently running) — fall back rather than crash, the same way
  // `suiteStatus()`'s `SCENES[demo.selectedScene]?.name ?? null` already does
  // for the analogous suite-side lookup.
  const scene = sceneOf(s.sceneIndex);
  const elapsedS = (Date.now() - s.runStartedAt) / 1000;
  // Live percentile lows over the run's samples so far — the same formula the
  // end-of-run Stats uses (series.ts `percentileLow`), mirroring the backend's
  // `run_record::live_fps_percentile_lows` so the HUD's live reading and the
  // saved report's final reading agree. (0.0, 0.0) with no samples yet.
  const fpsSorted = s.samples.map((sample) => sample.fps).sort((a, b) => a - b);
  return {
    scene_name: scene?.name ?? '',
    scene_starting_checkpoint: scene?.starting_checkpoint ?? '',
    scene_requires_mods: scene?.requires_mods ?? [],
    low_1pct_fps: fpsSorted.length === 0 ? 0 : round1(percentileLow(fpsSorted, 0.01)),
    low_0_1pct_fps: fpsSorted.length === 0 ? 0 : round1(percentileLow(fpsSorted, 0.001)),
    elapsed_s: round2(elapsedS),
    target_s: CONFIG.benchmark_duration_s,
    progress: clamp(elapsedS / CONFIG.benchmark_duration_s, 0, 1),
    sample_count: s.sampleCount,
    hitch_count: s.hitchCount,
  };
}
