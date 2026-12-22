/**
 * Pure label/tone helpers for the History tab, split out of `History.tsx` so
 * the sibling card components can import them without a circular dependency
 * back into the tab file. `History.tsx` re-exports them so the existing unit
 * tests keep importing them from there.
 */
import type { DriftCall, DriftVerdict, RunRecord } from '../../lib/api';
import { callLabel } from '../../lib/verdict';
import { buildLabel } from '../../lib/format';

/** Canonical `buildLabel` lives in lib/format (pure module) — re-exported here
 *  so the History tab's call sites keep importing it from this module. */
export { buildLabel };

/** Groups of 2+ runs that replayed the same recording (scene name + macro
 *  hash) — the "repeated runs" aggregation, shared by `RepeatedCard` (which
 *  renders it) and the History stat strip (which only needs the count). */
export function groupRepeatedRuns(history: RunRecord[]): RunRecord[][] {
  const groups = new Map<string, RunRecord[]>();
  for (const r of history) {
    const key = `${r.scene_name}\u0000${r.scene_macro_hash}`;
    const g = groups.get(key);
    if (g) g.push(r);
    else groups.set(key, [r]);
  }
  return [...groups.values()].filter(g => g.length >= 2);
}

/** True when two settings snapshots disagree on any key or value (the
 *  backend's BTreeMap compare, done key-by-key over the union). */
export function settingsDiffer(a: Record<string, string>, b: Record<string, string>): boolean {
  const keys = new Set([...Object.keys(a), ...Object.keys(b)]);
  for (const k of keys) {
    if (a[k] !== b[k]) return true;
  }
  return false;
}

/** Drift call → pill tone. A likely-real drop is a regression (bad); a
 *  likely-real gain is an improvement (good). The remaining calls carry no
 *  direction yet — warn when data is missing/insufficient, default otherwise. */
export function driftCallTone(
  verdict: DriftVerdict,
): 'default' | 'good' | 'warn' | 'bad' | 'accent' {
  switch (verdict.call) {
    case 'BaselineMissing':
    case 'InsufficientData':
      return 'warn';
    case 'LikelyReal':
      return verdict.avg_fps_delta < 0 ? 'bad' : 'good';
    default:
      return 'default';
  }
}

/** Drift call → Title Case pill text (Pill's UI text rule). Delegates to the
 *  canonical `callLabel` in lib/verdict so every call surface shows the same
 *  label — kept as a named export because the unit tests import it from here. */
export function driftCallLabel(call: DriftCall): string {
  return callLabel(call);
}