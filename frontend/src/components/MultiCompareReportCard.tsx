/**
 * The shareable report for a hand-picked set of 3+ History runs: no A/B
 * session, no baseline — just N peer runs the user checked in the "Compare"
 * column and wants to show off/share as one clean comparison. Reuses the same
 * `ReportChrome` brand footer and `.card.report-card`/`.statgrid`/`.tile`
 * classes as `ReportCard`/`AbReportCard` (see `ReportCard`'s doc comment for
 * why), but lays stats out as a table (one column per run) since there's no
 * fixed arm count to put in a `.statgrid`.
 *
 * Unlike `AbReportCard`'s delta bars, the avg-FPS bar here is *not* relative
 * to a baseline — it's each run's share of the set's highest avg FPS, so it
 * degrades sensibly to any N (3, 4, 5+) without a "control" concept.
 *
 * A settings sweep reuses this same shape (see `SweepReportCard`): the
 * caller sorts `runs` by setting value instead of run date and passes
 * `labelFor`/`title` to swap the bar/column label from a build name to the
 * setting value and the heading from "Run comparison" to the sweep's own.
 */
import type { ReactElement } from 'react';
import type { RunRecord } from '../lib/api';
import { buildLabel, fmtRunDate, fmtMmSs } from '../lib/format';
import { BrandFooter } from './ReportChrome';
import { Pill } from './Pill';

/** Union of every run's `settings_snapshot` keys, sorted — the row set for
 *  the settings table below. Full `effective_settings` isn't used here: it's
 *  every registry setting (100+), which times N columns would dwarf the
 *  stats table; the snapshot (editor overrides only) stays a handful. */
function settingsKeys(runs: RunRecord[]): string[] {
  const keys = new Set<string>();
  for (const r of runs) for (const k of Object.keys(r.settings_snapshot)) keys.add(k);
  return Array.from(keys).sort((a, b) => a.localeCompare(b));
}

export function MultiCompareReportCard({
  runs,
  runnerName,
  labelFor,
  title,
}: {
  /** The runs to compare, in the order they were checked (or, for a sweep,
   *  sorted by setting value); any count >= 2. */
  runs: RunRecord[];
  /** Resolve a record's runner to its display name. */
  runnerName: (record: RunRecord) => string;
  /** Overrides the bar/column label (default: `buildLabel(record)`) — a
   *  settings sweep passes the pass's setting value here instead. */
  labelFor?: (record: RunRecord) => string;
  /** Overrides the "Run comparison" heading. */
  title?: string;
}): ReactElement {
  const label = labelFor ?? buildLabel;
  const maxAvgFps = runs.reduce((m, r) => Math.max(m, r.stats.avg_fps), 0);
  // All from one tool install in practice (same machine's History), but any
  // report card only promises the brand/version it can actually attribute —
  // fall back to the first run's rather than assuming they agree.
  const toolVersion = runs[0]?.hardware.tool_version ?? '';
  const settingsKeyList = settingsKeys(runs);
  const contaminatedRuns = runs.filter(r => r.contaminated);

  return (
    <div className="card report-card report-card-wide">
      <div>
        <h3 style={{ marginBottom: 2 }}>{title ?? 'Run comparison'}</h3>
        <div className="meta-fine">{runs.length} runs</div>
      </div>

      {contaminatedRuns.length > 0 && (
        <div className="meta-fine" style={{ color: 'var(--warn)' }}>
          {contaminatedRuns.length === 1 ? 'One run' : `${contaminatedRuns.length} runs`}{' '}
          ({contaminatedRuns.map(r => label(r)).join(', ')}) measured under background load competing for
          resources — included here, but may not be reliable.
        </div>
      )}

      <div className="section-title">Avg FPS</div>
      <div className="mcx-bars">
        {runs.map(record => {
          const pct = maxAvgFps > 1e-9 ? (record.stats.avg_fps / maxAvgFps) * 100 : 0;
          return (
            <div className="mcx-bar-row" key={record.id}>
              <div className="mcx-bar-label" title={`${label(record)} · ${record.scene_name}`}>
                {label(record)}
                {record.contaminated && (
                  <Pill tone="warn" title="Measured under background load — may not be reliable">
                    Contaminated
                  </Pill>
                )}
              </div>
              <div className="mcx-bar-track">
                <div className="mcx-bar-fill" style={{ width: `${pct}%` }} />
              </div>
              <div className="mcx-bar-val">{Math.round(record.stats.avg_fps)}</div>
            </div>
          );
        })}
      </div>

      <div className="section-title">Runs</div>
      <div className="table-scroll">
        <table>
          <thead>
            <tr>
              <th></th>
              {runs.map(record => (
                <th key={record.id}>
                  {label(record)}
                  {record.contaminated && (
                    <Pill tone="warn" title="Measured under background load — may not be reliable">
                      Contaminated
                    </Pill>
                  )}
                  <div className="muted" style={{ fontWeight: 400, textTransform: 'none' }}>
                    {record.scene_name} · {runnerName(record)}
                  </div>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            <tr>
              <td className="muted">Avg FPS</td>
              {runs.map(record => (
                <td className="num" key={record.id}>
                  {record.stats.avg_fps.toFixed(1)}
                </td>
              ))}
            </tr>
            <tr>
              <td className="muted">1% low</td>
              {runs.map(record => (
                <td className="num" key={record.id}>
                  {record.stats.low_1pct_fps.toFixed(1)}
                </td>
              ))}
            </tr>
            <tr>
              <td className="muted">0.1% low</td>
              {runs.map(record => (
                <td className="num" key={record.id}>
                  {record.stats.low_0_1pct_fps.toFixed(1)}
                </td>
              ))}
            </tr>
            <tr>
              <td className="muted">Stutters</td>
              {runs.map(record => (
                <td className="num" key={record.id}>
                  {record.stats.hitch_count}
                </td>
              ))}
            </tr>
            <tr>
              <td className="muted">Date</td>
              {runs.map(record => (
                <td className="mono muted" key={record.id}>
                  {fmtRunDate(record.started_at)}
                </td>
              ))}
            </tr>
            <tr>
              <td className="muted">Duration</td>
              {runs.map(record => (
                <td className="mono muted" key={record.id}>
                  {fmtMmSs(record.stats.duration_s)}
                </td>
              ))}
            </tr>
          </tbody>
        </table>
      </div>

      {settingsKeyList.length > 0 && (
        <details className="report-settings">
          <summary className="section-title">
            Settings used <span className="muted">({settingsKeyList.length} override{settingsKeyList.length === 1 ? '' : 's'})</span>
          </summary>
          <div className="table-scroll">
            <table>
              <tbody>
                {settingsKeyList.map(key => (
                  <tr key={key}>
                    <td className="muted">{key}</td>
                    {runs.map(record => (
                      <td className="mono" key={record.id}>{record.settings_snapshot[key] ?? '—'}</td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </details>
      )}

      <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 8 }}>
        <BrandFooter toolVersion={toolVersion} />
      </div>
    </div>
  );
}
