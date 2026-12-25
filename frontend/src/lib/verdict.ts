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

// ── Welch's t-test ───────────────────────────────────────────────────────
//
// Mirrors `ab_test.rs`'s Welch's-t-test block bit-for-bit: same Lanczos
// ln-gamma constants, same `betacf` continued fraction, same bisection for
// the critical t-value. See that file's module doc for why Welch's (not a
// pooled-variance Student's t-test) is the right tool for two independently
// collected, possibly unequal-variance/unequal-n arms.

/** `ab_test::WELCH_CONFIDENCE` — confidence level for the interval returned
 * alongside each delta's p-value. */
export const WELCH_CONFIDENCE = 0.95;

/** `ab_test::ln_gamma` — Lanczos approximation of ln(Γ(x)), g=7, 9 terms. */
function lnGamma(x: number): number {
  const LANCZOS_G = 7;
  const COEFFS = [
    0.99999999999980993,
    676.5203681218851,
    -1259.1392167224028,
    771.32342877765313,
    -176.61502916214059,
    12.507343278686905,
    -0.13857109526572012,
    9.9843695780195716e-6,
    1.5056327351493116e-7,
  ];
  if (x < 0.5) {
    return Math.log(Math.PI / Math.sin(Math.PI * x)) - lnGamma(1 - x);
  }
  const xm1 = x - 1;
  const t = xm1 + LANCZOS_G + 0.5;
  let acc = COEFFS[0];
  for (let i = 1; i < COEFFS.length; i++) {
    acc += COEFFS[i] / (xm1 + i);
  }
  return 0.5 * Math.log(2 * Math.PI) + (xm1 + 0.5) * Math.log(t) - t + Math.log(acc);
}

/** `ab_test::betacf` — continued-fraction evaluation for the regularized
 * incomplete beta function (Numerical Recipes `betacf`), via Lentz's
 * algorithm. */
function betacf(x: number, a: number, b: number): number {
  const MAX_ITERS = 200;
  const EPS = 3.0e-14;
  const FP_MIN = 1.0e-300;

  const qab = a + b;
  const qap = a + 1;
  const qam = a - 1;
  let c = 1;
  let d = 1 - (qab * x) / qap;
  if (Math.abs(d) < FP_MIN) d = FP_MIN;
  d = 1 / d;
  let h = d;
  for (let m = 1; m <= MAX_ITERS; m++) {
    const m2 = 2 * m;

    let aa = (m * (b - m) * x) / ((qam + m2) * (a + m2));
    d = 1 + aa * d;
    if (Math.abs(d) < FP_MIN) d = FP_MIN;
    c = 1 + aa / c;
    if (Math.abs(c) < FP_MIN) c = FP_MIN;
    d = 1 / d;
    h *= d * c;

    aa = (-(a + m) * (qab + m) * x) / ((a + m2) * (qap + m2));
    d = 1 + aa * d;
    if (Math.abs(d) < FP_MIN) d = FP_MIN;
    c = 1 + aa / c;
    if (Math.abs(c) < FP_MIN) c = FP_MIN;
    d = 1 / d;
    const del = d * c;
    h *= del;

    if (Math.abs(del - 1) < EPS) break;
  }
  return h;
}

/** `ab_test::incomplete_beta` — regularized incomplete beta function
 * `I_x(a, b)`. */
function incompleteBeta(x: number, a: number, b: number): number {
  if (x <= 0) return 0;
  if (x >= 1) return 1;
  const lnFront = lnGamma(a + b) - lnGamma(a) - lnGamma(b) + a * Math.log(x) + b * Math.log(1 - x);
  const front = Math.exp(lnFront);
  if (x < (a + 1) / (a + b + 2)) {
    return (front * betacf(x, a, b)) / a;
  }
  return 1 - (front * betacf(1 - x, b, a)) / b;
}

/** `ab_test::t_two_tailed_p` — two-tailed p-value for a Student's t
 * statistic with `df` degrees of freedom. */
export function tTwoTailedP(t: number, df: number): number {
  if (df <= 0) return 1;
  const x = df / (df + t * t);
  return Math.min(1, Math.max(0, incompleteBeta(x, df / 2, 0.5)));
}

