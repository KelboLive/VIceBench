/**
 * The verdict card: the headline banner (conclusion at a glance), the summary
 * line, the fairness checklist, the per-arm aggregation table and the deltas
 * vs the control with the noise-band calls. Split out of `AbTest.tsx`; the
 * headline derivation is pure over the shown verdict, so the card does it
 * itself, and every action arrives as a callback prop.
 */
import type { ReactElement } from 'react';
import type { AbVerdict } from '../../lib/api';
import { Pill } from '../../components/Pill';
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
              <div className="banner warn mb-10">
                ◆&nbsp;
                <span>
                  {likelyRealDeltas.length === 1
                    ? 'One option differs beyond run-to-run noise'
                    : `${likelyRealDeltas.length} options differ beyond run-to-run noise`}{' '}
                  — {likelyRealDeltas.map(d => d.label).join(', ')}.
                </span>
              </div>
            ) : insufficientDeltas.length > 0 ? (
              <div className="banner warn mb-10">
                ◆&nbsp;
                <span>
                  {insufficientDeltas.length === 1
                    ? 'One option still needs more runs before a call lands.'
                    : `${insufficientDeltas.length} options still need more runs before a call lands.`}
                </span>
              </div>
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
                  <th>Hitches</th>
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

          {/* Deltas vs the control + noise-band calls */}
          <div className="table-scroll mt-10">
            <table>
              <thead>
                <tr>
                  <th>Option</th>
                  <th>Δ Avg FPS</th>
                  <th>Δ 1% low</th>
                  <th>Δ 95% frame</th>
                  <th>Call</th>
                </tr>
              </thead>
              <tbody>
                {shownVerdict.deltas.map(d => {
                  const pct = d.avg_fps_delta_pct;
                  const color =
                    d.is_control || Math.abs(pct) < 1
                      ? 'var(--muted)'
                      : pct > 0
                        ? 'var(--good)'
                        : 'var(--bad)';
                  return (
                    <tr key={d.arm_id}>
                      <td>
                        <b>{d.label}</b>
                        {d.is_control && (
                          <span className="ml-6">
                            <Pill tone="accent">Baseline</Pill>
                          </span>
                        )}
                      </td>
                      <td className="num">
                        {d.is_control || d.call === 'InsufficientData' ? (
                          <span className="muted">—</span>
                        ) : (
                          <>
                            {d.avg_fps_delta >= 0 ? '+' : ''}
                            {d.avg_fps_delta.toFixed(1)}
                            <span style={{ color, marginLeft: 6, fontFamily: 'var(--font-mono)', fontSize: 11 }}>
                              {pct >= 0 ? '+' : ''}
                              {pct.toFixed(1)}%
                            </span>
                          </>
                        )}
                      </td>
                      <td className="num">
                        {d.is_control || d.call === 'InsufficientData'
                          ? <span className="muted">—</span>
                          : `${d.low_1pct_delta >= 0 ? '+' : ''}${d.low_1pct_delta.toFixed(1)}`}
                      </td>
                      <td className="num">
                        {d.is_control || d.call === 'InsufficientData'
                          ? <span className="muted">—</span>
                          : `${d.frame_ms_p95_delta >= 0 ? '+' : ''}${d.frame_ms_p95_delta.toFixed(2)} ms`}
                      </td>
                      <td>
                        <Pill tone={callTone(d.call)} title={d.summary}>
                          {d.call === 'LikelyReal'
                            ? 'Likely real'
                            : d.call === 'WithinNoise'
                              ? 'Within noise'
                              : d.call === 'InsufficientData'
                                ? 'No call yet'
                                : 'Baseline'}
                        </Pill>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </>
      )}
    </div>
  );
}