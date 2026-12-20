/**
 * Pure label/tone helpers for the History tab, split out of `History.tsx` so
 * the sibling card components can import them without a circular dependency
 * back into the tab file. `History.tsx` re-exports them so the existing unit
 * tests keep importing them from there.
 */
import type { DriftCall, DriftVerdict, RunRecord } from '../../lib/api';

/** Build label for display: user label, else git describe, else em dash. */
export function buildLabel(record: RunRecord): string {
  return record.build.label ?? record.build.git_describe ?? '—';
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

/** Drift call → Title Case pill text (Pill's UI text rule). */
export function driftCallLabel(call: DriftCall): string {
  switch (call) {
    case 'BaselineMissing':
      return 'Baseline missing';
    case 'NoComparison':
      return 'No comparison yet';
    case 'InsufficientData':
      return 'No call yet';
    case 'WithinNoise':
      return 'Within noise';
    case 'LikelyReal':
      return 'Likely real';
  }
}