/**
 * Pure helpers for viewing a set of History runs as a weather × settings
 * matrix — split out of `components/WeatherMatrixReportCard.tsx` (which must
 * export components only, for Fast Refresh), mirroring `lib/sweep.ts`'s split
 * for the plain settings sweep.
 */
import type { RunRecord } from './api';
import { sweepValueOf } from './sweep';

/** Display label for the weather id a run was taken under (mirrors
 *  `dashboard/meta.ts`'s `MATRIX_WEATHER_OPTIONS` labels) — falls back to the
 *  raw id for a weather this list doesn't know, so an unrecognized id still
 *  shows something instead of a blank cell. */
const WEATHER_LABELS: Record<string, string> = {
  am_clear: 'Clear',
  am_sunny: 'Sunny',
  am_overcast: 'Overcast',
  am_rain: 'Rain',
};

export function weatherLabel(weatherId: string): string {
  return WEATHER_LABELS[weatherId] ?? weatherId;
}

/** The weather id `record` was taken under, or `null` when it carries none —
 *  an ordinary run, a settings-only sweep pass, or one recorded before this
 *  field existed. */
export function weatherOf(record: RunRecord): string | null {
  return record.matrix_weather;
}

/** Every distinct weather id present across `runs`, in first-seen order. */
export function distinctWeathers(runs: RunRecord[]): string[] {
  const seen: string[] = [];
  for (const r of runs) {
    const w = weatherOf(r);
    if (w !== null && !seen.includes(w)) seen.push(w);
  }
  return seen;
}

/** Every distinct value of `settingKey` present across `runs`, sorted
 *  numerically when every value parses as a number, else alphabetically —
 *  the column order for the matrix grid. */
export function distinctSweepValues(runs: RunRecord[], settingKey: string): string[] {
  const seen: string[] = [];
  for (const r of runs) {
    const v = sweepValueOf(r, settingKey);
    if (v !== null && !seen.includes(v)) seen.push(v);
  }
  const allNumeric = seen.every(v => Number.isFinite(Number(v)));
  return [...seen].sort((a, b) => (allNumeric ? Number(a) - Number(b) : a.localeCompare(b)));
}

/** The run(s) matching one (weather, value) cell — a repeated pass shows up
 *  as more than one; the caller averages or picks as it needs. */
export function cellRuns(runs: RunRecord[], weather: string, settingKey: string, value: string): RunRecord[] {
  return runs.filter(r => weatherOf(r) === weather && sweepValueOf(r, settingKey) === value);
}

/** Mean avg-FPS across a cell's runs, or `null` for an empty cell (no pass
 *  recorded that pair — e.g. a skipped matrix entry). */
export function cellAvgFps(cell: RunRecord[]): number | null {
  if (cell.length === 0) return null;
  return cell.reduce((sum, r) => sum + r.stats.avg_fps, 0) / cell.length;
}
