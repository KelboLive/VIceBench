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
import type { ReactElement } from 'react';
import type { PendingSummary, SceneState } from '../../lib/api';
import { fmtClock } from '../../lib/format';
import { FOCUS_CARDS, FOCUS_ROWS } from '../../lib/focus';
import { Pill } from '../../components/Pill';
import { SettingsLink } from '../../components/SettingsLink';
import { Disclosure } from '../../components/Disclosure';
import { appendRequires, pendingSceneNeedsKerosene, requiresMentions, vehicleKeyHex } from './helpers';
import { CatalogBrowseIcon } from './icons';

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
 * The last camera stop's own leg-duration field (seconds) — the "App list"
 * half of the per-leg authored duration feature, the in-game nudge hotkeys
 * being the other half (see the hotkey-line block below). Only the LAST stop
 * has a settable duration here: `PendingSummary` only ever surfaces the last
 * stop's leg, never a full per-row array (the same limit the backend's own
 * wire types have — see `commands/scenes.rs`'s `last_leg_ms`), so every
 * earlier row's duration genuinely isn't known to the frontend.
 *
 * Commit-on-blur/Enter, same pattern as `appsettings/rows.tsx`'s `NumberRow`:
 * the raw text lives in local state so typing isn't clamped mid-keystroke,
 * and an empty/invalid draft reverts to the last committed value instead of
 * firing a command.
 */
