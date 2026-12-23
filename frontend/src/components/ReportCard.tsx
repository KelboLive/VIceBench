/**
 * The shareable-report card: a single run's headline numbers laid out for
 * pasting into Discord or a forum post. Reuses the app's own `.card`/
 * `.tile`/`.pill`/`.brand` classes (globals.css) rather than inventing new
 * styling, so an exported report looks like a screenshot of the app, not a
 * generic stat dump — and so this never drifts from the live UI's look.
 *
 * Pure/presentational: everything it needs comes in as props (a `RunDetail`-
 * shaped record + samples, plus the runner's display name, which depends on
 * `state.runner.options` and so is resolved by the caller). `ReportExport`
 * (report-export.ts) rasterizes whatever DOM node renders this to a PNG, and
 * serializes an equivalent standalone HTML file from the same data.
 */
import type { ReactElement } from 'react';
import type { RunRecord, Snapshot } from '../lib/api';
import { ReportFrameChart } from './ReportFrameChart';
import { Pill } from './Pill';
import { fmtRunDate, fmtMmSs, mbToGb, buildLabel } from '../lib/format';
import { HardwareLine, BrandFooter, SettingsUsedPanel } from './ReportChrome';

export function ReportCard({
  record,
  samples,
  runnerDisplayName,
}: {
  record: RunRecord;
  samples: Snapshot[];
  runnerDisplayName: string;
}): ReactElement {
  const { stats, hardware } = record;
  const clean = stats.hitch_count === 0;
  const frameMs = samples.map(s => s.frame_ms);

  return (
    <div className="card report-card">
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 10 }}>
        <div>
          <h3 style={{ marginBottom: 2 }}>{record.scene_name}</h3>
          <div className="meta-fine">
            {runnerDisplayName} · build {buildLabel(record)}
          </div>
        </div>
        <div className="row" style={{ gap: 6 }}>
          {record.contaminated && (
            <Pill
              tone="warn"
              title="Measured while background load competed for resources — these numbers may not be reliable"
            >
              Contaminated
            </Pill>
          )}
          <Pill tone={clean ? 'good' : 'warn'}>
            {clean ? 'clean run' : `${stats.hitch_count} hitch${stats.hitch_count === 1 ? '' : 'es'}`}
          </Pill>
        </div>
      </div>

      <HardwareLine hardware={hardware} driverVersion={record.driver_version} />

      <div className="statgrid">
        <div className="tile">
          <div className="label">Avg FPS</div>
          <div className="value">{Math.round(stats.avg_fps)}</div>
        </div>
        <div className="tile">
          <div className="label">1% low</div>
          <div className="value">{Math.round(stats.low_1pct_fps)}</div>
        </div>
        <div className="tile">
          <div className="label">0.1% low</div>
          <div className="value">{Math.round(stats.low_0_1pct_fps)}</div>
        </div>
      </div>

      <div className="section-title">Frame time</div>
      <ReportFrameChart data={frameMs} width={372} height={64} />

      <SettingsUsedPanel
        effectiveSettings={record.effective_settings?.values}
        settingsSnapshot={record.settings_snapshot}
      />

      <div
        className="meta-fine"
        style={{ display: 'flex', justifyContent: 'space-between', marginTop: 10, paddingTop: 10, borderTop: '1px solid var(--glass-border, rgba(255,255,255,0.08))' }}
      >
        <span>
          {stats.vram_available && <>VRAM {mbToGb(stats.peak_vram_mb).toFixed(1)}GB · </>}
          RAM {mbToGb(stats.peak_ram_process_mb).toFixed(1)}GB · {fmtMmSs(stats.duration_s)}
        </span>
      </div>

      <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 8 }}>
        <BrandFooter toolVersion={hardware.tool_version} />
        <span className="meta-fine">{fmtRunDate(record.started_at)}</span>
      </div>
    </div>
  );
}