/** `ab_test::t_critical` — the critical t-value for a two-tailed test at
 * significance `alpha` with `df` degrees of freedom, found by bisecting
 * `tTwoTailedP`. */
function tCritical(df: number, alpha: number): number {
  if (df <= 0) return Infinity;
  let lo = 0;
  let hi = 1.0e4;
  for (let i = 0; i < 200; i++) {
    const mid = 0.5 * (lo + hi);
    if (tTwoTailedP(mid, df) > alpha) {
      lo = mid;
    } else {
      hi = mid;
    }
  }
  return 0.5 * (lo + hi);
}

/** Welch's t-test result for one arm's delta vs the control — see
 * `ab_test::WelchResult`. */
export interface WelchResult {
  pValue: number;
  ciLow: number;
  ciHigh: number;
}

/** `ab_test::welch_t_test` — Welch's t-test for two independent samples, not
 * assuming equal variance or equal sample size. `null` when either sample
 * has fewer than 2 values. */
export function welchTTest(a: number[], b: number[], confidence: number): WelchResult | null {
  const na = a.length;
  const nb = b.length;
  if (na < 2 || nb < 2) return null;

  const meanA = a.reduce((s, v) => s + v, 0) / na;
  const meanB = b.reduce((s, v) => s + v, 0) / nb;
  const varA = a.reduce((s, v) => s + (v - meanA) * (v - meanA), 0) / (na - 1);
  const varB = b.reduce((s, v) => s + (v - meanB) * (v - meanB), 0) / (nb - 1);
  const seA2 = varA / na;
  const seB2 = varB / nb;
  const se = Math.sqrt(seA2 + seB2);
  const delta = meanB - meanA;

  if (se === 0) {
    return { pValue: 1, ciLow: delta, ciHigh: delta };
  }

  const t = delta / se;
  const df = (seA2 + seB2) ** 2 / (seA2 ** 2 / (na - 1) + seB2 ** 2 / (nb - 1));
  const pValue = tTwoTailedP(t, df);
  const margin = tCritical(df, 1 - confidence) * se;
  return { pValue, ciLow: delta - margin, ciHigh: delta + margin };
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

/** The runs that count for `test`: made for it, with the scene (and on the
 * Settings axis everything but the setting) it holds on to, and undisturbed. */
export function eligibleRuns(test: AbTest, runs: RunRecord[]): RunRecord[] {
  return runs.filter(
    (r) =>
      r.ab_test_id === test.id &&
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

  const eligible = eligibleRuns(test, runs);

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
    if (test.axis !== 'Custom') {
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
              : `Run(s) carry settings drift (only a warning here): ${details.join('; ')}.`,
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
  const armStats: Array<{ summary: ArmSummary; stdDev: number; avg: number[] }> = test.arms.map((arm) => {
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
      avg,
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
  const deltas: ArmDelta[] = armStats.map(({ summary: arm, stdDev: armStd, avg: armAvg }) => {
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
        p_value: null,
        avg_fps_ci_low: null,
        avg_fps_ci_high: null,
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
        p_value: null,
        avg_fps_ci_low: null,
        avg_fps_ci_high: null,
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
        p_value: null,
        avg_fps_ci_low: null,
        avg_fps_ci_high: null,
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
        p_value: null,
        avg_fps_ci_low: null,
        avg_fps_ci_high: null,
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
    // Welch's t-test on the two arms' raw avg-FPS samples — additive rigor
    // alongside (not replacing) the noise-band call above. Mirrors
    // `ab_test.rs`'s `compute_verdict`.
    const welch = welchTTest(control.avg, armAvg, WELCH_CONFIDENCE);
    return {
      arm_id: arm.arm_id,
      label: arm.label,
      is_control: false,
      avg_fps_delta: delta,
      avg_fps_delta_pct: pct,
      low_1pct_delta: low,
      frame_ms_p95_delta: p95,
      call: likelyReal ? ('LikelyReal' as VerdictCall) : ('WithinNoise' as VerdictCall),
      p_value: welch !== null ? welch.pValue : null,
      avg_fps_ci_low: welch !== null ? welch.ciLow : null,
      avg_fps_ci_high: welch !== null ? welch.ciHigh : null,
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