function LastLegDurationField(props: {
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
  onMoveCamWaypointUp: (index: number) => void;
  onMoveCamWaypointDown: (index: number) => void;
  /** The last stop's own leg duration, in ms — `null` until there's a second
   * stop (the first stop has no travel time of its own). */
  minLegMs: number;
  maxLegMs: number;
  onSetLastLegMs: (legMs: number) => void;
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
}): ReactElement {
  const { pending, busy, hasVicehook, hasKerosene, playing, sceneState } = props;
  const { saveDrafts: sd, stateDrafts: st } = props;
  return (
    <div className="card">
      <div className="row">
        <h3 className="m-0">Pending scene</h3>
        {props.isFreecam && (
          <span className="ml-8">
            <Pill
              tone="accent"
              title="This scene was started with Start Freecam Scene — fly or walk to a spot, then add a camera waypoint. On playback the camera glides smoothly between them in order."
            >
              Freecam · {pending.cam_waypoint_count} waypoints
            </Pill>
          </span>
        )}
        {!props.isFreecam && pending.waypoint_count > 0 && (
          <span className="ml-8">
            <Pill
              tone="accent"
              title={`${pending.waypoint_count} world-space positions were sampled along this route while you recorded, so it can be driven as well as previewed. Replay still uses the timed input; the waypoints describe the path it traced.`}
            >
              Drivable route · {pending.waypoint_count} waypoints
            </Pill>
          </span>
        )}
        {!props.isFreecam && pending.waypoint_count === 0 && (
          <span className="ml-8">
            <Pill title="No route positions were sampled while recording, so there's nothing to drive — this scene can only be previewed.">
              Walkthrough only
            </Pill>
          </span>
        )}
        <span className="spacer" />
        <span className="meta-fine">
          {pending.event_count} events · {fmtClock(pending.duration_s)}
          {pending.category !== '' ? ` · ${pending.category}` : ''}
        </span>
      </div>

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
      <label
        className="field mt-10"
        title={
          'What has to be true right before you press Start, so a later run — yours or someone else\'s — matches. A short recipe for anything "Starting state" below doesn\'t capture.'
        }
      >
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

      {props.isFreecam && (
        <div className="row mt-12" style={{ gap: 8 }}>
          <button
            type="button"
            className="btn primary"
            disabled={busy || !hasVicehook}
            title={
              hasVicehook
                ? 'Fly or walk to where the camera should stop next, then click this — the exact order you add them in is the order it flies on playback.'
                : 'Needs the ViceBenchNatives plugin dir — set it in App settings → Paths.'
            }
            onClick={props.onAddCamWaypoint}
          >
            + Add camera waypoint
          </button>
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

      {props.isFreecam && pending.cam_waypoint_count > 0 && (
        <div className="mt-8" style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
          {Array.from({ length: pending.cam_waypoint_count }, (_, i) => (
            <div
              key={i}
              className="row"
              style={{ gap: 8, justifyContent: 'space-between', padding: '4px 0' }}
            >
              <span className="muted" style={{ fontSize: 13 }}>
                Stop {i + 1}
              </span>
              <div className="row" style={{ gap: 8 }}>
                {i > 0 && i === pending.cam_waypoint_count - 1 && (
                  <LastLegDurationField
                    legMs={pending.last_cam_waypoint_leg_ms ?? 3000}
                    minMs={props.minLegMs}
                    maxMs={props.maxLegMs}
                    busy={busy}
                    onCommit={props.onSetLastLegMs}
                  />
                )}
                <button
                  type="button"
                  className="btn small ghost"
                  disabled={busy || i === 0}
                  title="Move this stop earlier in the flythrough's order"
                  onClick={() => props.onMoveCamWaypointUp(i)}
                >
                  ↑
                </button>
                <button
                  type="button"
                  className="btn small ghost"
                  disabled={busy || i === pending.cam_waypoint_count - 1}
                  title="Move this stop later in the flythrough's order"
                  onClick={() => props.onMoveCamWaypointDown(i)}
                >
                  ↓
                </button>
                <button
                  type="button"
                  className="btn small ghost quiet danger-quiet"
                  disabled={busy}
                  title="Remove this stop — there's no undo"
                  onClick={() => props.onRemoveCamWaypoint(i)}
                >
                  Remove
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      {props.isFreecam && (
        <label
          className="field mt-10"
          title="How quickly the camera eases toward each waypoint on playback. Leave it blank to use the app-wide default (set in App settings); a value here applies to this scene alone."
        >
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

      <div className="row" style={{ marginTop: 8, gap: 8 }}>
        <button
          type="button"
          className="btn small ghost"
          disabled={busy || !hasVicehook || !hasKerosene}
          title={
            hasVicehook && hasKerosene
              ? 'Capture position, weapon, and vehicle in one click — stand where the scene should start, equip its weapon, spawn its vehicle, then click this.'
              : undefined
          }
          onClick={props.onCaptureAll}
        >
          Capture All
        </button>
        <button
          type="button"
          className="btn small ghost"
          disabled={busy || !hasVicehook}
          title={hasVicehook ? 'Stand where this scene should start, then click this.' : undefined}
          onClick={props.onCapturePosition}
        >
          Capture Position
        </button>
        <button
          type="button"
          className="btn small ghost"
          disabled={busy || !hasVicehook}
          title={hasVicehook ? 'Equip the weapon this scene should start with, then click this.' : undefined}
          onClick={props.onCaptureWeapon}
        >
          Capture Weapon
        </button>
        <button
          type="button"
          className="btn small ghost"
          disabled={busy || !hasKerosene}
          title={
            hasKerosene
              ? "Open Kerosene's menu (its hotkey, F7 or F6 depending on your build), spawn the vehicle this scene should start in with its Vehicle Spawner, then click this."
              : undefined
          }
          onClick={props.onCaptureVehicle}
        >
          Capture Vehicle
        </button>
        <button
          type="button"
          className="btn small ghost"
          disabled={busy || sceneState === null}
          title="Clears everything captured here for this scene."
          onClick={props.onClearState}
        >
          Clear
        </button>
      </div>

      {/* Visible prompts replace the old tooltip-only hints: a disabled
          button with a hover-only reason is a dead end — the prompt sits
          next to the buttons and deep-links to the exact row to fill. */}
      {!hasVicehook && (
        <p className="meta-fine mt-8">
          Capture Position and Capture Weapon need the ViceBenchNatives plugin dir —{' '}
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
        <label
          className="field mt-10"
          title="Third-party tools a later run of this scene depends on. Comma-separated — shown to anyone who loads this scene."
        >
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
              <button
                type="button"
                className="btn small ghost"
                disabled={busy || st.vehicleName.trim() === ''}
                title="Resolve the name to its model key via the vehicle catalog — only names with a verified key resolve; capture any other vehicle instead."
                onClick={st.onResolveVehicle}
              >
                Resolve
              </button>
              <button
                type="button"
                className="btn small ghost icon-btn"
                disabled={busy}
                title="Browse the verified vehicle catalog — search and filter by category instead of typing a name blind."
                onClick={props.onBrowseVehicles}
              >
                <CatalogBrowseIcon />
                Browse…
              </button>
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
              <button
                type="button"
                className="btn small ghost"
                disabled={busy || st.weaponName.trim() === ''}
                title="Resolve the name to its item-catalog hash via the weapon catalog."
                onClick={st.onResolveWeapon}
              >
                Resolve
              </button>
              <button
                type="button"
                className="btn small ghost icon-btn"
                disabled={busy}
                title="Browse the verified weapon catalog — search and filter by category instead of typing a name blind."
                onClick={props.onBrowseWeapons}
              >
                <CatalogBrowseIcon />
                Browse…
              </button>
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
              <label
                className="row"
                style={{ gap: 8, cursor: 'pointer' }}
                title={
                  'Set by hand — there\'s no way to read this back from the game, so "Capture" can\'t fill it in for you.'
                }
              >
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