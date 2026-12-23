/**
 * Pure helpers for viewing a set of History runs as a settings sweep — split
 * out of `components/SweepReportCard.tsx` (which must export components
 * only, for Fast Refresh).
 */
import type { RunRecord } from './api';

/** The setting's value for `record`, or `null` when the run carries no
 *  captured value for that key (an older run, or a registry change). */
export function sweepValueOf(record: RunRecord, settingKey: string): string | null {
  return record.effective_settings?.values[settingKey] ?? null;
}

/** `runs` sorted by `settingKey`'s value — numerically when every run's value
 *  parses as a finite number, alphabetically otherwise. Runs with no value for
 *  the key sort last. */
export function sortBySweepValue(runs: RunRecord[], settingKey: string): RunRecord[] {
  const values = runs.map(r => sweepValueOf(r, settingKey));
  const allNumeric = values.every(v => v !== null && Number.isFinite(Number(v)));
  return [...runs].sort((a, b) => {
    const va = sweepValueOf(a, settingKey);
    const vb = sweepValueOf(b, settingKey);
    if (va === null && vb === null) return 0;
    if (va === null) return 1;
    if (vb === null) return -1;
    return allNumeric ? Number(va) - Number(vb) : va.localeCompare(vb);
  });
}
