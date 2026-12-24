/**
 * The status strip under the hero: whether the layer's settings file is found,
 * the hardware, the build and driver runs are stamped with, and where frames
 * are read from. Pure presentational. The runner and the scene are in the hero.
 */
import type { ReactElement } from 'react';
import type { FrameSourceKind, HardwareInfo } from '../../lib/api';
import { StatusHero } from './status-hero';

export function StatusBar({
  detected,
  settingsFile,
  layerName,
  hw,
  buildLabel,
  driverLabel,
  frameSource,
}: {
  detected: boolean;
  /** The file the layer keeps its settings in. */
  settingsFile: string;
  layerName: string;
  hw: HardwareInfo;
  buildLabel: string;
  driverLabel: string;
  frameSource: FrameSourceKind | null;
}): ReactElement {
  return (
    <div className="subbar metabar">
      <StatusHero
        label={detected ? `${settingsFile} detected` : `No ${layerName} folder`}
        tone={detected ? 'good' : 'warn'}
      />
      <StatusHero
        label={
          frameSource === 'PresentMon'
            ? 'PresentMon ready'
            : frameSource === 'WindowCaption'
              ? 'Window title (coarse)'
              : 'Not attached'
        }
        tone={frameSource === 'PresentMon' ? 'good' : frameSource === 'WindowCaption' ? 'warn' : 'bad'}
      />
      {driverLabel !== '' && <span className="meta-fine">Driver {driverLabel}</span>}
      {buildLabel !== '' && <span className="meta-fine">Build {buildLabel}</span>}
      <span className="row-break" />
      <span className="spec">
        <span className="spec-k">CPU</span>
        {hw.cpu_name}
      </span>
      <span className="spec">
        <span className="spec-k">GPU</span>
        {hw.gpu_name} · {Math.round(hw.gpu_vram_total_mb / 1024)} GB
      </span>
      <span className="spec">
        <span className="spec-k">RAM</span>
        {Math.round(hw.ram_total_mb / 1024)} GB
      </span>
    </div>
  );
}
