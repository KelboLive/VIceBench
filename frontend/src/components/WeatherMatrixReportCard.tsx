/**
 * The shareable report for a weather × settings matrix: the checked History
 * runs that share one `Now`/`Reset` setting AND carry a captured weather
 * (`RunRecord.matrix_weather`), laid out as a true 2D grid — rows are weather
 * conditions, columns are the setting's values, each cell is that pair's avg
 * FPS (averaged across repetitions, when there's more than one pass).
 *
 * `MultiCompareReportCard`'s per-run table (what `SweepReportCard` reuses)
 * doesn't fit here: a matrix result isn't "N peer runs" with no structure,
 * it's two independent axes, and a run's position in the grid IS the point —
 * a flat table would bury that behind N columns with no sense of which
 * varies on which edge. A small heatmap-style grid reads the shape of the
 * result at a glance (which weather/value combination is the rough one)
 * the way a table of N columns can't, so this is its own component rather
 * than a wrapper around `MultiCompareReportCard`.
 */
import type { ReactElement } from 'react';
import type { RunRecord } from '../lib/api';
import { BrandFooter } from './ReportChrome';
import {
  cellAvgFps,
  cellRuns,
  distinctSweepValues,
  distinctWeathers,
  weatherLabel,
} from '../lib/weatherMatrix';

/** Cell fill: a transparent-to-opaque ramp of `--good`, scaled by this cell's
 *  share of the grid's highest avg FPS — the fastest cell reads as solid, the
 *  slowest as barely tinted, so the rough combination is visible before
 *  reading a single number. */
function cellTone(value: number | null, maxAvgFps: number): string {
  if (value === null || maxAvgFps <= 1e-9) return 'transparent';
  const pct = Math.max(0, Math.min(1, value / maxAvgFps));
  // Floor the opacity so even the slowest cell still shows a tint (a plain
  // "0%" cell would look indistinguishable from an empty one).
  return `color-mix(in srgb, var(--good) ${Math.round(15 + pct * 65)}%, transparent)`;
}

export function WeatherMatrixReportCard({
  runs,
  settingLabel,
  settingKey,
}: {
  /** The runs to lay out — every run must carry a `matrix_weather` and a
   *  captured value for `settingKey`; a run missing either is left out of
   *  the grid (it has no cell to sit in). */
  runs: RunRecord[];
  /** The setting's display label (e.g. "Window mode"), for the heading. */
  settingLabel: string;
  settingKey: string;
}): ReactElement {
  const weathers = distinctWeathers(runs);
  const values = distinctSweepValues(runs, settingKey);
  const toolVersion = runs[0]?.hardware.tool_version ?? '';

  const grid = weathers.map(weather =>
    values.map(value => {
      const cell = cellRuns(runs, weather, settingKey, value);
      return { weather, value, cell, avgFps: cellAvgFps(cell), contaminated: cell.some(r => r.contaminated) };
    }),
  );
  const maxAvgFps = grid.reduce(
    (m, row) => row.reduce((rm, c) => Math.max(rm, c.avgFps ?? 0), m),
    0,
  );
  const anyContaminated = grid.some(row => row.some(c => c.contaminated));

  return (
    <div className="card report-card report-card-wide">
      <div>
        <h3 style={{ marginBottom: 2 }}>{`Weather \u00d7 ${settingLabel} matrix`}</h3>
        <div className="meta-fine">
          {weathers.length} weather × {values.length} value{values.length === 1 ? '' : 's'} ·{' '}
          {runs.length} run{runs.length === 1 ? '' : 's'}
        </div>
      </div>

      {anyContaminated && (
        <div className="meta-fine" style={{ color: 'var(--warn)' }}>
          Cells marked * include a run measured under background load competing for resources — may not be
          reliable.
        </div>
      )}

      <div className="section-title">Avg FPS</div>
      <div className="table-scroll">
        <table>
          <thead>
            <tr>
              <th></th>
              {values.map(value => (
                <th key={value} className="num">
                  {value}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {grid.map((row, i) => (
              <tr key={weathers[i]}>
                <td className="muted">{weatherLabel(weathers[i])}</td>
                {row.map(({ value, cell, avgFps, contaminated }) => (
                  <td
                    key={value}
                    className="num"
                    title={
                      contaminated
                        ? 'Includes a run measured under background load — may not be reliable'
                        : cell.length > 1
                          ? `Mean of ${cell.length} repetitions`
                          : cell.length === 1
                            ? undefined
                            : 'No run recorded for this pair'
                    }
                    style={{ background: cellTone(avgFps, maxAvgFps) }}
                  >
                    {avgFps === null ? '—' : avgFps.toFixed(1)}
                    {contaminated && <span style={{ color: 'var(--warn)' }}>*</span>}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 8 }}>
        <BrandFooter toolVersion={toolVersion} />
      </div>
    </div>
  );
}
