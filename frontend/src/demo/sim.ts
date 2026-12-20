/**
 * The live benchmark simulation — the in-flight run's sample/hitch series,
 * advanced in real time. Owns the mutable `sim` binding (only `startRun`
 * reassigns it). Imports rng/constants/data downward; it deliberately does NOT
 * import the demo state or IPC modules, so the sim ↔ state cycle is broken
 * (`finishRun`, which needs the demo state, lives in demoState.ts instead).
 */

import type { Hitch, RunStatus, Snapshot } from '../lib/api';
import { SAMPLE_MS, SIM_SAMPLE_CAP } from './constants';
import { CONFIG, SCENES } from './data';
import { clamp, mulberry32, round1, round2 } from './rng';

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

/** Start (or continue) a run on the given scene, `elapsedS` seconds in. */
export function startRun(sceneIndex: number, elapsedS: number, seed: number): void {
  const rng = mulberry32(seed);
  const samples: Snapshot[] = [];
  const hitches: Hitch[] = [];
  let t = 0;
  let framePhase = rng() * 6.283;
  let cpuPhase = rng() * 6.283;
  let ramPhase = rng() * 6.283;
  let vramPhase = rng() * 6.283;
  let spikeCooldown = 0;
  const recent: number[] = [];
  const center = 10.5;
  const spikeChance = 0.008;

  const preCount = Math.floor((elapsedS * 1000) / SAMPLE_MS);
  for (let i = 0; i < preCount; i++) {
    const wander = Math.sin(framePhase) * 1.1 + Math.sin(framePhase * 2.7) * 0.45;
    framePhase += 0.011;
    let frameMs = center + wander + (rng() - 0.5) * 1.6;
    if (spikeCooldown > 0) spikeCooldown -= 1;
    else if (rng() < spikeChance) {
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
      vram_valid: true,
    });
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
    rng,
    framePhase,
    cpuPhase,
    ramPhase,
    vramPhase,
    spikeCooldown,
    recentFrames: recent,
  };
}

/** Generate the samples due between the last batch and now. */
export function advanceSamples(s: Sim, nowMs: number): Snapshot[] {
  const fresh: Snapshot[] = [];
  const targetT = Math.floor((nowMs - s.runStartedAt) / SAMPLE_MS) * SAMPLE_MS;
  while (s.lastSampleT < targetT) {
    const t = s.lastSampleT + SAMPLE_MS;
    const wander = Math.sin(s.framePhase) * 1.1 + Math.sin(s.framePhase * 2.7) * 0.45;
    s.framePhase += 0.011;
    let frameMs = 10.5 + wander + (s.rng() - 0.5) * 1.6;
    if (s.spikeCooldown > 0) s.spikeCooldown -= 1;
    else if (s.rng() < 0.008) {
      frameMs = 20 + s.rng() * 40;
      s.spikeCooldown = 2;
    }
    frameMs = clamp(frameMs, 8, 60);

    s.recentFrames.push(frameMs);
    if (s.recentFrames.length > 30) s.recentFrames.shift();
    let baseline = 0;
    for (const v of s.recentFrames) baseline += v;
    baseline /= s.recentFrames.length;
    if (frameMs > Math.max(8, baseline * 2)) {
      s.hitches.push({ t_ms: t, frame_ms: round2(frameMs), over_baseline_ms: round2(frameMs - baseline) });
      s.hitchCount += 1;
      // Cap the stored series (see `SIM_SAMPLE_CAP`): drop the oldest hitch
      // once over the cap so an unusually long run can't grow this array
      // without bound. `hitchCount` keeps the true running total.
      if (s.hitches.length > SIM_SAMPLE_CAP) s.hitches.shift();
    }

    s.cpuPhase += 0.006;
    s.ramPhase += 0.0025;
    s.vramPhase += 0.0035;
    const sample: Snapshot = {
      t_ms: t,
      fps: round1(1000 / frameMs),
      frame_ms: round2(frameMs),
      cpu_process_percent: round1(clamp(46 + Math.sin(s.cpuPhase) * 9 + (s.rng() - 0.5) * 7, 35, 60)),
      cpu_system_percent: round1(clamp(29 + Math.sin(s.cpuPhase * 1.31 + 2.1) * 7 + (s.rng() - 0.5) * 5, 20, 40)),
      ram_process_mb: Math.round(clamp(7400 + Math.sin(s.ramPhase) * 1100 + (s.rng() - 0.5) * 220, 6000, 9000)),
      ram_system_used_mb: Math.round(clamp(15800 + Math.sin(s.ramPhase * 0.71 + 1.3) * 3200 + (s.rng() - 0.5) * 380, 12000, 20000)),
      vram_used_mb: Math.round(clamp(7300 + Math.sin(s.vramPhase) * 1050 + (s.rng() - 0.5) * 160, 6000, 9000)),
      vram_valid: true,
    };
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
  const scene = SCENES[s.sceneIndex];
  const elapsedS = (Date.now() - s.runStartedAt) / 1000;
  return {
    scene_name: scene.name,
    scene_starting_checkpoint: scene.starting_checkpoint,
    scene_requires_mods: scene.requires_mods,
    elapsed_s: round2(elapsedS),
    target_s: CONFIG.benchmark_duration_s,
    progress: clamp(elapsedS / CONFIG.benchmark_duration_s, 0, 1),
    sample_count: s.sampleCount,
    hitch_count: s.hitchCount,
  };
}
