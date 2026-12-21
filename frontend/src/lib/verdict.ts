/**
 * A/B verdict computation — a pure mirror of `src-tauri/src/ab_test.rs`'s
 * `compute_verdict`, extracted from demo.ts into its own module so it can be
 * unit-tested (vitest) without the demo harness. The Rust side asserts the
 * same shared vectors from `src/test-vectors/verdict-vectors.json` (via
 * `include_str!`), so the two implementations can never drift silently.
 *
 * Keep this file in lockstep with `ab_test.rs`: same check order, same
 * defaults, same call semantics. Runs tagged with this test id but replaying
 * a different scene (or, on the Settings axis, differing outside the target
 * setting), or flagged as contaminated by background load, are excluded from
 * the aggregation and flagged in the fairness checklist; hardware/driver
 * drift is flagged but doesn't exclude (warn-level, mirroring capture time).
 */
import type { AbTest, AbVerdict, ArmDelta, ArmSummary, DriftCall, FairnessItem, RunRecord, VerdictCall } from './api';

/**
 * The canonical call → pill-label map, shared by the A/B verdict card, the
 * shareable A/B report card and the regression-watch pills. One label per
 * call, Title Case (the Pill UI-text rule) — the three surfaces used to carry
 * their own maps and drifted (`InsufficientData` read "needs more runs" on
 * the report card but "No call yet" elsewhere).
 *
 * `BaselineMissing` and `NoComparison` are drift-only calls; `Control` is
 * verdict-only. The A/B verdict card renders the control arm with a
 * "Baseline" pill instead (its own tone/label pair), so `Control` has no
 * entry here — a caller that can hand it `Control` should handle it first.
 */
export const CALL_LABEL: Record<VerdictCall | DriftCall, string> = {
  Control: 'Baseline',
  LikelyReal: 'Likely real',
  WithinNoise: 'Within noise',
  InsufficientData: 'No call yet',
  BaselineMissing: 'Baseline missing',
  NoComparison: 'No comparison yet',
};

/** Call → Title Case pill label. See `CALL_LABEL` for the shared map. */
export function callLabel(call: VerdictCall | DriftCall): string {
  return CALL_LABEL[call];
}

/** `ab_test::median` — even lengths average the middle two. Empty → 0. */
export function median(values: number[]): number {
  if (values.length === 0) return 0;
  const v = [...values].sort((a, b) => a - b);
  const n = v.length;
  return n % 2 === 1 ? v[(n - 1) / 2] : (v[n / 2 - 1] + v[n / 2]) / 2;
}

/** `ab_test::settings_diff` — keys whose values differ, ignoring one key. */
export function settingsDiff(
  a: Record<string, string>,
  b: Record<string, string>,
  ignore: string | null,
): string[] {
  const keys = new Set([...Object.keys(a), ...Object.keys(b)]);
  return [...keys].sort().filter((k) => k !== ignore && a[k] !== b[k]);
}

/** `ab_test::MIN_RUNS_PER_ARM` — hard floor before any call, regardless of
 * the session's repetitions: a Bessel-corrected std dev from fewer than
 * three runs is too noisy to justify a call, and a single run has no band.
 * Module-private: verdict.test.ts pins the floor through the shared vectors,
 * not through this constant. */
const MIN_RUNS_PER_ARM = 3;

/** `repeatability::metric_variance`'s std_dev — Bessel-corrected sample
 * standard deviation; fewer than two values → 0 (no sample spread). */
export function stdDev(values: number[]): number {
  const n = values.length;
  if (n < 2) return 0;
  const mean = values.reduce((s, v) => s + v, 0) / n;
  const variance = values.reduce((s, v) => s + (v - mean) * (v - mean), 0) / (n - 1);
  return Math.sqrt(variance);
}

/** `ab_test::noise_band` — the two arms' std devs combined in quadrature. */
export function noiseBand(aStd: number, bStd: number): number {
  return Math.sqrt(aStd * aStd + bStd * bStd);
}

