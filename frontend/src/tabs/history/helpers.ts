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

/** Date-range presets for the History filter bar. */
export type HistoryDateRange = 'all' | '7d' | '30d';

/** The History filter bar's current state. An empty `search`/`scene` means
 *  "no filter on that axis"; `dateRange` always has a value, `'all'` being
 *  the no-op case. */
export interface HistoryFilters {
  search: string;
  scene: string;
  dateRange: HistoryDateRange;
}

export const defaultHistoryFilters: HistoryFilters = { search: '', scene: '', dateRange: 'all' };

/** Distinct scene names in history, sorted for a stable dropdown order. */
export function distinctScenes(history: RunRecord[]): string[] {
  return [...new Set(history.map(r => r.scene_name))].sort((a, b) => a.localeCompare(b));
}

const DAY_MS = 24 * 60 * 60 * 1000;

/** Client-side filter over the already-loaded history: free-text search
 *  (scene name, runner display name, build label, driver version, or GPU
 *  name, case-insensitive substring), an exact scene match, and a relative
 *  date-range cutoff. Pure/no I/O — `now` defaults to the real clock and is
 *  only overridden by tests. */
export function filterHistory(
  history: RunRecord[],
  filters: HistoryFilters,
  runnerName: (record: RunRecord) => string,
  now: Date = new Date(),
): RunRecord[] {
  const search = filters.search.trim().toLowerCase();
  const cutoffMs =
    filters.dateRange === '7d'
      ? now.getTime() - 7 * DAY_MS
      : filters.dateRange === '30d'
        ? now.getTime() - 30 * DAY_MS
        : null;

  return history.filter(r => {
    if (filters.scene !== '' && r.scene_name !== filters.scene) return false;
    if (cutoffMs !== null && new Date(r.started_at).getTime() < cutoffMs) return false;
    if (search !== '') {
      const haystack = `${r.scene_name} ${runnerName(r)} ${buildLabel(r)} ${r.driver_version ?? ''} ${r.hardware.gpu_name}`.toLowerCase();
      if (!haystack.includes(search)) return false;
    }
    return true;
  });
}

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