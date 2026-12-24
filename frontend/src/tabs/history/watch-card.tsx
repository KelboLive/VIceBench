/**
 * The "Regression watch" card: pinned baselines with their drift verdicts,
 * plus the corrupt-watch banner. Split out of `History.tsx`; promoted into
 * its own small bordered card with an icon header, one mini-row per watch
 * instead of a plain table — pure presentational, every action arrives as a
 * callback prop.
 */
import type { ReactElement } from 'react';
import type { DriftVerdict, RunRecord, Watch } from '../../lib/api';
import { deltaColor, fmtRunDate, fmtSignedPct } from '../../lib/format';
import { Pill } from '../../components/Pill';
import { Tooltip } from '../../components/Tooltip';
import { WarnBanner } from '../../components/WarnBanner';
import { EyeIcon, TrashIcon } from './icons';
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
      <h3 className="icon-h">
        <EyeIcon />
        Regression watch
      </h3>
      <p className="desc mt-0">
        A watch pins one saved run as the baseline for its scene. Later runs of the
        same scene are compared against it — the verdict reuses the noise band of tests,
        so a call needs at least 3 comparison runs.
      </p>
      {watchesUnreadable > 0 && (
        <WarnBanner>
          <b>Watches</b> — {watchesUnreadable} saved watch(es) couldn't be
          read (a corrupt watch.json) and are missing.
        </WarnBanner>
      )}
      {watches.length > 0 && (
        <div className="hr-mini-rows">
          {watches.map(watch => {
            const verdict = drift.find(d => d.watch_id === watch.id) ?? null;
            const baselineRecord =
              history.find(r => r.id === watch.baseline_run_id) ?? null;
            return (
              <div className="hr-mini-row" key={watch.id}>
                <div className="hr-mini-row-scene">
                  <b>{watch.scene_name}</b>
                  <div className="meta-fine">
                    <span className="mono">{watch.scene_macro_hash}</span>
                  </div>
                </div>
                <div className="hr-mini-row-baseline">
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
                  <div className="meta-fine mt-4">
                    Pinned {fmtRunDate(watch.created_at)}
                    {watch.note !== null && (
                      <>
                        {' · '}
                        <span>{watch.note}</span>
                      </>
                    )}
                  </div>
                </div>
                <div className="hr-mini-row-drift">
                  {verdict === null ? (
                    <span className="muted">—</span>
                  ) : (
                    <>
                      <Tooltip content={verdict.summary}>
                        <Pill tone={driftCallTone(verdict)}>{driftCallLabel(verdict.call)}</Pill>
                      </Tooltip>
                      {verdict.excluded_contaminated > 0 && (
                        <div className="meta-fine mt-4">
                          <span className="muted">
                            {verdict.excluded_contaminated} contaminated run(s) excluded
                            from the comparison
                          </span>
                        </div>
                      )}
                      {(verdict.call === 'WithinNoise' || verdict.call === 'LikelyReal') && (
                        <div className="meta-fine mt-4">
                          {verdict.baseline_avg_fps.toFixed(1)} →{' '}
                          {verdict.comparison_avg_fps_median.toFixed(1)} FPS
                          <span
                            style={{
                              color: deltaColor(verdict.avg_fps_delta_pct, true),
                              marginLeft: 6,
                              fontFamily: 'var(--font-mono)',
                            }}
                          >
                            {verdict.avg_fps_delta >= 0 ? '+' : ''}
                            {verdict.avg_fps_delta.toFixed(1)} ({fmtSignedPct(verdict.avg_fps_delta_pct)})
                          </span>
                          <span className="muted">
                            {' '}· ±{verdict.noise_band.toFixed(1)} band ·{' '}
                            {verdict.comparison_run_count} runs
                          </span>
                        </div>
                      )}
                    </>
                  )}
                </div>
                <Tooltip content="Remove this watch — the runs stay untouched">
                  <button
                    type="button"
                    className="hr-icon-btn danger"
                    disabled={busy}
                    aria-label={`Delete watch for ${watch.scene_name}`}
                    onClick={() => onDeleteBaseline(watch.id)}
                  >
                    <TrashIcon />
                  </button>
                </Tooltip>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
