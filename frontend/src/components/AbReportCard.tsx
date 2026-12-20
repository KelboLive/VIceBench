/**
 * The shareable-report card for an A/B session: the verdict banner plus a
 * per-arm metric comparison, in the same reused-CSS style as `ReportCard`
 * (see that file's doc comment — the rationale is identical here).
 */
import type { ReactElement } from 'react';
import type { AbTest, AbVerdict, VerdictCall } from '../lib/api';
import { Pill } from './Pill';
import { mbToGb } from '../lib/format';
import { callTone } from '../tabs/AbTest';

const CALL_LABEL: Record<VerdictCall, string> = {
  Control: 'control',
  LikelyReal: 'likely real',
  WithinNoise: 'within noise',
  InsufficientData: 'needs more runs',
};

export function AbReportCard({ test, verdict }: { test: AbTest; verdict: AbVerdict }): ReactElement {
  const { hardware } = test;
  return (
    <div className="card" style={{ maxWidth: 460 }}>
      <div>
        <h3 style={{ marginBottom: 2 }}>{verdict.scene_name}</h3>
        <div className="meta-fine">
          {test.axis.toLowerCase()} comparison
          {test.driver_version && <> · driver {test.driver_version}</>}
        </div>
      </div>

      <div className="meta-fine" style={{ margin: '10px 0' }}>
        {hardware.gpu_name} / {hardware.cpu_name} / {Math.round(mbToGb(hardware.ram_total_mb))}GB
      </div>

      <div className="banner" style={{ alignItems: 'flex-start' }}>
        <span style={{ flex: 1 }}>{verdict.summary}</span>
      </div>

      <div className="statgrid">
        {verdict.arms.map(arm => (
          <div className="tile" key={arm.arm_id}>
            <div className="label" style={{ display: 'flex', justifyContent: 'space-between', gap: 6 }}>
              <span>{arm.label}</span>
              {!arm.is_control && (
                <Pill tone={callTone(verdict.deltas.find(d => d.arm_id === arm.arm_id)?.call ?? 'InsufficientData')}>
                  {CALL_LABEL[verdict.deltas.find(d => d.arm_id === arm.arm_id)?.call ?? 'InsufficientData']}
                </Pill>
              )}
            </div>
            <div className="value">
              {Math.round(arm.avg_fps_median)}
              <small>avg fps</small>
            </div>
            <div className="meta-fine">
              1% low {Math.round(arm.low_1pct_median)} · {arm.run_count} run{arm.run_count === 1 ? '' : 's'}
              {arm.below_repetitions && ` of ${test.repetitions}`}
            </div>
          </div>
        ))}
      </div>

      <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 8 }}>
        <span className="brand" style={{ fontSize: 13 }}>
          <span className="brand-vi">VI</span>ceBench {hardware.tool_version}
        </span>
      </div>
    </div>
  );
}
