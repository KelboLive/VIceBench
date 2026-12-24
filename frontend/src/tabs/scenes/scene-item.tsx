/**
 * One saved-scene row: name (+ inline rename editor), metadata pills,
 * duration badge and the Select/Rename/Delete
 * buttons. Split out of `Scenes.tsx` so the tab file owns the rename state and
 * the row owns its own layout; pure presentational, every action arrives as a
 * callback prop.
 */
import type { ReactElement } from 'react';
import type { SceneRow } from '../../lib/api';
import { fmtClock, fmtRecordedDate } from '../../lib/format';
import { Pill } from '../../components/Pill';
import { PluginLink } from '../../components/PluginLink';
import { pluginNamed } from '../../lib/plugins';
import { Tooltip } from '../../components/Tooltip';
import { sceneKind } from './helpers';
import { WaypointPathDiagram } from './waypoint-path-diagram';
import type { WaypointPoint } from './waypoint-path-diagram';

export function SceneItem({
  scene,
  selected,
  busy,
  renaming,
  renameDraft,
  layerName,
  needsSetup,
  keroseneInstalled,
  onSetup,
  onSelect,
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
  selected: boolean;
  busy: boolean;
  /** This row's name is being edited inline. */
  renaming: boolean;
  /** The inline editor's current draft text. */
  renameDraft: string;
  /** Display name of the layer this scene runs on (what Start pins to), or
   * null when the scene carries no layer signal. */
  layerName: string | null;
  /** The scene's layer isn't the one in effect and its folder isn't set up —
   * Start would be refused, so offer the jump to App settings → Paths. */
  needsSetup: boolean;
  /** `null` while that isn't known. */
  keroseneInstalled: boolean | null;
  /** Jump to App settings (the layer's folder is set there). */
  onSetup: () => void;
  onSelect: () => void;
  /** Drive this scene's scouted waypoints in closed loop (only offered when the
   * scene carries waypoints). */
  onDrive: () => void;
  /** Fly this scene's camera waypoints in open loop (only offered when the
   * scene carries camera waypoints — a freecam flythrough). */
  onFly: () => void;
  /** Export this scene to a file someone else can import. */
  onExport: () => void;
  onDelete: () => void;
  onStartRename: () => void;
  onCommitRename: (newName: string) => void;
  onCancelRename: () => void;
  onRenameDraft: (value: string) => void;
}): ReactElement {
  const recorded = fmtRecordedDate(scene.recorded_at);
  return (
    <div className={selected ? 'scene-item selected' : 'scene-item'}>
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
            <>
              {scene.name}
              {scene.category !== '' && (
                <span className="ml-8">
                  <Pill>{scene.category}</Pill>
                </span>
              )}
            </>
          )}
        </div>
        <div className="meta">
          {sceneKind(scene)}
          {recorded !== null && <> · {scene.event_count > 0 ? 'recorded' : 'made'} {recorded}</>}
        </div>
        {(scene.starting_checkpoint !== '' ||
          scene.requires_mods.length > 0 ||
          layerName !== null ||
          scene.waypoint_count > 0 ||
          scene.cam_waypoint_count > 0 ||
          scene.vehicle_needs_kerosene) && (
          <div className="row" style={{ marginTop: 6, gap: 6 }}>
            {scene.starting_checkpoint !== '' && (
              <Pill tone="accent">Starts at: {scene.starting_checkpoint}</Pill>
            )}
            {scene.requires_mods.map((m, i) => {
              const plugin = pluginNamed(m);
              const missing = plugin !== 'plugin-kerosene' || keroseneInstalled !== true || scene.vehicle_needs_kerosene;
              // Nothing to do about one that's there.
              if (plugin === null || !missing) return <Pill key={`${i}:${m}`}>Uses {m}</Pill>;
              return (
                <PluginLink key={`${i}:${m}`} plugin={plugin} pill>
                  Requires {m} · Install
                </PluginLink>
              );
            })}
            {scene.vehicle_needs_kerosene && !scene.requires_mods.some(m => pluginNamed(m) === 'plugin-kerosene') && (
              <PluginLink plugin="plugin-kerosene" pill>
                Vehicle needs Kerosene · Install
              </PluginLink>
            )}
            {layerName !== null &&
              (needsSetup ? (
                <Tooltip
                  content={`This scene runs on ${layerName}, which isn't set up here — open App settings → Paths to point VIceBench at your ${layerName} folder.`}
                >
                  <button type="button" className="btn small ghost" onClick={onSetup}>
                    Set up {layerName}
                  </button>
                </Tooltip>
              ) : (
                <Tooltip content={`Start launches this scene on ${layerName} — the layer it was recorded on.`}>
                  <Pill tone="accent">Runs on {layerName}</Pill>
                </Tooltip>
              ))}
            {scene.creator_settings !== null && (
              <Tooltip content="Whoever made this scene saved their graphics settings with it. A run uses those, relaunching the game if it has to, and puts yours back afterwards.">
                <Pill tone="accent">Creator settings</Pill>
              </Tooltip>
            )}
            {scene.waypoint_count > 0 && (
              <Tooltip
                content={
                  scene.event_count > 0
                    ? `The path was followed while you recorded (${scene.waypoint_count} points). A benchmark replays your own keys; Drive route has the game drive it instead.`
                    : scene.on_foot
                      ? `A route of ${scene.waypoint_count} points. The game walks you along it, in a benchmark too.`
                      : `A route of ${scene.waypoint_count} points. The game drives it, in a benchmark too.`
                }
              >
                <Pill tone="accent">{scene.on_foot ? 'Walking route' : 'Drivable route'}</Pill>
              </Tooltip>
            )}
            {scene.needs_heights && (
              <Tooltip content="This flight was planned on the map, which has no heights. The first time it's flown, the game visits every stop to measure the ground, so allow a few minutes. It only happens once.">
                <Pill tone="warn">Ground not measured yet</Pill>
              </Tooltip>
            )}
            {scene.cam_waypoint_count > 0 && (
              <Tooltip
                content="The camera glides from stop to stop while the world carries on as normal, in a benchmark and when you press Fly."
              >
                <Pill tone="accent">Camera route · {scene.cam_waypoint_count} stops</Pill>
              </Tooltip>
            )}
          </div>
        )}
        {scene.waypoint_count > 0 && (
          <div className="mt-6">
            <WaypointPathDiagram
              points={scene.waypoints.map(
                (wp): WaypointPoint => ({ x: wp.x, y: wp.y, z: wp.z, direction: wp.heading_deg }),
              )}
              highlightIndex={null}
              ariaLabel="The route from above"
            />
          </div>
        )}
      </div>
      <span className="spacer" />
      <span className="dur-badge">{fmtClock(scene.duration_s)}</span>
      {selected && <span className="chip">Selected</span>}
      {!selected && (
        <button type="button" className="btn small ghost" disabled={busy} onClick={onSelect}>
          Select
        </button>
      )}
      {scene.waypoint_count > 0 && (
        <Tooltip
          content={
            scene.on_foot
              ? 'The game walks you along this route. Stop, or any movement key, ends it.'
              : scene.scene_state?.from_map
                ? 'Puts you in the scene\'s car at the start, and the game drives the route. Stop, or any driving key, ends it.'
                : "The game drives the car you're in along this route. Stop, or any driving key, ends it."
          }
        >
          <button type="button" className="btn small ghost" disabled={busy} onClick={onDrive}>
            {scene.on_foot ? 'Walk route' : 'Drive route'}
          </button>
        </Tooltip>
      )}
      {scene.cam_waypoint_count > 0 && (
        <Tooltip content="Fly the camera along this route once. Stop ends it, and so does F10 in the game.">
          <button type="button" className="btn small ghost" disabled={busy} onClick={onFly}>
            Fly
          </button>
        </Tooltip>
      )}
      <Tooltip content="Save this scene to a file you can share — the recipient imports it with Import Scene….">
        <button type="button" className="btn small ghost quiet" disabled={busy} onClick={onExport}>
          Export
        </button>
      </Tooltip>
      <button
        type="button"
        className={selected ? 'btn small ghost' : 'btn small ghost quiet'}
        disabled={busy || renaming}
        onClick={onStartRename}
      >
        Rename
      </button>
      <button
        type="button"
        className="btn small ghost quiet danger-quiet"
        disabled={busy}
        onClick={onDelete}
      >
        Delete
      </button>
    </div>
  );
}