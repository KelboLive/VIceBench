/**
 * One saved scene: its name, a line saying what a benchmark of it does, what's
 * missing for it (each a button that fixes it), Benchmark, and the rest behind
 * "…". Split out of `Scenes.tsx` so the tab file owns the rename state and the
 * row owns its own layout; pure presentational, every action arrives as a
 * callback prop.
 */
import type { ReactElement } from 'react';
import type { SceneRow } from '../../lib/api';
import { PluginLink } from '../../components/PluginLink';
import { Menu, MoreIcon, type MenuItem } from '../../components/Menu';
import { Tooltip } from '../../components/Tooltip';
import { pluginNamed } from '../../lib/plugins';
import { sceneLine } from './helpers';

export function SceneItem({
  scene,
  busy,
  canBenchmark,
  renaming,
  renameDraft,
  layerName,
  needsSetup,
  keroseneInstalled,
  onSetup,
  onBenchmark,
  onDrive,
  onFly,
  onExport,
  onDelete,
  onStartRename,
  onCommitRename,
  onCancelRename,
  onRenameDraft,
}: {
  scene: SceneRow;
  busy: boolean;
  /** Nothing else is running in the game. */
  canBenchmark: boolean;
  /** This row's name is being edited inline. */
  renaming: boolean;
  /** The inline editor's current draft text. */
  renameDraft: string;
  /** The layer this scene runs on, when that isn't the one in effect. */
  layerName: string | null;
  /** That layer's folder isn't set up: a run would be refused. */
  needsSetup: boolean;
  /** `null` while that isn't known. */
  keroseneInstalled: boolean | null;
  /** Jump to App settings (the layer's folder is set there). */
  onSetup: () => void;
  onBenchmark: () => void;
  /** The game follows the scene's route once, without measuring. */
  onDrive: () => void;
  /** The camera flies the scene's stops once, without measuring. */
  onFly: () => void;
  /** Export this scene to a file someone else can import. */
  onExport: () => void;
  onDelete: () => void;
  onStartRename: () => void;
  onCommitRename: (newName: string) => void;
  onCancelRename: () => void;
  onRenameDraft: (value: string) => void;
}): ReactElement {
  const needsKerosene = (m: string) =>
    pluginNamed(m) === 'plugin-kerosene' && (keroseneInstalled !== true || scene.vehicle_needs_kerosene);
  // Kerosene once, however many ways the scene asks for it. Others only VIceBench
  // can install get a button too; the rest is said in the line under the name.
  const missing = scene.requires_mods.filter(m => needsKerosene(m) || ['plugin-natives', 'plugin-control'].includes(pluginNamed(m) ?? ''));
  const others = scene.requires_mods.filter(m => pluginNamed(m) === null);

  const more: MenuItem[] = [
    ...(scene.cam_waypoint_count > 0 ? [{ label: 'Try it in the game', onClick: onFly }] : []),
    ...(scene.waypoint_count > 0
      ? [{ label: scene.on_foot ? 'Walk the route' : 'Drive the route', onClick: onDrive }]
      : []),
    { label: 'Rename', onClick: onStartRename },
    { label: 'Share as a file…', onClick: onExport },
    { label: 'Delete…', onClick: onDelete, danger: true },
  ];

  return (
    <div className="scene-item">
      <div>
        <div className="name">
          {renaming ? (
            <input
              type="text"
              value={renameDraft}
              autoFocus
              disabled={busy}
              aria-label="Scene name"
              onChange={(e) => onRenameDraft(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') onCommitRename(renameDraft);
                else if (e.key === 'Escape') onCancelRename();
              }}
              onBlur={() => onCommitRename(renameDraft)}
              style={{ minWidth: 0, width: 230, padding: '4px 9px' }}
            />
          ) : (
            scene.name
          )}
        </div>
        <div className="meta">
          {sceneLine(scene)}
          {others.length > 0 && <>. Uses {others.join(', ')}</>}
          {layerName !== null && !needsSetup && <>. Runs on {layerName}</>}
          {scene.creator_settings !== null && (
            <>
              .{' '}
              <Tooltip content="Whoever made this scene saved their graphics settings with it. A run uses those, relaunching the game if it has to, and puts yours back afterwards.">
                <span className="hint">Uses its maker’s settings</span>
              </Tooltip>
            </>
          )}
          {scene.needs_heights && (
            <>
              .{' '}
              <Tooltip content="This flight was planned on the map, which has no heights. The first time it's flown, the game visits every stop to measure the ground, so allow a few minutes. It only happens once.">
                <span className="hint">Slower the first time</span>
              </Tooltip>
            </>
          )}
        </div>
      </div>
      {missing.map((m, i) => (
        <PluginLink key={`${i}:${m}`} plugin={pluginNamed(m) ?? 'plugin-kerosene'} pill>
          Requires {m} · Install
        </PluginLink>
      ))}
      {scene.vehicle_needs_kerosene && !missing.some(needsKerosene) && (
        <PluginLink plugin="plugin-kerosene" pill>
          Vehicle needs Kerosene · Install
        </PluginLink>
      )}
      {needsSetup && layerName !== null && (
        <Tooltip content={`This scene runs on ${layerName}, and VIceBench doesn't know where that is yet.`}>
          <button type="button" className="pill warn pill-link" onClick={onSetup}>
            Set up {layerName}
          </button>
        </Tooltip>
      )}
      <button
        type="button"
        className="btn go"
        disabled={busy || !canBenchmark || needsSetup}
        aria-label={`Benchmark ${scene.name}`}
        onClick={onBenchmark}
      >
        Benchmark
      </button>
      <Menu label={`More for ${scene.name}`} items={more} disabled={busy} className="btn round">
        <MoreIcon />
      </Menu>
    </div>
  );
}