/** `run_record::scene_identities_match` — the single comparability rule A/B
 * eligibility, the regression watch and repeatability grouping all compare
 * on. Each identity is a pair: the input-only content hash and the full scene
 * fingerprint (input + route + start state). When BOTH sides carry a
 * fingerprint, that's the strict comparison; when either side predates
 * fingerprints (empty string), the comparison falls back to the content hash
 * alone — the old behavior — so sessions recorded before fingerprints existed
 * keep working instead of silently becoming incomparable. */
export function sceneIdentitiesMatch(
  aHash: string,
  aFingerprint: string,
  bHash: string,
  bFingerprint: string,
): boolean {
  if (aFingerprint !== '' && bFingerprint !== '') {
    return aFingerprint === bFingerprint;
  }
  return aHash === bHash;
}

/**
 * `ab_test::compute_verdict` — the verdict for one session from all known
 * runs. Runs tagged with this test id but replaying a different scene (or,
 * on the Settings axis, differing outside the target setting), or flagged as
 * contaminated by background load, are excluded from the aggregation and
 * flagged in the fairness checklist; hardware/driver drift is flagged but
 * doesn't exclude (warn-level, mirroring capture time).
 */
export function computeVerdict(test: AbTest, runs: RunRecord[]): AbVerdict {
  const tagged = runs.filter((r) => r.ab_test_id === test.id);

  const eligible = tagged.filter(
    (r) =>
      r.scene_name === test.scene_name &&
      sceneIdentitiesMatch(
        r.scene_macro_hash,
        r.scene_fingerprint,
        test.scene_macro_hash,
        test.scene_fingerprint,
      ) &&
      r.scene_starting_checkpoint === test.scene_starting_checkpoint &&
      (test.axis !== 'Settings' ||
        settingsDiff(r.settings_snapshot, test.settings_snapshot, test.target_setting).length === 0) &&
      // Contamination gate: a run flagged as contaminated by background load
      // was measured while the game competed for resources, so its stats are
      // unreliable — excluded from the aggregation and surfaced in the
      // fairness checklist's Background item below. Mirrors `ab_test.rs`.
      !r.contaminated,
  );

  // ── Fairness checklist ───────────────────────────────────────────────
  const fairness: FairnessItem[] = [];
  if (tagged.length === 0) {
    for (const label of ['Scene', 'Settings', 'Hardware', 'Driver', 'Background']) {
      fairness.push({ ok: true, label, detail: 'No runs recorded yet.' });
    }
  } else {
    // Scene: name + identity + starting checkpoint must all match. Identity
    // is strict on fingerprints, content-hash fallback when either side is
    // legacy (empty fingerprint) — mirrors `ab_test.rs`'s scene check.
    const sceneBad = tagged
      .filter(
        (r) =>
          r.scene_name !== test.scene_name ||
          !sceneIdentitiesMatch(
            r.scene_macro_hash,
            r.scene_fingerprint,
            test.scene_macro_hash,
            test.scene_fingerprint,
          ) ||
          r.scene_starting_checkpoint !== test.scene_starting_checkpoint,
      )
      .map((r) => r.id);
    fairness.push({
      ok: sceneBad.length === 0,
      label: 'Scene',
      detail:
        sceneBad.length === 0
          ? `All ${tagged.length} run(s) replay the pinned scene.`
          : `${sceneBad.length} run(s) replay a different scene or checkpoint and are excluded: ${sceneBad.join(', ')}.`,
    });

    // Settings: axis-dependent. Settings axis excludes outside-target diffs;
    // Build axis flags any diff without excluding; Custom doesn't check.
    if (test.axis === 'Settings' || test.axis === 'Build') {
      const ignore = test.axis === 'Settings' ? test.target_setting : null;
      const details = tagged
        .map((r) => ({ id: r.id, diff: settingsDiff(r.settings_snapshot, test.settings_snapshot, ignore) }))
        .filter((x) => x.diff.length > 0)
        .map((x) => `${x.id} (${x.diff.join(', ')})`);
      fairness.push({
        ok: details.length === 0,
        label: 'Settings',
        detail:
          test.axis === 'Settings'
            ? details.length === 0
              ? `All runs match the pinned settings${
                  test.target_setting !== null ? ` except the target "${test.target_setting}"` : ''
                }.`
              : `Run(s) differ outside the target setting and are excluded: ${details.join('; ')}.`
            : details.length === 0
              ? 'All runs match the pinned settings.'
              : `Run(s) carry settings drift (warn-level on a Build axis): ${details.join('; ')}.`,
      });
    }

    // Hardware: CPU/GPU name drift is warn-level.
    const hwBad = tagged
      .filter(
        (r) => r.hardware.cpu_name !== test.hardware.cpu_name || r.hardware.gpu_name !== test.hardware.gpu_name,
      )
      .map((r) => r.id);
    fairness.push({
      ok: hwBad.length === 0,
      label: 'Hardware',
      detail:
        hwBad.length === 0
          ? 'All runs were taken on the pinned machine.'
          : `Run(s) ${hwBad.join(', ')} were taken on different hardware (warn-level).`,
    });

    // Driver: version drift is warn-level.
    const drvBad = tagged.filter((r) => r.driver_version !== test.driver_version).map((r) => r.id);
    fairness.push({
      ok: drvBad.length === 0,
      label: 'Driver',
      detail:
        drvBad.length === 0
          ? 'All runs report the pinned driver version.'
          : `Run(s) ${drvBad.join(', ')} report a different driver version (warn-level).`,
    });

    // Background: runs contaminated by background load are excluded from the
    // aggregation (the game was competing for resources, so the run's stats
    // are unreliable). Unlike hardware/driver drift, this excludes. Mirrors
    // `ab_test.rs`'s Background item.
    const bgBad = tagged.filter((r) => r.contaminated).map((r) => r.id);
    fairness.push({
      ok: bgBad.length === 0,
      label: 'Background',
      detail:
        bgBad.length === 0
          ? `All ${tagged.length} run(s) were recorded under clean background load.`
          : `${bgBad.length} run(s) were contaminated by background load and are excluded: ${bgBad.join(', ')}.`,
    });
  }

  // ── Per-arm aggregation ──────────────────────────────────────────────
  // Each arm carries its Bessel-corrected avg-FPS std dev alongside the
  // serialized summary: the verdict's noise band is built from it, while
  // the min–max spread stays on the wire as descriptive range only.
  const armStats: Array<{ summary: ArmSummary; stdDev: number }> = test.arms.map((arm) => {
    const mine = eligible.filter((r) => r.arm_id === arm.arm_id);
    const avg = mine.map((r) => r.stats.avg_fps);
    const low = mine.map((r) => r.stats.low_1pct_fps);
    const p95 = mine.map((r) => r.stats.frame_ms_p95);
    const hitches = mine.map((r) => r.stats.hitch_count);
    return {
      summary: {
        arm_id: arm.arm_id,
        label: arm.label,
        is_control: arm.arm_id === test.control_arm_id,
        run_count: mine.length,
        avg_fps_median: median(avg),
        avg_fps_min: avg.length === 0 ? 0 : Math.min(...avg),
        avg_fps_max: avg.length === 0 ? 0 : Math.max(...avg),
        low_1pct_median: median(low),
        frame_ms_p95_median: median(p95),
        hitch_count_median: median(hitches),
        below_repetitions: mine.length < test.repetitions,
      },
      stdDev: stdDev(avg),
    };
  });
  const arms: ArmSummary[] = armStats.map((a) => a.summary);

  // ── Deltas vs the control + noise-band calls ─────────────────────────
  // A call needs both arms at max(repetitions, MIN_RUNS_PER_ARM) runs:
  // below that the std-dev band is too noisy to trust, and a single run
  // has no band at all — so the delta stays InsufficientData instead of
  // being called LikelyReal on one sample.
  const need = Math.max(test.repetitions, MIN_RUNS_PER_ARM);
  const control = armStats.find((a) => a.summary.is_control);
  const signed = (v: number) => `${v >= 0 ? '+' : ''}${v.toFixed(1)}`;
  const deltas: ArmDelta[] = armStats.map(({ summary: arm, stdDev: armStd }) => {
    if (arm.is_control) {
      return {
        arm_id: arm.arm_id,
        label: arm.label,
        is_control: true,
        avg_fps_delta: 0,
        avg_fps_delta_pct: 0,
        low_1pct_delta: 0,
        frame_ms_p95_delta: 0,
        call: 'Control' as VerdictCall,
        summary: 'Control arm — the baseline every delta is measured against.',
      };
    }
    if (control === undefined) {
      return {
        arm_id: arm.arm_id,
        label: arm.label,
        is_control: false,
        avg_fps_delta: 0,
        avg_fps_delta_pct: 0,
        low_1pct_delta: 0,
        frame_ms_p95_delta: 0,
        call: 'InsufficientData' as VerdictCall,
        summary: 'No control arm in this session — add one to get deltas.',
      };
    }
    if (control.summary.run_count === 0 || arm.run_count === 0) {
      return {
        arm_id: arm.arm_id,
        label: arm.label,
        is_control: false,
        avg_fps_delta: 0,
        avg_fps_delta_pct: 0,
        low_1pct_delta: 0,
        frame_ms_p95_delta: 0,
        call: 'InsufficientData' as VerdictCall,
        summary:
          arm.run_count === 0
            ? 'No runs recorded for this arm yet.'
            : 'The control arm has no runs yet — nothing to compare against.',
      };
    }
    if (control.summary.run_count < need || arm.run_count < need) {
      return {
        arm_id: arm.arm_id,
        label: arm.label,
        is_control: false,
        avg_fps_delta: 0,
        avg_fps_delta_pct: 0,
        low_1pct_delta: 0,
        frame_ms_p95_delta: 0,
        call: 'InsufficientData' as VerdictCall,
        summary:
          arm.run_count < need
            ? `Only ${arm.run_count} of ${need} runs collected for this arm — keep collecting before a call.`
            : `The control arm has only ${control.summary.run_count} of ${need} runs — keep collecting before a call.`,
      };
    }
    const delta = arm.avg_fps_median - control.summary.avg_fps_median;
    const pct = control.summary.avg_fps_median > 0 ? (delta / control.summary.avg_fps_median) * 100 : 0;
    const low = arm.low_1pct_median - control.summary.low_1pct_median;
    const p95 = arm.frame_ms_p95_median - control.summary.frame_ms_p95_median;
    const band = noiseBand(armStd, control.stdDev);
    const likelyReal = Math.abs(delta) > band;
    return {
      arm_id: arm.arm_id,
      label: arm.label,
      is_control: false,
      avg_fps_delta: delta,
      avg_fps_delta_pct: pct,
      low_1pct_delta: low,
      frame_ms_p95_delta: p95,
      call: likelyReal ? ('LikelyReal' as VerdictCall) : ('WithinNoise' as VerdictCall),
      summary: `${arm.label} vs ${control.summary.label}: ${signed(delta)} avg FPS (${signed(pct)}%) — ${
        likelyReal
          ? `likely real (beyond the ±${band.toFixed(1)} FPS noise band).`
          : `within noise (±${band.toFixed(1)} FPS band).`
      }`,
    };
  });

  // ── Overall summary line ─────────────────────────────────────────────
  const summary =
    tagged.length === 0
      ? 'No runs recorded for this session yet.'
      : deltas.some((d) => d.call === 'LikelyReal')
        ? 'At least one arm differs beyond run-to-run noise.'
        : deltas.some((d) => d.call === 'WithinNoise')
          ? 'No arm differs beyond run-to-run noise yet.'
          : 'Not enough runs yet for a call — keep collecting.';

  return {
    test_id: test.id,
    axis: test.axis,
    scene_name: test.scene_name,
    control_arm_id: test.control_arm_id,
    repetitions: test.repetitions,
    fairness,
    arms,
    deltas,
    summary,
  };
}