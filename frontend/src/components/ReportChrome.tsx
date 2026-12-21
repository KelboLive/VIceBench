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