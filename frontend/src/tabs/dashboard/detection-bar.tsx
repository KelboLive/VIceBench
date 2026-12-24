/**
 * The detection / runner metabar: settings.ini detection hero, the active
 * runner spec with its hover tip, the build/driver fine print, the spark-mode
 * toggle (store-bound, so it renders itself), and the selected-scene chip.
 * Split out of `Dashboard.tsx`; pure presentational.
 */
import type { ReactElement } from 'react';
import { SparkToggle } from '../../components/SparkToggle';
import { StatusHero } from './status-hero';
import { RUNNER_TIP } from './meta';

export function DetectionBar({
  detected,
  settingsFile,
  layerName,
  runnerValue,
  buildLabel,
  driverLabel,
  sceneName,
}: {
  detected: boolean;
  /** The file the layer keeps its settings in. */
  settingsFile: string;
  layerName: string;
  runnerValue: string;
  buildLabel: string;
  driverLabel: string;
  /** The selected scene's name, or null when nothing is selected. */
  sceneName: string | null;
}): ReactElement {
  return (
    <div className="subbar metabar">
      <StatusHero
        label={detected ? `${settingsFile} detected` : `No ${layerName} folder`}
        tone={detected ? 'good' : 'warn'}
      />
      <span className="meta-div" />
      <span className="spec runner-spec" title={RUNNER_TIP}>
        <span className="spec-k">Runner</span>
        <b className="runner-val">{runnerValue}</b>
      </span>
      {buildLabel !== '' && <span className="meta-fine">Build {buildLabel}</span>}
      {buildLabel !== '' && driverLabel !== '' && <span className="meta-div" />}
      {driverLabel !== '' && <span className="meta-fine">Driver {driverLabel}</span>}
      <span className="spacer" />
      <SparkToggle />
      <span className={sceneName === null ? 'scene-chip' : 'scene-chip sel'}>
        <span className="dot hollow" />
        Scene: {sceneName ?? 'Not Selected'}
      </span>
    </div>
  );
}