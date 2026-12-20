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
import { Sparkline } from './Sparkline';
import { Pill } from './Pill';
import { fmtRunDate, fmtMmSs, mbToGb } from '../lib/format';

/** Build label: user label, else git describe, else em dash — same rule as
 *  History's `buildLabel` (duplicated rather than imported to keep this
 *  component free of a tab-module dependency; both read the same fields). */
function buildLabel(record: RunRecord): string {
  return record.build.label ?? record.build.git_describe ?? '—';
}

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
    <div className="card" style={{ maxWidth: 420 }}>
      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', gap: 10 }}>
        <div>
          <h3 style={{ marginBottom: 2 }}>{record.scene_name}</h3>
          <div className="meta-fine">
            {runnerDisplayName} · build {buildLabel(record)}
          </div>
        </div>
        <Pill tone={clean ? 'good' : 'warn'}>
          {clean ? 'clean run' : `${stats.hitch_count} hitch${stats.hitch_count === 1 ? '' : 'es'}`}
        </Pill>
      </div>

      <div className="meta-fine" style={{ margin: '10px 0' }}>
        {hardware.gpu_name} / {hardware.cpu_name} / {Math.round(mbToGb(hardware.ram_total_mb))}GB
        {record.driver_version && <> · driver {record.driver_version}</>}
      </div>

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
      <Sparkline data={frameMs} mode="flow" width={372} height={64} />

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
        <span className="brand" style={{ fontSize: 13 }}>
          <span className="brand-vi">VI</span>ceBench {hardware.tool_version}
        </span>
        <span className="meta-fine">{fmtRunDate(record.started_at)}</span>
      </div>
    </div>
  );
}
