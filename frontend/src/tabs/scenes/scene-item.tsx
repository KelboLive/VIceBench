/**
 * One saved-scene row: name (+ inline rename editor), metadata pills, the
 * placeholder density strip, duration badge and the Select/Rename/Delete
 * buttons. Split out of `Scenes.tsx` so the tab file owns the rename state and
 * the row owns its own layout; pure presentational, every action arrives as a
 * callback prop.
 */
import { useMemo, type ReactElement } from 'react';
import type { SceneRow } from '../../lib/api';
import { fmtClock, fmtRecordedDate } from '../../lib/format';
import { Pill } from '../../components/Pill';
import { densBars } from './helpers';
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
  // The strip is a pure deterministic function of the scene name, so memoize
  // it: a row re-renders on every selection/busy/rename-draft change, and the
  // 26-bar hash loop is wasted work each time. Keyed on the name, which is the
  // only input.
  const bars = useMemo(() => densBars(scene.name), [scene.name]);
  const peak = Math.max(...bars);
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
          {scene.event_count} events
          {recorded !== null && <> · recorded {recorded}</>}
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
            {scene.requires_mods.map((m, i) => (
              <Pill key={`${i}:${m}`} tone="warn">Requires {m}</Pill>
            ))}
            {scene.vehicle_needs_kerosene && (
              <Pill
                tone="bad"
                title="This scene spawns a vehicle, but no Kerosene addon folder is configured — the vehicle step will fail until you set one in App settings → Paths (or install Kerosene). The rest of the scene still runs."
              >
                Vehicle needs Kerosene
              </Pill>
            )}
            {layerName !== null &&
              (needsSetup ? (
                <button
                  type="button"
                  className="btn small ghost"
                  title={`This scene runs on ${layerName}, which isn't set up here — open App settings → Paths to point ViceBench at your ${layerName} folder.`}
                  onClick={onSetup}
                >
                  Set up {layerName}
                </button>
              ) : (
                <Pill
                  tone="accent"
                  title={`Start launches this scene on ${layerName} — the layer it was recorded on.`}
                >
                  Runs on {layerName}
                </Pill>
              ))}
            {scene.creator_settings !== null && (
              <Pill
                tone="accent"
                title="This scene carries the creator's graphical settings — running it applies them for that run only, then your own settings are restored."
              >
                Creator settings
              </Pill>
            )}
            {scene.waypoint_count > 0 && (
              <Pill
                tone="accent"
                title={`${scene.waypoint_count} world-space positions were sampled along this route, so it can be driven as well as previewed. Replay still uses the timed input; the waypoints describe the path it traced.`}
              >
                Drivable route · {scene.waypoint_count} waypoints
              </Pill>
            )}
            {scene.cam_waypoint_count > 0 && (
              <Pill
                tone="accent"
                title={`${scene.cam_waypoint_count} camera stops were captured for this freecam flythrough — on Fly the camera glides smoothly between them in order, with the game world running normally.`}
              >
                Freecam · {scene.cam_waypoint_count} waypoints
              </Pill>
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
              ariaLabel={`Top-down path of ${scene.waypoints.length} route waypoint${
                scene.waypoints.length === 1 ? '' : 's'
              }`}
            />
          </div>
        )}
      </div>
      <span className="spacer" />
      <div className="dens" title={`event density over ${fmtClock(scene.duration_s)}`}>
        {bars.map((b, i) => (
          <i key={i} className={b === peak ? 'peak' : undefined} style={{ height: `${b}%` }} />
        ))}
      </div>
      <span className="dur-badge">{fmtClock(scene.duration_s)}</span>
      {selected && <span className="chip">Selected</span>}
      {!selected && (
        <button type="button" className="btn small ghost" disabled={busy} onClick={onSelect}>
          Select
        </button>
      )}
      {scene.waypoint_count > 0 && (
        <button
          type="button"
          className="btn small ghost"
          disabled={busy}
          title="Steer this scene's route waypoints in closed loop using the companion plugin's position feedback — traverses the route without replaying timed input. Stop ends the drive."
          onClick={onDrive}
        >
          Drive route
        </button>
      )}
      {scene.cam_waypoint_count > 0 && (
        <button
          type="button"
          className="btn small ghost"
          disabled={busy}
          title="Flies the camera through this scene's captured waypoints, in order, with the game world running normally. Stop ends the flythrough."
          onClick={onFly}
        >
          Fly
        </button>
      )}
      <button
        type="button"
        className="btn small ghost quiet"
        disabled={busy}
        title="Save this scene to a file you can share — the recipient imports it with Import Scene…."
        onClick={onExport}
      >
        Export
      </button>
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