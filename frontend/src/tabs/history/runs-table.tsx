/**
 * The runs table: one row per recorded run — the compare checkbox, the
 * scene/build/runner pills (plus a warning pill on contaminated runs),
 * date, driver, the avg-FPS / 1%-low / hitches columns, and the Graph /
 * Watch / Delete action group. Split out of `History.tsx`; pure
 * presentational, every action arrives as a callback prop.
 */
import type { ReactElement } from 'react';
import type { RunRecord } from '../../lib/api';
import { fmtRunDate } from '../../lib/format';
import { Pill } from '../../components/Pill';
import { buildLabel } from './helpers';

export function RunsTable({
  history,
  selected,
  busy,
  detailId,
  runnerName,
  onToggleSelect,
  onToggleGraph,
  onPinBaseline,
  onDeleteRun,
}: {
  history: RunRecord[];
  /** Run ids checked for the Compare panel. */
  selected: Set<string>;
  busy: boolean;
  /** The run whose detail panel is open, or null. */
  detailId: string | null;
  /** Resolve a record's runner to its display name. */
  runnerName: (record: RunRecord) => string;
  onToggleSelect: (id: string) => void;
  onToggleGraph: (id: string) => void;
  onPinBaseline: (record: RunRecord) => void;
  onDeleteRun: (id: string) => void;
}): ReactElement {
  return (
    <div className="card" style={{ padding: '6px 6px 2px' }}>
      <div className="table-scroll">
        <table>
          <thead>
            <tr>
              <th style={{ width: 30 }}></th>
              <th>Scene / Build</th>
              <th>Date</th>
              <th>Driver</th>
              <th>Avg FPS</th>
              <th>1% low</th>
              <th>Hitches</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            {history.map(record => (
              <tr key={record.id}>
                <td>
                  <input
                    type="checkbox"
                    checked={selected.has(record.id)}
                    onChange={() => onToggleSelect(record.id)}
                    aria-label={`Compare ${record.scene_name}`}
                  />
                </td>
                <td>
                  <b>{record.scene_name}</b>{' '}
                  <Pill tone="accent">{buildLabel(record)}</Pill>{' '}
                  <Pill tone="accent" title="Compatibility layer this run used">
                    {runnerName(record)}
                  </Pill>{' '}
                  {record.contaminated && (
                    <Pill
                      tone="warn"
                      title="Measured while background load competed for resources — excluded from A/B, drift, and repeatability comparisons"
                    >
                      Contaminated
                    </Pill>
                  )}
                </td>
                <td className="mono muted">{fmtRunDate(record.started_at)}</td>
                <td className="mono muted">{record.driver_version ?? '—'}</td>
                <td className="num">{record.stats.avg_fps.toFixed(1)}</td>
                <td className="num">{record.stats.low_1pct_fps.toFixed(1)}</td>
                <td>
                  <Pill tone={record.stats.hitch_count > 0 ? 'warn' : 'good'}>
                    {record.stats.hitch_count}
                  </Pill>
                </td>
                <td>
                  <div className="row" style={{ gap: 6 }}>
                    <button
                      type="button"
                      className="btn small ghost"
                      disabled={busy}
                      aria-pressed={detailId === record.id}
                      onClick={() => onToggleGraph(record.id)}
                    >
                      Graph
                    </button>
                    <button
                      type="button"
                      className="btn small ghost"
                      disabled={busy}
                      title="Pin this run as its scene's regression-watch baseline"
                      onClick={() => onPinBaseline(record)}
                    >
                      Watch
                    </button>
                    <button
                      type="button"
                      className="btn small ghost quiet danger-quiet"
                      disabled={busy}
                      onClick={() => onDeleteRun(record.id)}
                    >
                      Delete
                    </button>
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}