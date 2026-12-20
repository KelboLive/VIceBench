/**
 * The hardware metabar: CPU / GPU / RAM specs plus the frame-source hero
 * (PresentMon ready / Window caption / Not attached). Split out of
 * `Dashboard.tsx`; pure presentational.
 */
import type { ReactElement } from 'react';
import type { FrameSourceKind, HardwareInfo } from '../../lib/api';
import { StatusHero } from './status-hero';

export function HardwareBar({
  hw,
  frameSource,
}: {
  hw: HardwareInfo;
  frameSource: FrameSourceKind | null;
}): ReactElement {
  return (
    <div className="subbar metabar">
      <span className="spec">
        <span className="spec-k">CPU</span>
        {hw.cpu_name}
      </span>
      <span className="meta-div" />
      <span className="spec">
        <span className="spec-k">GPU</span>
        {hw.gpu_name} · {Math.round(hw.gpu_vram_total_mb / 1024)} GB
      </span>
      <span className="meta-div" />
      <span className="spec">
        <span className="spec-k">RAM</span>
        {Math.round(hw.ram_total_mb / 1024)} GB
      </span>
      <span className="spacer" />
      <StatusHero
        label={
          frameSource === 'PresentMon'
            ? 'PresentMon ready'
            : frameSource === 'WindowCaption'
              ? 'Window caption (coarse)'
              : 'Not attached'
        }
        tone={
          frameSource === 'PresentMon' ? 'good' : frameSource === 'WindowCaption' ? 'warn' : 'bad'
        }
      />
    </div>
  );
}