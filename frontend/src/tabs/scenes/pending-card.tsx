/**
 * The "Pending scene" card: a freshly recorded scene that isn't saved yet.
 * Name/category/checkpoint/requires drafts (which ride along with the bundled
 * Save), the surfaced "Starting state" row (capture buttons + what got
 * captured), the collapsible "Advanced setup" group holding Requires and the
 * detailed scene-state editing (vehicle/weapon name resolution, weather
 * toggles), and the Save/Discard/Preview action row. Split out of `Scenes.tsx`
 * so the tab file owns the draft state and the card owns its own layout; pure
 * presentational, every action arrives as a callback prop.
 *
 * The drafts are bundled into two cohesive prop groups — `saveDrafts` (the
 * four text fields the bundled Save carries) and `stateDrafts` (the
 * scene-state fields that commit individually on blur/change) — so the card
 * gets one prop per group instead of a dozen flat ones.
 */
import { useEffect, useRef, useState } from 'react';
import type { DragEvent, ReactElement } from 'react';
import type { PendingSummary, SceneState } from '../../lib/api';
import { fmtClock } from '../../lib/format';
import { FOCUS_CARDS, FOCUS_ROWS } from '../../lib/focus';
import { Pill } from '../../components/Pill';
import { SettingsLink } from '../../components/SettingsLink';
import { Disclosure } from '../../components/Disclosure';
import { Tooltip } from '../../components/Tooltip';
import {
  appendRequires,
  pendingSceneNeedsKerosene,
  requiresMentions,
  vehicleKeyHex,
  wantedLevelStars,
} from './helpers';
import { WaypointPathDiagram } from './waypoint-path-diagram';
import type { WaypointPoint } from './waypoint-path-diagram';
import { CatalogBrowseIcon, DragHandleIcon } from './icons';

/** Wraps `el` in a `Tooltip` only when `content` is set — same conditional
 *  pattern as `StatTile`, so a disabled button with nothing to explain gets
 *  no tooltip wiring at all. */
function withTooltip(content: string | undefined, el: ReactElement): ReactElement {
  return content !== undefined ? <Tooltip content={content}>{el}</Tooltip> : el;
}

/** The four text drafts the bundled Save carries in one call. */
interface SaveDrafts {
  name: string;
  onName: (value: string) => void;
  category: string;
  onCategory: (value: string) => void;
  checkpoint: string;
  onCheckpoint: (value: string) => void;
  requires: string;
  onRequires: (value: string) => void;
  /** Per-scene camera ease override, as typed text (empty = "use the app
   * default"). Only meaningful for a freecam flythrough — a drive-recorded
   * scene has no camera easing to tune. */
  easeOverride: string;
  onEaseOverride: (value: string) => void;
}

/** The scene-state field drafts + their per-field commit / resolve callbacks. */
interface StateDrafts {
  weather: string;
  onWeather: (value: string) => void;
  frozen: boolean;
  onFrozen: (value: boolean) => void;
  wanted: boolean;
  onWanted: (value: boolean) => void;
  god: boolean;
  onGod: (value: boolean) => void;
  vehicleName: string;
  onVehicleName: (value: string) => void;
  weaponName: string;
  onWeaponName: (value: string) => void;
  /** Merge a field patch into the captured scene state and send it. */
  onCommit: (patch: Partial<SceneState>) => void;
  onResolveVehicle: () => void;
  onResolveWeapon: () => void;
}

/**
 * One camera stop's own leg-duration field (seconds) — the "App list" half
 * of the per-leg authored duration feature, the in-game nudge hotkeys (which
 * only ever target the LAST stop) being the other half. Every stop after the
 * first gets one of these now that `PendingSummary.cam_waypoints` carries
 * each row's own `leg_ms`, not just the last one's.
 *
 * Commit-on-blur/Enter, same pattern as `appsettings/rows.tsx`'s `NumberRow`:
 * the raw text lives in local state so typing isn't clamped mid-keystroke,
 * and an empty/invalid draft reverts to the last committed value instead of
 * firing a command.
 */
