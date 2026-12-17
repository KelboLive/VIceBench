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
 * setting) are excluded from the aggregation and flagged in the fairness
 * checklist; hardware/driver drift is flagged but doesn't exclude
 * (warn-level, mirroring capture time).
 */
import type { AbTest, AbVerdict, ArmDelta, ArmSummary, FairnessItem, RunRecord, VerdictCall } from './api';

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

/** `ab_test::spreads_overlap` — touching bands count as overlapping. */
export function spreadsOverlap(aMin: number, aMax: number, bMin: number, bMax: number): boolean {
  return aMin <= bMax && bMin <= aMax;
}

/**
 * `ab_test::compute_verdict` — the verdict for one session from all known
 * runs. Runs tagged with this test id but replaying a different scene (or,
 * on the Settings axis, differing outside the target setting) are excluded
 * from the aggregation and flagged in the fairness checklist; hardware/driver
 * drift is flagged but doesn't exclude (warn-level, mirroring capture time).
 */
export function computeVerdict(test: AbTest, runs: RunRecord[]): AbVerdict {
  const tagged = runs.filter((r) => r.ab_test_id === test.id);

  const eligible = tagged.filter(
    (r) =>
      r.scene_name === test.scene_name &&
      r.scene_macro_hash === test.scene_macro_hash &&
      r.scene_starting_checkpoint === test.scene_starting_checkpoint &&
      (test.axis !== 'Settings' ||
        settingsDiff(r.settings_snapshot, test.settings_snapshot, test.target_setting).length === 0),
  );

  // ── Fairness checklist ───────────────────────────────────────────────
  const fairness: FairnessItem[] = [];
  if (tagged.length === 0) {
    for (const label of ['Scene', 'Settings', 'Hardware', 'Driver']) {
      fairness.push({ ok: true, label, detail: 'No runs recorded yet.' });
    }
  } else {
    // Scene: name + macro hash + starting checkpoint must all match.
    const sceneBad = tagged
      .filter(
        (r) =>
          r.scene_name !== test.scene_name ||
          r.scene_macro_hash !== test.scene_macro_hash ||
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
  }

  // ── Per-arm aggregation ──────────────────────────────────────────────
  const arms: ArmSummary[] = test.arms.map((arm) => {
    const mine = eligible.filter((r) => r.arm_id === arm.arm_id);
    const avg = mine.map((r) => r.stats.avg_fps);
    const low = mine.map((r) => r.stats.low_1pct_fps);
    const p95 = mine.map((r) => r.stats.frame_ms_p95);
    const hitches = mine.map((r) => r.stats.hitch_count);
    return {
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
    };
  });

  // ── Deltas vs the control + noise-band calls ─────────────────────────
  const control = arms.find((a) => a.is_control);
  const signed = (v: number) => `${v >= 0 ? '+' : ''}${v.toFixed(1)}`;
  const deltas: ArmDelta[] = arms.map((arm) => {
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
    if (control.run_count === 0 || arm.run_count === 0) {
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
    const delta = arm.avg_fps_median - control.avg_fps_median;
    const pct = control.avg_fps_median > 0 ? (delta / control.avg_fps_median) * 100 : 0;
    const low = arm.low_1pct_median - control.low_1pct_median;
    const p95 = arm.frame_ms_p95_median - control.frame_ms_p95_median;
    const overlap = spreadsOverlap(arm.avg_fps_min, arm.avg_fps_max, control.avg_fps_min, control.avg_fps_max);
    return {
      arm_id: arm.arm_id,
      label: arm.label,
      is_control: false,
      avg_fps_delta: delta,
      avg_fps_delta_pct: pct,
      low_1pct_delta: low,
      frame_ms_p95_delta: p95,
      call: overlap ? ('WithinNoise' as VerdictCall) : ('LikelyReal' as VerdictCall),
      summary: `${arm.label} vs ${control.label}: ${signed(delta)} avg FPS (${signed(pct)}%) — ${
        overlap ? 'within noise (spreads overlap).' : "likely real (spreads don't overlap)."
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