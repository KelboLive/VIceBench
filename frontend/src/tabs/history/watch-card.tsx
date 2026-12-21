/**
 * The "Regression watch" card: pinned baselines with their drift verdicts,
 * plus the corrupt-watch banner. Split out of `History.tsx`; pure
 * presentational — the card resolves each watch's verdict and baseline record
 * from the loaded state, and every action arrives as a callback prop.
 */
import type { ReactElement } from 'react';
import type { DriftVerdict, RunRecord, Watch } from '../../lib/api';
import { fmtRunDate } from '../../lib/format';
import { Pill } from '../../components/Pill';
import { buildLabel, driftCallLabel, driftCallTone } from './helpers';

export function WatchCard({
  watches,
  watchesUnreadable,
  drift,
  history,
  busy,
  runnerName,
  onDeleteBaseline,
}: {
  watches: Watch[];
  /** How many saved watch files couldn't be read (corrupt watch.json). */
  watchesUnreadable: number;
  /** Drift verdicts, one per watch that has enough comparison data. */
  drift: DriftVerdict[];
  /** The loaded history, to resolve each baseline run's display data. */
  history: RunRecord[];
  busy: boolean;
  /** Resolve a record's runner to its display name. */
  runnerName: (record: RunRecord) => string;
  onDeleteBaseline: (watchId: string) => void;
}): ReactElement {
  return (
    <div className="card">
      <h3>Regression watch</h3>
      <p className="desc" style={{ marginTop: 0 }}>
        A watch pins one saved run as the baseline for its scene. Later runs of the
        same scene are compared against it — the verdict reuses the A/B noise band,
        so a call needs at least 3 comparison runs.
      </p>
      {watchesUnreadable > 0 && (
        <div className="banner warn">
          ◆&nbsp;
          <span>
            <b>Watches</b> — {watchesUnreadable} saved watch(es) couldn't be
            read (a corrupt watch.json) and are missing.
          </span>
        </div>
      )}
      {watches.length > 0 && (
        <div className="table-scroll">
          <table>
            <thead>
              <tr>
                <th>Scene</th>
                <th>Baseline</th>
                <th>Pinned</th>
                <th>Note</th>
                <th>Drift</th>
                <th></th>
              </tr>
            </thead>
            <tbody>
              {watches.map(watch => {
                const verdict = drift.find(d => d.watch_id === watch.id) ?? null;
                const baselineRecord =
                  history.find(r => r.id === watch.baseline_run_id) ?? null;
                return (
                  <tr key={watch.id}>
                    <td>
                      <b>{watch.scene_name}</b>
                      <div className="meta-fine">
                        <span className="mono">{watch.scene_macro_hash}</span>
                      </div>
                    </td>
                    <td>
                      {baselineRecord !== null ? (
                        <>
                          {fmtRunDate(baselineRecord.started_at)} ·{' '}
                          {baselineRecord.stats.avg_fps.toFixed(1)} FPS
                          <div className="meta-fine">
                            {buildLabel(baselineRecord)} · {runnerName(baselineRecord)} ·{' '}
                            {baselineRecord.driver_version ?? '—'}
                          </div>
                        </>
                      ) : (
                        <span className="muted">run no longer in history</span>
                      )}
                    </td>
                    <td className="mono muted">{fmtRunDate(watch.created_at)}</td>
                    <td>{watch.note ?? '—'}</td>
                    <td>
                      {verdict === null ? (
                        <span className="muted">—</span>
                      ) : (
                        <>
                          <Pill tone={driftCallTone(verdict)} title={verdict.summary}>
                            {driftCallLabel(verdict.call)}
                          </Pill>
                          {verdict.excluded_contaminated > 0 && (
                            <div className="meta-fine" style={{ marginTop: 4 }}>
                              <span className="muted">
                                {verdict.excluded_contaminated} contaminated run(s) excluded
                                from the comparison
                              </span>
                            </div>
                          )}
                          {(verdict.call === 'WithinNoise' || verdict.call === 'LikelyReal') && (
                            <div className="meta-fine" style={{ marginTop: 4 }}>
                              {verdict.baseline_avg_fps.toFixed(1)} →{' '}
                              {verdict.comparison_avg_fps_median.toFixed(1)} FPS
                              <span
                                style={{
                                  color:
                                    Math.abs(verdict.avg_fps_delta_pct) < 1
                                      ? 'var(--muted)'
                                      : verdict.avg_fps_delta >= 0
                                        ? 'var(--good)'
                                        : 'var(--bad)',
                                  marginLeft: 6,
                                  fontFamily: 'var(--font-mono)',
                                }}
                              >
                                {verdict.avg_fps_delta >= 0 ? '+' : ''}
                                {verdict.avg_fps_delta.toFixed(1)} (
                                {verdict.avg_fps_delta_pct >= 0 ? '+' : ''}
                                {verdict.avg_fps_delta_pct.toFixed(1)}%)
                              </span>
                              <span className="muted">
                                {' '}· ±{verdict.noise_band.toFixed(1)} band ·{' '}
                                {verdict.comparison_run_count} runs
                              </span>
                            </div>
                          )}
                        </>
                      )}
                    </td>
                    <td>
                      <button
                        type="button"
                        className="btn small ghost quiet danger-quiet"
                        disabled={busy}
                        aria-label={`Delete watch for ${watch.scene_name}`}
                        title="Remove this watch — the runs stay untouched"
                        onClick={() => onDeleteBaseline(watch.id)}
                      >
                        Delete
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}