function LegDurationField(props: {
  legMs: number;
  minMs: number;
  maxMs: number;
  busy: boolean;
  onCommit: (legMs: number) => void;
}): ReactElement {
  const seconds = props.legMs / 1000;
  const [draft, setDraft] = useState(() => seconds.toFixed(1));
  const editing = useRef(false);

  useEffect(() => {
    if (!editing.current) setDraft(seconds.toFixed(1));
    // Only re-sync from the committed value — recomputing `seconds` every
    // render would re-run this on every keystroke of an unrelated field.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [props.legMs]);

  const commit = () => {
    editing.current = false;
    const text = draft.trim();
    if (text === '') {
      setDraft(seconds.toFixed(1));
      return;
    }
    const n = Number(text);
    if (!Number.isFinite(n)) {
      setDraft(seconds.toFixed(1));
      return;
    }
    const clampedMs = Math.min(props.maxMs, Math.max(props.minMs, Math.round(n * 1000)));
    setDraft((clampedMs / 1000).toFixed(1));
    if (clampedMs !== props.legMs) props.onCommit(clampedMs);
  };

  return (
    <span className="row" style={{ gap: 4, alignItems: 'center' }}>
      <input
        type="number"
        value={draft}
        min={props.minMs / 1000}
        max={props.maxMs / 1000}
        step={0.1}
        disabled={props.busy}
        aria-label="Travel time to reach this stop, in seconds"
        style={{ width: 64 }}
        onChange={e => {
          editing.current = true;
          setDraft(e.target.value);
        }}
        onBlur={commit}
        onKeyDown={e => {
          if (e.key === 'Enter') commit();
        }}
      />
      <span className="meta-fine">s</span>
    </span>
  );
}

/**
 * One camera stop's inline display-name field — click-to-edit text that
 * defaults to showing "Stop N" (via its placeholder) when unset. Same
 * commit-on-blur/Enter, local-draft-while-typing pattern as
 * `LegDurationField` above, so a keystroke never fires a command and a
 * remote update (the next telemetry batch) never clobbers mid-edit text.
 */
function CamWaypointLabelField(props: {
  index: number;
  label: string | null;
  busy: boolean;
  onCommit: (index: number, label: string) => void;
}): ReactElement {
  const [draft, setDraft] = useState(props.label ?? '');
  const editing = useRef(false);

  useEffect(() => {
    if (!editing.current) setDraft(props.label ?? '');
  }, [props.label]);

  const commit = () => {
    editing.current = false;
    if (draft !== (props.label ?? '')) props.onCommit(props.index, draft);
  };

  return (
    <input
      type="text"
      value={draft}
      placeholder={`Stop ${props.index + 1}`}
      aria-label={`Label for stop ${props.index + 1}`}
      disabled={props.busy}
      style={{ width: 110, minWidth: 0 }}
      onChange={e => {
        editing.current = true;
        setDraft(e.target.value);
      }}
      onBlur={commit}
      onKeyDown={e => {
        if (e.key === 'Enter') commit();
      }}
    />
  );
}

export function PendingCard(props: {
  pending: PendingSummary;
  busy: boolean;
  /** ViceBenchNatives plugin dir is set — position/weapon capture enabled. */
  hasVicehook: boolean;
  /** Kerosene addon dir is set — vehicle capture enabled. */
  hasKerosene: boolean;
  /** A scene-preview playback is currently running. */
  playing: boolean;
  /** The captured starting state, or null when nothing is captured yet. */
  sceneState: SceneState | null;
  advancedOpen: boolean;
  onToggleAdvanced: () => void;
  saveDrafts: SaveDrafts;
  stateDrafts: StateDrafts;
  onCaptureAll: () => void;
  onCapturePosition: () => void;
  onCaptureWeapon: () => void;
  onCaptureWantedLevel: () => void;
  onCaptureVehicle: () => void;
  onClearState: () => void;
  onSave: () => void;
  onDiscard: () => void;
  onPreview: () => void;
  onStopPreview: () => void;
  /** A freecam flythrough is being authored (`pending.category === 'Freecam'`)
   * — swaps the usual capture/record affordances for the camera-waypoint
   * button and hotkey line. */
  isFreecam: boolean;
  onAddCamWaypoint: () => void;
  camWaypointHotkeys: string[];
  /** The global hotkey that undoes the most recently added waypoint — same
   * no-confirm, no-alt-tab reasoning as the add hotkey above. Shown as a
   * second hotkey line, not a button: it has no manual-click equivalent of
   * its own — the Remove button below targets a chosen stop instead. */
  undoCamWaypointHotkeys: string[];
  onRemoveCamWaypoint: (index: number) => void;
  /** Batch-removes several stops at once (the "Remove selected" action) —
   * one confirm dialog for however many are selected, same no-undo rule as
   * the single-stop remove above. */
  onRemoveCamWaypoints: (indices: number[]) => void;
  onMoveCamWaypointUp: (index: number) => void;
  onMoveCamWaypointDown: (index: number) => void;
  /** Drag-and-drop reorder result: `newOrder[i]` is the original index of
   * the stop that ends up at position `i` — exactly what a drop handler
   * already knows. Alongside, not replacing, the move-up/down buttons above
   * (keyboard/accessibility still works without dragging). */
  onReorderCamWaypoints: (newOrder: number[]) => void;
  /** Sets (empty string clears) one stop's inline display label. */
  onSetCamWaypointLabel: (index: number, label: string) => void;
  /** Jumps the Freecam camera straight to one already-authored stop, so a
   * stop can be checked or redone without re-flying there. */
  onJumpCamWaypointTo: (index: number) => void;
  minLegMs: number;
  maxLegMs: number;
  /** Sets one stop's own leg duration (the gap from the previous stop). */
  onSetCamWaypointLeg: (index: number, legMs: number) => void;
  /** The two in-game nudge hotkeys for the last stop's leg — shown as a third
   * hotkey line, same shape as camWaypointHotkeys/undoCamWaypointHotkeys above. */
  legIncreaseHotkeys: string[];
  legDecreaseHotkeys: string[];
  /** The app-wide ease default, shown as the field's placeholder so leaving
   * it blank reads honestly as "use this" rather than as an unset number. */
  appDefaultEase: number;
  /** Opens the vehicle/weapon catalog picker — a searchable browse list over
   * the verified catalog, next to the typed-name field it supplements (not
   * replaces: the field still accepts a hand-typed name + Resolve). */
  onBrowseVehicles: () => void;
  onBrowseWeapons: () => void;
  /** Opens the location catalog picker (see `location-picker.tsx`) — picking
   * a row stamps its (x, y) onto the captured scene state, same as Capture
   * Position but without needing to stand there first. */
  onBrowseLocations: () => void;
  /** The picked catalog location's own display label ("Region · Name"),
   * resolved from `sceneState.location_catalog_id` by the tab (which holds
   * the fetched catalog) — `null` when the position wasn't picked from the
   * catalog (captured in-game, or never set). */
  pickedLocationLabel: string | null;
}): ReactElement {
  const { pending, busy, hasVicehook, hasKerosene, playing, sceneState } = props;
  const { saveDrafts: sd, stateDrafts: st } = props;

  // Multi-select state for batch remove — local to the card, not lifted to
  // the tab: it's pure list-UI state, reset whenever the stop list itself
  // changes shape (add/remove/reorder) so a stale selection can't point at
  // the wrong row after the list shifts under it.
  const [selected, setSelected] = useState<Set<number>>(() => new Set());
  const camWaypoints = pending.cam_waypoints;
  const prevCount = useRef(camWaypoints.length);
  // Which stop the path diagram highlights: whichever one the user is
  // actually pointing at or editing, not always the last stop (the diagram
  // used to hardcode `camWaypoints.length - 1`, which kept highlighting the
  // final stop even while touching an earlier one). Hover wins over focus —
  // it lets a pointing user preview any stop while another stop's duration
  // or label field still has keyboard focus — and both fall back to `null`
  // so the diagram shows the whole path with no highlight once you move
  // away, rather than defaulting back to "last stop".
  const [hoveredWaypointIndex, setHoveredWaypointIndex] = useState<number | null>(null);
  const [focusedWaypointIndex, setFocusedWaypointIndex] = useState<number | null>(null);
  const highlightedWaypointIndex = hoveredWaypointIndex ?? focusedWaypointIndex;
  useEffect(() => {
    if (prevCount.current !== camWaypoints.length) {
      setSelected(new Set());
      setHoveredWaypointIndex(null);
      setFocusedWaypointIndex(null);
      prevCount.current = camWaypoints.length;
    }
  }, [camWaypoints.length]);

  const toggleSelected = (index: number) => {
    setSelected(prev => {
      const next = new Set(prev);
      if (next.has(index)) next.delete(index);
      else next.add(index);
      return next;
    });
  };

  // Native HTML5 drag-and-drop reorder — kept dependency-free (see this
  // feature's PR notes): the move-up/down buttons stay for keyboard and
  // accessibility use, this is purely an additional, faster path.
  const [dragIndex, setDragIndex] = useState<number | null>(null);
  const [dragOverIndex, setDragOverIndex] = useState<number | null>(null);
  const onRowDragStart = (index: number) => (e: DragEvent<HTMLDivElement>) => {
    setDragIndex(index);
    e.dataTransfer.effectAllowed = 'move';
  };
  const onRowDragOver = (index: number) => (e: DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    if (dragIndex !== null && dragIndex !== index) setDragOverIndex(index);
  };
  const onRowDrop = (index: number) => (e: DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    const from = dragIndex;
    setDragIndex(null);
    setDragOverIndex(null);
    if (from === null || from === index) return;
    const order = camWaypoints.map((_, i) => i);
    const [moved] = order.splice(from, 1);
    order.splice(index, 0, moved);
    props.onReorderCamWaypoints(order);
  };
  const onRowDragEnd = () => {
    setDragIndex(null);
    setDragOverIndex(null);
  };

  return (
    <div className="card">
      <div className="row">
        <h3 className="m-0">Pending scene</h3>
        {props.isFreecam && (
          <span className="ml-8">
            <Tooltip content="This scene was started with Start Freecam Scene — fly or walk to a spot, then add a camera waypoint. On playback the camera glides smoothly between them in order.">
              <Pill tone="accent">Freecam · {pending.cam_waypoint_count} waypoints</Pill>
            </Tooltip>
          </span>
        )}
        {!props.isFreecam && pending.waypoint_count > 0 && (
          <span className="ml-8">
            <Tooltip
              content={`${pending.waypoint_count} world-space positions were sampled along this route while you recorded, so it can be driven as well as previewed. Replay still uses the timed input; the waypoints describe the path it traced.`}
            >
              <Pill tone="accent">Drivable route · {pending.waypoint_count} waypoints</Pill>
            </Tooltip>
          </span>
        )}
        {!props.isFreecam && pending.waypoint_count === 0 && (
          <span className="ml-8">
            <Tooltip content="No route positions were sampled while recording, so there's nothing to drive — this scene can only be previewed.">
              <Pill>Walkthrough only</Pill>
            </Tooltip>
          </span>
        )}
        <span className="spacer" />
        <span className="meta-fine">
          {pending.event_count} events · {fmtClock(pending.duration_s)}
          {pending.category !== '' ? ` · ${pending.category}` : ''}
        </span>
      </div>

      {!props.isFreecam && pending.waypoint_count > 0 && (
        <div className="mt-10">
          <WaypointPathDiagram
            points={pending.waypoints.map(
              (wp): WaypointPoint => ({ x: wp.x, y: wp.y, z: wp.z, direction: wp.heading_deg }),
            )}
            highlightIndex={null}
            ariaLabel={`Top-down path of ${pending.waypoints.length} route waypoint${
              pending.waypoints.length === 1 ? '' : 's'
            }`}
          />
        </div>
      )}

      <div className="row mt-12">
        <label className="field">
          Scene name
          <input
            type="text"
            value={sd.name}
            onChange={e => sd.onName(e.target.value)}
            placeholder="e.g. Downtown Cruise"
            disabled={busy}
          />
        </label>
      </div>

      <div className="row mt-10">
        <label className="field">
          Category (optional)
          <input
            type="text"
            value={sd.category}
            onChange={e => sd.onCategory(e.target.value)}
            placeholder="e.g. Driving, Mayhem, Crowd"
            disabled={busy}
          />
        </label>
      </div>

      {/* Surfaced out of the collapsed "Advanced setup" group: the
          checkpoint is the one field that decides whether a later run
          matches, so it shouldn't hide behind a disclosure. */}
      <Tooltip
        content={
          'What has to be true right before you press Start, so a later run — yours or someone else\'s — matches. A short recipe for anything "Starting state" below doesn\'t capture.'
        }
      >
        <label className="field mt-10">
          Starting checkpoint
          <input
            type="text"
            value={sd.checkpoint}
            onChange={e => sd.onCheckpoint(e.target.value)}
            placeholder="e.g. Kerosene bookmark: Highway Loop Start"
            disabled={busy}
            style={{ width: '100%', minWidth: 0 }}
          />
        </label>
      </Tooltip>

      {props.isFreecam && (
        <div className="row mt-12" style={{ gap: 8 }}>
          <Tooltip
            content={
              hasVicehook
                ? 'Fly or walk to where the camera should stop next, then click this — the exact order you add them in is the order it flies on playback.'
                : 'Needs the ViceBenchNatives plugin dir — set it in App settings → Paths.'
            }
          >
            <button
              type="button"
              className="btn primary"
              disabled={busy || !hasVicehook}
              onClick={props.onAddCamWaypoint}
            >
              + Add camera waypoint
            </button>
          </Tooltip>
          {props.camWaypointHotkeys.length > 0 && (
            <div className="hotkey-line m-0">
              <span>Hotkey</span>
              {props.camWaypointHotkeys.map((k, i) => (
                <span key={`${i}:${k}`} style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                  {i > 0 && <span>+</span>}
                  <kbd>{k}</kbd>
                </span>
              ))}
              <span>adds one from anywhere — no need to switch back to this window.</span>
            </div>
          )}
          {props.undoCamWaypointHotkeys.length > 0 && pending.cam_waypoint_count > 0 && (
            <div className="hotkey-line m-0">
              <span>Undo</span>
              {props.undoCamWaypointHotkeys.map((k, i) => (
                <span key={`${i}:${k}`} style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                  {i > 0 && <span>+</span>}
                  <kbd>{k}</kbd>
                </span>
              ))}
              <span>removes the last stop you added — no undo for the undo, so use it right away.</span>
            </div>
          )}
          {(props.legIncreaseHotkeys.length > 0 || props.legDecreaseHotkeys.length > 0) &&
            pending.cam_waypoint_count > 1 && (
              <div className="hotkey-line m-0">
                <span>Pacing</span>
                {props.legIncreaseHotkeys.length > 0 && (
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                    {props.legIncreaseHotkeys.map((k, i) => (
                      <span key={`inc:${i}:${k}`} style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                        {i > 0 && <span>+</span>}
                        <kbd>{k}</kbd>
                      </span>
                    ))}
                  </span>
                )}
                <span>lengthens the last leg</span>
                {props.legDecreaseHotkeys.length > 0 && (
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                    {props.legDecreaseHotkeys.map((k, i) => (
                      <span key={`dec:${i}:${k}`} style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                        {i > 0 && <span>+</span>}
                        <kbd>{k}</kbd>
                      </span>
                    ))}
                  </span>
                )}
                <span>shortens it — from anywhere, no need to switch back to this window.</span>
              </div>
            )}
        </div>
      )}

      {props.isFreecam && camWaypoints.length > 0 && (
        <div className="mt-8">
          <div className="row" style={{ gap: 8, justifyContent: 'space-between' }}>
            <span className="meta-fine">
              Drag a stop to reorder, or use the ↑/↓ buttons.
            </span>
            {selected.size > 0 && (
              <Tooltip content="Remove every selected stop — there's no undo">
                <button
                  type="button"
                  className="btn small ghost quiet danger-quiet"
                  disabled={busy}
                  onClick={() => {
                    props.onRemoveCamWaypoints([...selected]);
                    setSelected(new Set());
                  }}
                >
                  Remove selected ({selected.size})
                </button>
              </Tooltip>
            )}
          </div>
          <div className="mt-6" style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
            {camWaypoints.map((wp, i) => (
              <div
                key={i}
                className="row"
                onMouseEnter={() => setHoveredWaypointIndex(i)}
                onMouseLeave={() => setHoveredWaypointIndex(prev => (prev === i ? null : prev))}
                onFocus={() => setFocusedWaypointIndex(i)}
                onBlur={e => {
                  // React bubbles focus/blur from every descendant input up
                  // to this row div, so this fires once the row as a whole
                  // loses focus — not on every intra-row field hop (where
                  // `relatedTarget` is still inside `currentTarget`).
                  if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
                    setFocusedWaypointIndex(prev => (prev === i ? null : prev));
                  }
                }}
                style={{
                  gap: 8,
                  justifyContent: 'space-between',
                  padding: '4px 6px',
                  borderRadius: 6,
                  background: dragOverIndex === i ? 'rgba(255,255,255,0.06)' : undefined,
                  outline: dragOverIndex === i ? '1px dashed var(--accent)' : undefined,
                }}
              >
                <div className="row" style={{ gap: 6, alignItems: 'center', minWidth: 0 }}>
                  <Tooltip content="Drag to reorder this stop">
                    <span
                      className="waypoint-row-grip"
                      draggable={!busy}
                      onDragStart={onRowDragStart(i)}
                      onDragOver={onRowDragOver(i)}
                      onDrop={onRowDrop(i)}
                      onDragEnd={onRowDragEnd}
                      role="button"
                      tabIndex={-1}
                      aria-label={`Drag to reorder stop ${i + 1}`}
                      style={busy ? { cursor: 'default', opacity: 0.4 } : undefined}
                    >
                      <DragHandleIcon />
                    </span>
                  </Tooltip>
                  <input
                    type="checkbox"
                    aria-label={`Select stop ${i + 1}`}
                    checked={selected.has(i)}
                    disabled={busy}
                    onChange={() => toggleSelected(i)}
                  />
                  <span className="muted" style={{ fontSize: 13, flexShrink: 0 }}>
                    Stop {i + 1}
                  </span>
                  <CamWaypointLabelField
                    index={i}
                    label={wp.label}
                    busy={busy}
                    onCommit={props.onSetCamWaypointLabel}
                  />
                </div>
                <div className="row" style={{ gap: 8, alignItems: 'center' }}>
                  {i > 0 && (
                    <LegDurationField
                      legMs={wp.leg_ms ?? 3000}
                      minMs={props.minLegMs}
                      maxMs={props.maxLegMs}
                      busy={busy}
                      onCommit={legMs => props.onSetCamWaypointLeg(i, legMs)}
                    />
                  )}
                  <Tooltip
                    content={
                      hasVicehook
                        ? 'Jump the Freecam camera straight to this stop, without re-flying there'
                        : 'Needs the ViceBenchNatives plugin dir — set it in App settings → Paths.'
                    }
                  >
                    <button
                      type="button"
                      className="btn small ghost"
                      disabled={busy || !hasVicehook}
                      onClick={() => props.onJumpCamWaypointTo(i)}
                    >
                      Jump
                    </button>
                  </Tooltip>
                  <Tooltip content="Move this stop earlier in the flythrough's order">
                    <button
                      type="button"
                      className="btn small ghost"
                      disabled={busy || i === 0}
                      onClick={() => props.onMoveCamWaypointUp(i)}
                    >
                      ↑
                    </button>
                  </Tooltip>
                  <Tooltip content="Move this stop later in the flythrough's order">
                    <button
                      type="button"
                      className="btn small ghost"
                      disabled={busy || i === camWaypoints.length - 1}
                      onClick={() => props.onMoveCamWaypointDown(i)}
                    >
                      ↓
                    </button>
                  </Tooltip>
                  <span className="row-divider" />
                  <Tooltip content="Remove this stop — there's no undo">
                    <button
                      type="button"
                      className="btn small ghost quiet danger-quiet"
                      disabled={busy}
                      onClick={() => props.onRemoveCamWaypoint(i)}
                    >
                      Remove
                    </button>
                  </Tooltip>
                </div>
              </div>
            ))}
          </div>
          <div className="mt-10">
            <WaypointPathDiagram
              points={camWaypoints.map((wp): WaypointPoint => ({ x: wp.x, y: wp.y, z: wp.z, direction: wp.yaw }))}
              highlightIndex={highlightedWaypointIndex}
              ariaLabel={`Top-down path of ${camWaypoints.length} camera stop${camWaypoints.length === 1 ? '' : 's'}`}
            />
          </div>
        </div>
      )}

      {props.isFreecam && (
        <Tooltip content="How quickly the camera eases toward each waypoint on playback. Leave it blank to use the app-wide default (set in App settings); a value here applies to this scene alone.">
          <label className="field mt-10">
            Camera ease (optional, 0.02–0.6)
            <input
              type="number"
              value={sd.easeOverride}
              min={0.02}
              max={0.6}
              step={0.02}
              placeholder={`e.g. ${props.appDefaultEase.toFixed(2)} — the app default`}
              disabled={busy}
              onChange={e => sd.onEaseOverride(e.target.value)}
              style={{ maxWidth: 220 }}
            />
          </label>
        </Tooltip>
      )}

      {/* Surfaced out of the collapsed "Advanced setup" group: capturing the
          start state is the step people miss, so the capture buttons and a
          readout of what got captured stay visible without expanding anything.
          The detailed editing (vehicle/weapon names, weather) stays in Advanced. */}
      <div className="mt-12">
        <div className="muted group-sub">Starting state</div>
        <p className="desc" style={{ margin: '5px 0 0' }}>
          Capture what you just set up so this scene applies it automatically next
          run, instead of needing it redone by hand every time. The starting
          position is captured automatically while you record.
        </p>
      </div>

      <div className="row" style={{ marginTop: 8, gap: 8, flexWrap: 'wrap' }}>
        {withTooltip(
          hasVicehook && hasKerosene
            ? 'Capture position, weapon, vehicle, and wanted level in one click — stand where the scene should start, equip its weapon, spawn its vehicle, set its wanted level, then click this.'
            : undefined,
          <button
            type="button"
            className="btn primary small"
            disabled={busy || !hasVicehook || !hasKerosene}
            onClick={props.onCaptureAll}
          >
            Capture All
          </button>,
        )}
        <div className="capture-cluster">
          {withTooltip(
            hasVicehook ? 'Stand where this scene should start, then click this.' : undefined,
            <button
              type="button"
              className="btn small ghost"
              disabled={busy || !hasVicehook}
              onClick={props.onCapturePosition}
            >
              Capture Position
            </button>,
          )}
          <Tooltip content="Pick a named location from the bundled catalog instead of standing there — sets x/y only (see the picker's own note on height/heading).">
            <button
              type="button"
              className="btn small ghost icon-btn"
              disabled={busy}
              onClick={props.onBrowseLocations}
            >
              <CatalogBrowseIcon />
              Browse locations…
            </button>
          </Tooltip>
          {withTooltip(
            hasVicehook ? 'Equip the weapon this scene should start with, then click this.' : undefined,
            <button
              type="button"
              className="btn small ghost"
              disabled={busy || !hasVicehook}
              onClick={props.onCaptureWeapon}
            >
              Capture Weapon
            </button>,
          )}
          {withTooltip(
            hasVicehook
              ? 'Set the wanted level you want this scene to start with in-game, then click this.'
              : undefined,
            <button
              type="button"
              className="btn small ghost"
              disabled={busy || !hasVicehook}
              onClick={props.onCaptureWantedLevel}
            >
              Capture Wanted Level
            </button>,
          )}
          {withTooltip(
            hasKerosene
              ? "Open Kerosene's menu (F4 under VODKA, larp-more-better and LARPCity), spawn the vehicle this scene should start in with its Vehicle Spawner, then click this."
              : undefined,
            <button
              type="button"
              className="btn small ghost"
              disabled={busy || !hasKerosene}
              onClick={props.onCaptureVehicle}
            >
              Capture Vehicle
            </button>,
          )}
        </div>
        <Tooltip content="Clears everything captured here for this scene.">
          <button
            type="button"
            className="btn small ghost quiet danger-quiet"
            disabled={busy || sceneState === null}
            onClick={props.onClearState}
          >
            Clear
          </button>
        </Tooltip>
      </div>

      {/* Visible prompts replace the old tooltip-only hints: a disabled
          button with a hover-only reason is a dead end — the prompt sits
          next to the buttons and deep-links to the exact row to fill. */}
      {!hasVicehook && (
        <p className="meta-fine mt-8">
          Capture Position, Capture Weapon and Capture Wanted Level need the ViceBenchNatives plugin dir —{' '}
          <SettingsLink card={FOCUS_CARDS.paths} row={FOCUS_ROWS.natives}>
            set it in App settings
          </SettingsLink>
          .
        </p>
      )}
      {!hasKerosene && (
        <p className="meta-fine mt-8">
          Capture Vehicle needs a Kerosene addon dir —{' '}
          <SettingsLink card={FOCUS_CARDS.paths} row={FOCUS_ROWS.kerosene}>
            set it in App settings
          </SettingsLink>
          .
        </p>
      )}

      {sceneState !== null && (
        <div className="meta-fine" style={{ marginTop: 10, whiteSpace: 'pre-wrap' }}>
          {`x ${sceneState.x.toFixed(1)}  y ${sceneState.y.toFixed(1)}  z ${sceneState.z.toFixed(1)}  heading ${sceneState.heading.toFixed(3)}`}
          {props.pickedLocationLabel !== null && `  •  location ${props.pickedLocationLabel}`}
          {sceneState.captured_wanted_level !== null &&
            `  •  wanted ${wantedLevelStars(sceneState.captured_wanted_level)}`}
          {(sceneState.weapon_hash !== null || sceneState.weapon_name !== null) &&
            `  •  weapon ${
              sceneState.weapon_hash !== null
                ? `${sceneState.weapon_name !== null ? `${sceneState.weapon_name} ` : ''}0x${sceneState.weapon_hash.toString(16)}`
                : sceneState.weapon_name
            }`}
          {(sceneState.vehicle_model_key !== null || sceneState.vehicle_name !== null) &&
            `  •  vehicle ${
              sceneState.vehicle_model_key !== null
                ? `${sceneState.vehicle_name !== null ? `${sceneState.vehicle_name} ` : ''}${vehicleKeyHex(sceneState.vehicle_model_key)}`
                : sceneState.vehicle_name
            }`}
        </div>
      )}

      <Disclosure
        title="Advanced setup"
        collapsed={!props.advancedOpen}
        onToggle={props.onToggleAdvanced}
        variant="nested"
        className="mt-12"
      >
        <Tooltip content="Third-party tools a later run of this scene depends on. Comma-separated — shown to anyone who loads this scene.">
          <label className="field mt-10">
            Requires
            <input
              type="text"
              value={sd.requires}
              onChange={e => sd.onRequires(e.target.value)}
              placeholder="e.g. Kerosene"
              disabled={busy}
              style={{ width: '100%', minWidth: 0 }}
            />
          </label>
        </Tooltip>
        {pendingSceneNeedsKerosene(sceneState, hasKerosene) &&
          !requiresMentions(sd.requires, 'Kerosene') && (
            <div className="row" style={{ marginTop: 6, gap: 8, alignItems: 'center' }}>
              <span className="meta-fine">
                This scene's vehicle needs Kerosene to spawn — consider adding it to Requires.
              </span>
              <button
                type="button"
                className="btn small ghost"
                disabled={busy}
                onClick={() => sd.onRequires(appendRequires(sd.requires, 'Kerosene'))}
              >
                Add &quot;Kerosene&quot;
              </button>
            </div>
          )}

        {sceneState !== null && (
          <>
            <div className="row" style={{ marginTop: 10, gap: 8 }}>
              <label className="field">
                Vehicle name
                <input
                  type="text"
                  value={st.vehicleName}
                  onChange={e => st.onVehicleName(e.target.value)}
                  onKeyDown={e => {
                    if (e.key === 'Enter') st.onResolveVehicle();
                  }}
                  placeholder="e.g. tempesta — or Capture Vehicle"
                  disabled={busy}
                  style={{ minWidth: 180 }}
                />
              </label>
              <Tooltip content="Resolve the name to its model key via the vehicle catalog — only names with a verified key resolve; capture any other vehicle instead.">
                <button
                  type="button"
                  className="btn small ghost"
                  disabled={busy || st.vehicleName.trim() === ''}
                  onClick={st.onResolveVehicle}
                >
                  Resolve
                </button>
              </Tooltip>
              <Tooltip content="Browse the verified vehicle catalog — search and filter by category instead of typing a name blind.">
                <button
                  type="button"
                  className="btn small ghost icon-btn"
                  disabled={busy}
                  onClick={props.onBrowseVehicles}
                >
                  <CatalogBrowseIcon />
                  Browse…
                </button>
              </Tooltip>
            </div>
            <div className="row" style={{ marginTop: 10, gap: 8 }}>
              <label className="field">
                Weapon name
                <input
                  type="text"
                  value={st.weaponName}
                  onChange={e => st.onWeaponName(e.target.value)}
                  onKeyDown={e => {
                    if (e.key === 'Enter') st.onResolveWeapon();
                  }}
                  placeholder="e.g. Duke 1922 — or Capture Weapon"
                  disabled={busy}
                  style={{ minWidth: 180 }}
                />
              </label>
              <Tooltip content="Resolve the name to its item-catalog hash via the weapon catalog.">
                <button
                  type="button"
                  className="btn small ghost"
                  disabled={busy || st.weaponName.trim() === ''}
                  onClick={st.onResolveWeapon}
                >
                  Resolve
                </button>
              </Tooltip>
              <Tooltip content="Browse the verified weapon catalog — search and filter by category instead of typing a name blind.">
                <button
                  type="button"
                  className="btn small ghost icon-btn"
                  disabled={busy}
                  onClick={props.onBrowseWeapons}
                >
                  <CatalogBrowseIcon />
                  Browse…
                </button>
              </Tooltip>
            </div>
            <div className="row" style={{ marginTop: 10, gap: 12 }}>
              <label className="field">
                Weather id
                <input
                  type="text"
                  value={st.weather}
                  onChange={e => st.onWeather(e.target.value)}
                  onBlur={() => {
                    st.onCommit({ weather: st.weather });
                  }}
                  placeholder="e.g. am_clear — optional"
                  disabled={busy}
                  style={{ minWidth: 140 }}
                />
              </label>
              <label className="row" style={{ gap: 8, cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  checked={st.frozen}
                  disabled={busy}
                  onChange={e => {
                    st.onFrozen(e.target.checked);
                    st.onCommit({ weather_frozen: e.target.checked });
                  }}
                />
                Frozen
              </label>
              <label className="row" style={{ gap: 8, cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  checked={st.wanted}
                  disabled={busy}
                  onChange={e => {
                    st.onWanted(e.target.checked);
                    st.onCommit({ clear_wanted_level: e.target.checked });
                  }}
                />
                Clear wanted level
              </label>
              <Tooltip
                content={
                  'Set by hand — there\'s no way to read this back from the game, so "Capture" can\'t fill it in for you.'
                }
              >
                <label className="row" style={{ gap: 8, cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={st.god}
                    disabled={busy}
                    onChange={e => {
                      st.onGod(e.target.checked);
                      st.onCommit({ invincible: e.target.checked });
                    }}
                  />
                  God mode
                </label>
              </Tooltip>
            </div>
          </>
        )}
      </Disclosure>

      <div className="row" style={{ marginTop: 12, gap: 8 }}>
        <button type="button" className="btn teal" disabled={busy || sd.name.trim() === ''} onClick={props.onSave}>
          Save Scene
        </button>
        <button type="button" className="btn danger" disabled={busy} onClick={props.onDiscard}>
          Discard
        </button>
        {playing ? (
          <button type="button" className="btn" disabled={busy} onClick={props.onStopPreview}>
            ■ Stop Preview
          </button>
        ) : (
          <button type="button" className="btn" disabled={busy} onClick={props.onPreview}>
            ▶ Preview
          </button>
        )}
        {sd.name.trim() === '' && (
          <span className="meta-fine" style={{ color: 'var(--warn)' }}>
            Name it before saving.
          </span>
        )}
      </div>
    </div>
  );
}