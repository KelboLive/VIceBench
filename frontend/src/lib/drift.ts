/**
 * Regression-watch drift computation — a pure mirror of `src-tauri/src/watch.rs`'s
 * `compute_drift`, extracted into its own module so it can be unit-tested
 * (vitest) without the demo harness. The Rust side asserts the same shared
 * vectors from `src/test-vectors/drift-vectors.json` (via `include_str!`), so
 * the two implementations can never drift silently.
 *
 * Keep this file in lockstep with `watch.rs`: same check order, same defaults,
 * same call semantics. The comparison set is every run of the same scene
 * (name + identity) excluding the baseline run itself and any contaminated
 * run (the exclusion count is surfaced in the summary); the baseline must
 * still be in the history or the verdict reports `BaselineMissing` instead of
 * comparing against nothing. Reuses the A/B verdict's median / std-dev /
 * noise-band helpers — no new math.
 */
import type { DriftVerdict, RunRecord, Watch } from './api';
import { median, noiseBand, sceneIdentitiesMatch, stdDev } from './verdict';

/** `ab_test::MIN_RUNS_PER_ARM` (reached through `watch.rs`) — the same floor
 * before any call: a Bessel-corrected std dev from fewer than three
 * comparison runs is too noisy to justify a LikelyReal/WithinNoise call. */
const MIN_COMPARISON_RUNS = 3;

/**
 * `watch::compute_drift` — the drift verdict for one watch from all known
 * runs: the baseline run vs every other run of the same scene (name +
 * identity). A re-recorded scene (different input, route or start state)
 * doesn't count — same identity rule the A/B verdict uses. Contaminated runs
 * are excluded from the comparison set (their stats were measured under
 * background-load contention) and the exclusion count is surfaced in the
 * summary.
 */
export function computeDrift(watch: Watch, runs: RunRecord[]): DriftVerdict {
  const verdict: DriftVerdict = {
    watch_id: watch.id,
    scene_name: watch.scene_name,
    scene_macro_hash: watch.scene_macro_hash,
    baseline_run_id: watch.baseline_run_id,
    baseline_avg_fps: 0,
    comparison_run_count: 0,
    excluded_contaminated: 0,
    comparison_avg_fps_median: 0,
    avg_fps_delta: 0,
    avg_fps_delta_pct: 0,
    noise_band: 0,
    call: 'BaselineMissing',
    summary: '',
  };

  // The comparison set: runs of this exact scene (name + identity), excluding
  // the baseline run itself. Identity is strict on fingerprints, content-hash
  // fallback when either side is legacy (empty fingerprint) — mirrors
  // `watch.rs`'s comparison filter. Contaminated runs are excluded too: they
  // were measured while background load competed for resources, so their
  // stats are unreliable — the exclusion count is surfaced in the summary.
  const sceneRuns = runs.filter(
    (r) =>
      r.scene_name === watch.scene_name &&
      sceneIdentitiesMatch(
        r.scene_macro_hash,
        r.scene_fingerprint,
        watch.scene_macro_hash,
        watch.scene_fingerprint,
      ) &&
      r.id !== watch.baseline_run_id,
  );
  const comparison = sceneRuns.filter((r) => !r.contaminated).map((r) => r.stats.avg_fps);
  verdict.excluded_contaminated = sceneRuns.length - comparison.length;
  verdict.comparison_run_count = comparison.length;

  // The exclusion note, appended to every summary when non-zero: a comparison
  // set that silently lost runs is exactly what the reader needs to know
  // before trusting the call. Mirrors `watch.rs`.
  const excludedNote =
    verdict.excluded_contaminated > 0
      ? ` ${verdict.excluded_contaminated} contaminated run(s) were excluded from the comparison.`
      : '';

  // The baseline run must still be in the history — if it was deleted (or
  // never exported to this machine), say so instead of comparing against
  // nothing.
  const baseline = runs.find((r) => r.id === watch.baseline_run_id);
  if (baseline === undefined) {
    verdict.summary = `The baseline run ${watch.baseline_run_id} is no longer in the history — re-pin the watch to restore it.${excludedNote}`;
    return verdict;
  }
  verdict.baseline_avg_fps = baseline.stats.avg_fps;

  if (comparison.length === 0) {
    verdict.call = 'NoComparison';
    verdict.summary = `No runs of "${watch.scene_name}" recorded since the baseline — nothing to compare yet.${excludedNote}`;
    return verdict;
  }

  verdict.comparison_avg_fps_median = median(comparison);

  if (comparison.length < MIN_COMPARISON_RUNS) {
    verdict.call = 'InsufficientData';
    verdict.summary = `Only ${comparison.length} of ${MIN_COMPARISON_RUNS} comparison runs collected — keep running before a call.${excludedNote}`;
    return verdict;
  }

  // Decision band: the comparison set's own run-to-run std dev. The baseline
  // is a single run, so its spread is unmeasurable and enters the quadrature
  // as 0 — the band is the noise the comparison set itself shows.
  const band = noiseBand(0, stdDev(comparison));
  const delta = verdict.comparison_avg_fps_median - verdict.baseline_avg_fps;
  const pct = verdict.baseline_avg_fps !== 0 ? (delta / verdict.baseline_avg_fps) * 100 : 0;
  verdict.noise_band = band;
  verdict.avg_fps_delta = delta;
  verdict.avg_fps_delta_pct = pct;

  if (Math.abs(delta) > band) {
    verdict.call = 'LikelyReal';
    verdict.summary =
      delta < 0
        ? `avg-FPS dropped ${Math.abs(pct).toFixed(1)}% vs the baseline — beyond the run-to-run noise band, likely a real regression.${excludedNote}`
        : `avg-FPS gained ${pct.toFixed(1)}% vs the baseline — beyond the run-to-run noise band, likely a real improvement.${excludedNote}`;
  } else {
    verdict.call = 'WithinNoise';
    verdict.summary = `avg-FPS held within the run-to-run noise band of the baseline (${pct >= 0 ? '+' : ''}${pct.toFixed(1)}% vs baseline).${excludedNote}`;
  }
  return verdict;
}