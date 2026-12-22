/**
 * The "Compare builds" card: frontend-only side-by-side comparison of the
 * checked runs, with the first checked run as the baseline. Split out of
 * `History.tsx`; the fairness warnings (macro/settings/build/hardware/driver
 * disagreement) and the % delta cells are pure derivation over the checked
 * set, so the card does them itself.
 *
 * The compare panel intentionally does NOT port `noise_band` or
 * `shortlog_between` (not ported to Tauri); `macro_mismatch_warnings` is.
 */
import { useState, type ReactElement } from 'react';
import type { RunRecord, Stats } from '../../lib/api';
import { deltaColor, fmtMmSs, fmtSignedPct } from '../../lib/format';
import { Pill } from '../../components/Pill';
import { EmptyNote, CompareIcon } from '../../components/EmptyNote';
import { WarnBanner } from '../../components/WarnBanner';
import { ReportModal } from '../../components/ReportModal';
import { MultiCompareReportCard } from '../../components/MultiCompareReportCard';
import { buildLabel, settingsDiffer } from './helpers';

/** One compare cell: value + % delta vs the baseline, toned by improvement. */
function MetricCell({
  record,
  baseline,
  get,
  higherIsBetter,
  fmt,
}: {
  record: RunRecord;
  baseline: RunRecord | null;
  get: (s: Stats) => number;
  higherIsBetter: boolean;
  fmt: (v: number) => string;
}): ReactElement {
  const v = get(record.stats);
  let delta: ReactElement | null = null;
  if (baseline !== null && record.id !== baseline.id) {
    const b = get(baseline.stats);
    if (Math.abs(b) > 1e-9) {
      const pct = ((v - b) / b) * 100;
      delta = (
        <span className="delta-pct" style={{ color: deltaColor(pct, higherIsBetter), marginLeft: 6 }}>
          {fmtSignedPct(pct)}
        </span>
      );
    }
  }
  return (
    <td className="num">
      {fmt(v)}
      {delta}
    </td>
  );
}

export function CompareCard({
  checked,
  runnerName,
}: {
  /** The checked runs, in history order; the first is the baseline. */
  checked: RunRecord[];
  /** Resolve a record's runner to its display name. */
  runnerName: (record: RunRecord) => string;
}): ReactElement {
  const [sharing, setSharing] = useState(false);
  const baseline = checked.length >= 2 ? checked[0] : null;

  // ── Fairness warnings (macro_mismatch_warnings, ported from egui) ───────
  // Only surface a warning when the checked set actually disagrees on a
  // factor that changes what the numbers mean. `noise_band` and
  // `shortlog_between` stay unported.
  const fairnessWarnings: Array<{ lead: string; body: string }> = [];
  if (checked.length >= 2) {
    const first = checked[0];
    if (checked.some(r => r.scene_macro_hash !== first.scene_macro_hash)) {
      fairnessWarnings.push({
        lead: 'Scene Replay',
        body: "These runs replayed different input for the same scene — their numbers aren't comparable.",
      });
    }
    if (checked.some(r => settingsDiffer(r.settings_snapshot, first.settings_snapshot))) {
      fairnessWarnings.push({
        lead: 'Settings',
        body: 'These runs used different settings — the FPS delta may be a settings difference, not hardware/build.',
      });
    }
    if (
      checked.some(
        r => r.build.git_describe !== first.build.git_describe || r.build.label !== first.build.label,
      )
    ) {
      fairnessWarnings.push({ lead: 'Builds', body: 'Different builds.' });
    }
    if (
      checked.some(
        r => r.hardware.cpu_name !== first.hardware.cpu_name || r.hardware.gpu_name !== first.hardware.gpu_name,
      )
    ) {
      fairnessWarnings.push({ lead: 'Hardware', body: 'Different hardware.' });
    }
    const drivers = new Set(
      checked.map(r => r.driver_version).filter((d): d is string => d !== null),
    );
    if (drivers.size > 1) {
      fairnessWarnings.push({ lead: 'Drivers', body: 'Different driver versions.' });
    }
  }

  return (
    <div className="card">
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
        <h3 className="icon-h">
          <CompareIcon />
          Compare builds
        </h3>
        {checked.length >= 2 && (
          <button type="button" className="btn small ghost" onClick={() => setSharing(true)}>
            Share this comparison
          </button>
        )}
      </div>
      {checked.length < 2 ? (
        <EmptyNote icon={<CompareIcon />}>
          Check two or more runs above to compare builds side by side.
        </EmptyNote>
      ) : (
        <>
          {fairnessWarnings.map(w => (
            <WarnBanner key={w.lead}>
              <b>{w.lead}</b> — {w.body}
            </WarnBanner>
          ))}
          <div className="table-scroll">
            <table>
              <thead>
                <tr>
                  <th></th>
                  {checked.map(record => (
                    <th key={record.id}>
                      {buildLabel(record)}
                      {record.id === baseline?.id && (
                        <span style={{ textTransform: 'none', marginLeft: 6 }}>
                          <Pill tone="accent">Baseline</Pill>
                        </span>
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
                  {checked.map(record => (
                    <MetricCell
                      key={record.id}
                      record={record}
                      baseline={baseline}
                      get={s => s.avg_fps}
                      higherIsBetter
                      fmt={v => v.toFixed(1)}
                    />
                  ))}
                </tr>
                <tr>
                  <td className="muted">1% low</td>
                  {checked.map(record => (
                    <MetricCell
                      key={record.id}
                      record={record}
                      baseline={baseline}
                      get={s => s.low_1pct_fps}
                      higherIsBetter
                      fmt={v => v.toFixed(1)}
                    />
                  ))}
                </tr>
                <tr>
                  <td className="muted">Hitches</td>
                  {checked.map(record => (
                    <MetricCell
                      key={record.id}
                      record={record}
                      baseline={baseline}
                      get={s => s.hitch_count}
                      higherIsBetter={false}
                      fmt={v => String(Math.round(v))}
                    />
                  ))}
                </tr>
                <tr>
                  <td className="muted">Duration</td>
                  {checked.map(record => (
                    <MetricCell
                      key={record.id}
                      record={record}
                      baseline={baseline}
                      get={s => s.duration_s}
                      higherIsBetter={false}
                      fmt={v => fmtMmSs(v)}
                    />
                  ))}
                </tr>
                <tr>
                  <td className="muted">Driver</td>
                  {checked.map(record => (
                    <td key={record.id} className="mono muted">
                      {record.driver_version ?? '—'}
                    </td>
                  ))}
                </tr>
              </tbody>
            </table>
          </div>
        </>
      )}

      {sharing && checked.length >= 2 && (
        <ReportModal
          title="Run comparison — shareable report"
          baseName={`compare-${checked.length}-runs`}
          onClose={() => setSharing(false)}
        >
          <MultiCompareReportCard runs={checked} runnerName={runnerName} />
        </ReportModal>
      )}
    </div>
  );
}