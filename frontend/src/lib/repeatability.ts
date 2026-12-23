/**
 * `src-tauri/src/repeatability.rs`'s `assess_repeatability`, mirrored for
 * demo mode (`src/demo/ipc.ts`'s `repeatability_report` case) — reuses the
 * same `median`/`stdDev` helpers `verdict.ts` already mirrors from the same
 * Rust module, so the two mirrors can't drift against each other.
 */
import type { MetricVariance, RepeatabilityReport, RunRecord, SceneRepeatability } from './api';
import { median, stdDev } from './verdict';

function metricVariance(values: number[]): MetricVariance {
  const n = values.length;
  if (n === 0) {
    return { run_count: 0, mean: 0, median: 0, min: 0, max: 0, spread: 0, std_dev: 0, cv: 0 };
  }
  const mean = values.reduce((s, v) => s + v, 0) / n;
  const min = Math.min(...values);
  const max = Math.max(...values);
  const std_dev = stdDev(values);
  return {
    run_count: n,
    mean,
    median: median(values),
    min,
    max,
    spread: max - min,
    std_dev,
    cv: mean !== 0 ? std_dev / mean : 0,
  };
}

/** `repeatability::assess_repeatability`: groups by scene identity (name +
 * macro hash + fingerprint, falling back to name + macro hash for legacy
 * fingerprint-less runs), excludes contaminated runs from every group's
 * variance, and reports the report-wide median avg-FPS CV. */
export function assessRepeatability(runs: RunRecord[]): RepeatabilityReport {
  const groups = new Map<string, RunRecord[]>();
  for (const r of runs) {
    const key = `${r.scene_name}\u0000${r.scene_macro_hash}\u0000${r.scene_fingerprint}`;
    const g = groups.get(key);
    if (g === undefined) groups.set(key, [r]);
    else g.push(r);
  }

  let singleRunScenes = 0;
  let contaminatedRunsExcluded = 0;
  const reportGroups: SceneRepeatability[] = [];
  const avgCvs: number[] = [];

  for (const members of groups.values()) {
    const clean = members.filter((r) => !r.contaminated);
    const excluded = members.length - clean.length;
    contaminatedRunsExcluded += excluded;

    if (clean.length < 2) {
      if (clean.length === 1) singleRunScenes += 1;
      continue;
    }

    const avg = clean.map((r) => r.stats.avg_fps);
    const low = clean.map((r) => r.stats.low_1pct_fps);
    const hitches = clean.map((r) => r.stats.hitch_count);
    const mixedHardware = clean
      .slice(1)
      .some(
        (r, i) =>
          r.hardware.cpu_name !== clean[i].hardware.cpu_name ||
          r.hardware.gpu_name !== clean[i].hardware.gpu_name,
      );

    const avgVar = metricVariance(avg);
    avgCvs.push(avgVar.cv);
    reportGroups.push({
      scene_name: clean[0].scene_name,
      scene_macro_hash: clean[0].scene_macro_hash,
      run_count: clean.length,
      excluded_contaminated: excluded,
      avg_fps: avgVar,
      low_1pct_fps: metricVariance(low),
      hitch_count: metricVariance(hitches),
      mixed_hardware: mixedHardware,
    });
  }

  // Scene name then macro hash, same ordering `BTreeMap` gives the Rust side.
  reportGroups.sort((a, b) =>
    a.scene_name !== b.scene_name
      ? a.scene_name.localeCompare(b.scene_name)
      : a.scene_macro_hash.localeCompare(b.scene_macro_hash),
  );

  return {
    groups: reportGroups,
    single_run_scenes: singleRunScenes,
    contaminated_runs_excluded: contaminatedRunsExcluded,
    avg_fps_cv_median: avgCvs.length === 0 ? null : median(avgCvs),
  };
}
