/**
 * The shareable-report card for an A/B session: the verdict banner plus a
 * per-arm metric comparison, in the same reused-CSS style as `ReportCard`
 * (see that file's doc comment — the rationale is identical here).
 */
import type { ReactElement } from 'react';
import type { AbTest, AbVerdict } from '../lib/api';
import { Pill } from './Pill';
import { HardwareLine, BrandFooter, SettingsUsedPanel } from './ReportChrome';
import { callLabel } from '../lib/verdict';
import { callTone } from '../tabs/abtest/meta';

export function AbReportCard({ test, verdict }: { test: AbTest; verdict: AbVerdict }): ReactElement {
  const { hardware } = test;
  return (
    <div className="card report-card">
      <div>
        <h3 style={{ marginBottom: 2 }}>{verdict.scene_name}</h3>
        <div className="meta-fine">
          {test.axis.toLowerCase()} comparison
          {test.driver_version && <> · driver {test.driver_version}</>}
        </div>
      </div>

      <HardwareLine hardware={hardware} driverVersion={test.driver_version} />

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
                  {callLabel(verdict.deltas.find(d => d.arm_id === arm.arm_id)?.call ?? 'InsufficientData')}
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

      <SettingsUsedPanel settingsSnapshot={test.settings_snapshot} />

      <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 8 }}>
        <BrandFooter toolVersion={hardware.tool_version} />
      </div>
    </div>
  );
}
