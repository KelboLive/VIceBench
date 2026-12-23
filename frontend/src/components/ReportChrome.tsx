import type { ReactElement } from 'react';
import type { HardwareInfo } from '../lib/api';
import { mbToGb } from '../lib/format';

/**
 * The hardware meta line + brand footer shared by both shareable report cards
 * (`ReportCard`, `AbReportCard`). These are the exportable surfaces (PNG/HTML
 * pasted into Discord/forums) — a branding change must land in both or the
 * exports diverge, so the markup lives here once.
 */

/** GPU / CPU / RAM line (+ optional driver, which lives on the record/test,
 *  not on the hardware info). */
export function HardwareLine({
  hardware,
  driverVersion,
}: {
  hardware: HardwareInfo;
  driverVersion?: string | null;
}): ReactElement {
  return (
    <div className="meta-fine" style={{ margin: '10px 0' }}>
      {hardware.gpu_name} / {hardware.cpu_name} / {Math.round(mbToGb(hardware.ram_total_mb))}GB
      {driverVersion && <> · driver {driverVersion}</>}
    </div>
  );
}

/** The "VIceBench <version>" brand line. */
export function BrandFooter({ toolVersion }: { toolVersion: string }): ReactElement {
  return (
    <span className="brand sm">
      <span className="brand-vi">VI</span>ceBench {toolVersion}
    </span>
  );
}

/** Collapsible "Settings used" section, shared by the report cards. Prefers
 *  `effectiveSettings` (the full resolved picture — every registry setting,
 *  not just overrides) when the run/test carries one, else falls back to
 *  `settingsSnapshot` (the editor's non-default overrides). Renders nothing
 *  when there's no data either way, rather than an empty collapsed shell.
 *
 *  Uses a native `<details>/<summary>` rather than the app's JS-driven
 *  `Disclosure` component: `ReportCard`/`AbReportCard` get frozen into a
 *  standalone HTML file via `node.outerHTML` with no script tag (see
 *  `report-export.ts`), so a JS-toggled disclosure would export inert —
 *  `<details>` stays interactive with zero script. */
export function SettingsUsedPanel({
  effectiveSettings,
  settingsSnapshot,
}: {
  effectiveSettings?: Record<string, string> | null;
  settingsSnapshot: Record<string, string>;
}): ReactElement | null {
  const full = effectiveSettings != null;
  const values = full ? effectiveSettings! : settingsSnapshot;
  const entries = Object.entries(values).sort(([a], [b]) => a.localeCompare(b));
  if (entries.length === 0) return null;

  return (
    <details className="report-settings">
      <summary className="section-title">
        Settings used <span className="muted">({entries.length}{full ? '' : ' override' + (entries.length === 1 ? '' : 's')})</span>
      </summary>
      <div className="report-settings-list">
        {entries.map(([key, value]) => (
          <div className="report-settings-row" key={key}>
            <span className="meta-fine">{key}</span>
            <span className="mono report-settings-val">{value}</span>
          </div>
        ))}
      </div>
    </details>
  );
}