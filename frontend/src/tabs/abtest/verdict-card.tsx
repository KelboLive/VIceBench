/**
 * The verdict card: the headline banner (conclusion at a glance), the summary
 * line, the fairness checklist, the per-arm aggregation table and the deltas
 * vs the control with the noise-band calls. Split out of `AbTest.tsx`; the
 * headline derivation is pure over the shown verdict, so the card does it
 * itself, and every action arrives as a callback prop.
 */
import type { ReactElement } from 'react';
import type { AbVerdict } from '../../lib/api';
import { deltaColor, fmtSignedPct } from '../../lib/format';
import { callLabel } from '../../lib/verdict';
import { Pill } from '../../components/Pill';
import { WarnBanner } from '../../components/WarnBanner';
import { callTone } from './meta';

export function VerdictCard({
  shownVerdict,
  copied,
  onCopy,
  onShare,
  onClose,
}: {
  /** The verdict for the currently open session, or null while computing /
   *  while a different session's verdict is still loading. */
  shownVerdict: AbVerdict | null;
  /** Brief "Copied" feedback on the Copy Summary button. */
  copied: boolean;
  onCopy: () => void;
  onShare: () => void;
  onClose: () => void;
}): ReactElement {
  // Verdict headline, derived from the per-arm calls so the card reads as a
  // conclusion before the tables. Only the compared arms count (the control
  // is the baseline, not a finding); a LikelyReal finding outranks "needs
  // more runs", which outranks all-within-noise.
  const comparedDeltas = shownVerdict !== null ? shownVerdict.deltas.filter(d => !d.is_control) : [];
  const likelyRealDeltas = comparedDeltas.filter(d => d.call === 'LikelyReal');
  const insufficientDeltas = comparedDeltas.filter(d => d.call === 'InsufficientData');

  return (
    <div className="card">
      <div className="row mb-8">
        <h3 className="m-0">
          {shownVerdict !== null ? `Verdict — ${shownVerdict.scene_name}` : 'Verdict'}
        </h3>
        <span className="spacer" />
        <button
          type="button"
          className="btn small ghost"
          disabled={shownVerdict === null}
          onClick={onCopy}
        >
          {copied ? 'Copied' : 'Copy Summary'}
        </button>
        <button
          type="button"
          className="btn small ghost"
          disabled={shownVerdict === null}
          onClick={onShare}
        >
          Share
        </button>
        <button
          type="button"
          className="btn small ghost quiet"
          aria-label="Close verdict"
          onClick={onClose}
        >
          ✕
        </button>
      </div>

      {shownVerdict === null ? (
        <div className="meta-fine">Computing the verdict…</div>
      ) : (
        <>
          {/* Headline banner — the conclusion at a glance. Skipped for a
              control-only session (nothing is compared yet). */}
          {comparedDeltas.length > 0 && (
            likelyRealDeltas.length > 0 ? (
              <WarnBanner className="mb-10">
                {likelyRealDeltas.length === 1
                  ? 'One option differs beyond run-to-run noise'
                  : `${likelyRealDeltas.length} options differ beyond run-to-run noise`}{' '}
                — {likelyRealDeltas.map(d => d.label).join(', ')}.
              </WarnBanner>
            ) : insufficientDeltas.length > 0 ? (
              <WarnBanner className="mb-10">
                {insufficientDeltas.length === 1
                  ? 'One option still needs more runs before a call lands.'
                  : `${insufficientDeltas.length} options still need more runs before a call lands.`}
              </WarnBanner>
            ) : (
              <div className="banner mb-10">
                Every option is within run-to-run noise.
              </div>
            )
          )}
          <p className="desc mt-0">{shownVerdict.summary}</p>

          {/* Fairness checklist */}
          <div className="mb-10">
            {shownVerdict.fairness.map(f => (
              <div key={f.label} className="row" style={{ gap: 8, marginBottom: 4 }}>
                <Pill tone={f.ok ? 'good' : 'warn'}>{f.ok ? 'OK' : 'Check'}</Pill>
                <b>{f.label}</b>
                <span className="muted">{f.detail}</span>
              </div>
            ))}
          </div>

          {/* Per-arm aggregation */}
          <div className="table-scroll">
            <table>
              <thead>
                <tr>
                  <th>Option</th>
                  <th>Runs</th>
                  <th>Avg FPS</th>
                  <th>1% low</th>
                  <th>95% frame</th>
                  <th>Stutters</th>
                </tr>
              </thead>
              <tbody>
                {shownVerdict.arms.map(a => (
                  <tr key={a.arm_id}>
                    <td>
                      <b>{a.label}</b>
                      {a.is_control && (
                        <span className="ml-6">
                          <Pill tone="accent">Baseline</Pill>
                        </span>
                      )}
                      {a.below_repetitions && a.run_count > 0 && (
                        <span className="ml-6">
                          <Pill tone="warn" title={`Below the session's ${shownVerdict.repetitions} runs each`}>
                            {a.run_count}/{shownVerdict.repetitions}
                          </Pill>
                        </span>
                      )}
                    </td>
                    <td className="num">{a.run_count}</td>
                    <td className="num">
                      {a.run_count > 0 ? (
                        <>
                          {a.avg_fps_median.toFixed(1)}
                          <span className="muted ml-6">
                            {a.avg_fps_min.toFixed(1)}–{a.avg_fps_max.toFixed(1)}
                          </span>
                        </>
                      ) : (
                        <span className="muted">—</span>
                      )}
                    </td>
                    <td className="num">{a.run_count > 0 ? a.low_1pct_median.toFixed(1) : <span className="muted">—</span>}</td>
                    <td className="num">{a.run_count > 0 ? `${a.frame_ms_p95_median.toFixed(2)} ms` : <span className="muted">—</span>}</td>
                    <td className="num">
                      {a.run_count > 0 ? a.hitch_count_median.toFixed(1) : <span className="muted">—</span>}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          {/* Deltas vs the control + noise-band calls — a horizontal
              "worse/better" bar per option instead of a table of numbers.
              The scale is set by the largest comparable delta (floor 5%, 25%
              headroom) so N arms all share one readable axis; a call that
              actually lands (LikelyReal) gets a directional arrow. */}
          {(() => {
            const comparable = shownVerdict.deltas.filter(d => !d.is_control && d.call !== 'InsufficientData');
            const maxAbsPct = comparable.reduce((m, d) => Math.max(m, Math.abs(d.avg_fps_delta_pct)), 0);
            const controlArm = shownVerdict.arms.find(a => a.is_control);
            // The Welch confidence interval is in avg-FPS; the bar's scale is
            // a percentage of the control's median, so convert the same way
            // avg_fps_delta_pct does. Widens the scale's headroom so a wide
            // interval isn't clipped off the track.
            const ciPct = (fps: number): number =>
              controlArm !== undefined && controlArm.avg_fps_median > 0 ? (fps / controlArm.avg_fps_median) * 100 : 0;
            const maxAbsCiPct = comparable.reduce((m, d) => {
              if (d.avg_fps_ci_low === null || d.avg_fps_ci_high === null) return m;
              return Math.max(m, Math.abs(ciPct(d.avg_fps_ci_low)), Math.abs(ciPct(d.avg_fps_ci_high)));
            }, 0);
            const scale = Math.max(5, maxAbsPct * 1.25, maxAbsCiPct * 1.1);
            return (
              <div className="mt-10">
                <div className="abx-verdict-scale">
                  <span>← worse</span>
                  <span>better →</span>
                </div>
                {shownVerdict.deltas.map(d => {
                  const arm = shownVerdict.arms.find(a => a.arm_id === d.arm_id);
                  const pct = d.avg_fps_delta_pct;
                  // The control arm is the baseline — its delta is never toned.
                  const color = d.is_control ? 'var(--muted)' : deltaColor(pct, true);
                  const showsBar = !d.is_control && d.call !== 'InsufficientData';
                  const halfPct = showsBar ? Math.min(50, (Math.abs(pct) / scale) * 50) : 0;
                  const barClass = !showsBar ? 'flat' : pct >= 0 ? 'good' : 'bad';
                  const arrow = d.call === 'LikelyReal' ? (pct >= 0 ? '▲ ' : '▼ ') : '';
                  return (
                    <div key={d.arm_id}>
                      <div className="abx-delta-row">
                        <div className="abx-delta-label">
                          <b>{d.label}</b>
                          {d.is_control && (
                            <span className="ml-6">
                              <Pill tone="accent">Baseline</Pill>
                            </span>
                          )}
                        </div>
                        <div className="abx-delta-track">
                          <div className="abx-delta-mid" />
                          {showsBar && d.avg_fps_ci_low !== null && d.avg_fps_ci_high !== null && (() => {
                            // Shaded band for the Welch 95% CI, under the
                            // point-estimate bar — the chart's at-a-glance
                            // pass/fail stays the bar/arrow; this is the
                            // added rigor, not a replacement for it.
                            const lowPos = Math.max(0, Math.min(100, 50 + (ciPct(d.avg_fps_ci_low) / scale) * 50));
                            const highPos = Math.max(0, Math.min(100, 50 + (ciPct(d.avg_fps_ci_high) / scale) * 50));
                            const left = Math.min(lowPos, highPos);
                            const width = Math.abs(highPos - lowPos);
                            return width > 0 ? (
                              <div
                                className="abx-delta-ci"
                                style={{ left: `${left}%`, width: `${width}%` }}
                                title={`95% CI: ${d.avg_fps_ci_low >= 0 ? '+' : ''}${d.avg_fps_ci_low.toFixed(1)} to ${d.avg_fps_ci_high >= 0 ? '+' : ''}${d.avg_fps_ci_high.toFixed(1)} fps`}
                              />
                            ) : null;
                          })()}
                          {showsBar && (
                            <div
                              className={`abx-delta-bar ${barClass}`}
                              style={{ left: `${pct >= 0 ? 50 : 50 - halfPct}%`, width: `${halfPct}%` }}
                            />
                          )}
                        </div>
                        <div className="abx-delta-val" style={{ color: d.is_control ? undefined : color }}>
                          {d.is_control
                            ? arm !== undefined
                              ? `${arm.avg_fps_median.toFixed(1)} fps`
                              : '—'
                            : d.call === 'InsufficientData'
                              ? '—'
                              : `${arrow}${fmtSignedPct(pct)}`}
                        </div>
                      </div>
                      {!d.is_control && (
                        <div className="row meta-fine" style={{ gap: 10, marginTop: -2, marginBottom: 6 }}>
                          <span>
                            Δ 1% low {d.call === 'InsufficientData' ? '—' : `${d.low_1pct_delta >= 0 ? '+' : ''}${d.low_1pct_delta.toFixed(1)}`}
                          </span>
                          <span>
                            Δ 95% frame {d.call === 'InsufficientData' ? '—' : `${d.frame_ms_p95_delta >= 0 ? '+' : ''}${d.frame_ms_p95_delta.toFixed(2)} ms`}
                          </span>
                          {d.p_value !== null && d.avg_fps_ci_low !== null && d.avg_fps_ci_high !== null && (
                            <span title={`Welch's t-test, p = ${d.p_value.toFixed(3)}`}>
                              95% CI {d.avg_fps_ci_low >= 0 ? '+' : ''}
                              {d.avg_fps_ci_low.toFixed(1)} to {d.avg_fps_ci_high >= 0 ? '+' : ''}
                              {d.avg_fps_ci_high.toFixed(1)} fps
                            </span>
                          )}
                          <Pill tone={callTone(d.call)} title={d.summary}>
                            {callLabel(d.call)}
                          </Pill>
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            );
          })()}
        </>
      )}
    </div>
  );
}