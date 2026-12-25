/**
 * The Scenes tab: record a real driving/walkthrough lap once by hand, save
 * it, then pick on the Dashboard to replay automatically for every later
 * benchmark run. Ports the egui `ui/scenes.rs` behavior onto the mockup's
 * markup — only existing globals.css classes, no native <select>.
 *
 * This file owns the tab's STATE: the pending-card drafts, the scene-state
 * drafts, the inline-rename session and the run/commit callbacks. The cards
 * and the saved-scene row live in `./scenes/` so each one is a small
 * presentational component with explicit props:
 *
 * - `scenes/create-picker.tsx` — the "create a new scene" 3-mode picker
 *                                 (drive / freecam / orbit) and the compact
 *                                 recording-in-progress bar
 * - `scenes/pending-card.tsx` — the pending-scene editor card
 * - `scenes/scene-item.tsx`   — one saved-scene row
 * - `scenes/helpers.ts`       — the pure display helpers (re-exported below
 *                               so the unit tests keep importing them here)
 *
 * The components render the same DOM the monolith produced, so the
 * behavior-based tests (DOM queries) stay green.
 */
import { useEffect, useRef, useState } from 'react';
import {
  api,
  type AppConfig,
  type LocationCatalogEntry,
  type Runner,
  type ScenePlan,
  type SceneRow,
  type SceneState,
  type VehicleCatalogEntry,
  type WeaponCatalogEntry,
} from '../lib/api';
import { useLive, useStore } from '../state';
import { useSharing } from '../sharing/context';
import { useCommandRunner } from '../lib/useCommandRunner';
import { useConfirmDialog } from '../lib/useConfirmDialog';
import type { DDOption } from '../components/Dropdown';
import { ErrorBanner } from '../components/ErrorBanner';
import { Disclosure } from '../components/Disclosure';
import { EmptyNote } from '../components/EmptyNote';
import { Menu } from '../components/Menu';
import { FOCUS_CARDS, layerRow } from '../lib/focus';
import { keyCap } from '../lib/keys';
import { PendingCard } from './scenes/pending-card';
import { CreatePicker } from './scenes/create-picker';
import type { Kind } from './scenes/planner/geo';
import { ScenesList, type ScenesListRow } from './scenes/scenes-list';
import { CatalogPickerModal, type CatalogPickerItem } from './scenes/catalog-picker';
import { LocationPickerModal } from './scenes/location-picker';
import { Planner } from './scenes/planner/planner';

export { vehicleKeyHex } from './scenes/helpers';

/**
 * The install folder a layer's root slot points at (null when unset) —
 * mirrors `AppConfig::root_for` on the backend. A scene whose layer isn't
 * the one in effect needs that folder to relaunch; without it Start is
 * refused, so the row offers the jump to App settings → Paths instead.
 */
function layerRoot(config: AppConfig, runner: Runner): string | null {
  return config.layer_roots[runner] ?? null;
}

/**
 * Resolves the scene an in-progress rename should commit to, by its stable
 * `name` identity rather than its (possibly stale) array index. `undefined`
 * means the scene is gone by commit time — the caller aborts instead of
 * renaming whatever now occupies its old slot. Exported as a pure function so
 * the "scene vanished mid-edit" abort path is unit-testable without fighting
 * React's unmount timing (the editor's row — keyed on the same `name` —
 * disappears from the DOM the instant the scene is gone, so there is no way to
 * drive that path end-to-end through the UI).
 *
 * `name`, not `content_hash`: the content hash deliberately excludes the name
 * (a rename must not change it), so two scenes with identical timed events
 * share one hash — which would make both rows enter rename mode at once and
 * resolve to the wrong scene. Names are unique per scene (the backend's
 * collision guard refuses duplicate sanitized filenames), so `name` is the
 * unique, rename-stable identity the backend's own `rename_scene` keys on.
 */
export function resolveRenamedScene(
  scenes: SceneRow[],
  name: string,
): SceneRow | undefined {
  return scenes.find(s => s.name === name);
}

export function Scenes() {
  const { state, pushToast, focusAppSettings, setTab } = useStore();
  const { open, share } = useSharing();
  // Only the recording/playing flags come from the live context.
  const { live } = useLive();
  // Busy-guarded command runner (shared hook — see lib/useCommandRunner).
  // `commit` is the ungated blur-commit path for the scene-state fields; it
  // must not flip `busy`, or the action buttons would re-render disabled and
  // swallow the click that moved focus away from the field.
  const { busy, run, commit } = useCommandRunner('Scenes command', 'Scenes commit');
  const { requestConfirm, confirmDialog } = useConfirmDialog();

  // Pending-card drafts. Seeded when a pending scene appears (see the effect
  // below). The category/checkpoint/requires fields no longer commit on blur —
  // the bundled Save carries them in one call — so partial edits ride along
  // with the save instead of firing a command per field.
  /** The ways to make a scene are open. `null` until asked: then they are when
   * there's nothing else to show. */
  const [creating, setCreating] = useState<boolean | null>(null);
  const hasPending = (state?.pending ?? null) !== null;
  useEffect(() => {
    if (hasPending) setCreating(false);
  }, [hasPending]);
  // Whether "Requires Kerosene" is something to do. Unknown counts as missing.
  const [keroseneInstalled, setKeroseneInstalled] = useState<boolean | null>(null);
  useEffect(() => {
    let gone = false;
    api
      .keroseneStatus()
      .then(status => {
        if (!gone) setKeroseneInstalled(status.installed);
      })
      .catch(err => console.error('kerosene_status failed', err));
    return () => {
      gone = true;
    };
  }, []);
  const [pendingName, setPendingName] = useState('');
  const [categoryDraft, setCategoryDraft] = useState('');
  const [checkpointDraft, setCheckpointDraft] = useState('');
  const [requiresDraft, setRequiresDraft] = useState('');
  // Per-scene camera-ease override draft, as typed text — empty means "use
  // the app-wide default" (saveScene's new 5th arg takes `null` for that).
  const [easeOverrideDraft, setEaseOverrideDraft] = useState('');

  // Scene-state drafts. Seeded when a captured scene state first appears.
  const [weatherDraft, setWeatherDraft] = useState('');
  const [frozenDraft, setFrozenDraft] = useState(false);
  const [wantedDraft, setWantedDraft] = useState(false);
  const [godDraft, setGodDraft] = useState(false);
  const [vehicleNameDraft, setVehicleNameDraft] = useState('');
  const [weaponNameDraft, setWeaponNameDraft] = useState('');

  // The vehicle/weapon catalog picker: fetched lazily (once) on first
  // "Browse…" click and cached for the rest of the tab's lifetime — both
  // catalogs are static, read-only data, so there's nothing to refresh.
  // `null` means "not fetched yet"; the modal shows a loading state until it
  // resolves.
  const [vehicleCatalog, setVehicleCatalog] = useState<VehicleCatalogEntry[] | null>(null);
  const [weaponCatalog, setWeaponCatalog] = useState<WeaponCatalogEntry[] | null>(null);
  const [vehiclePickerOpen, setVehiclePickerOpen] = useState(false);
  const [weaponPickerOpen, setWeaponPickerOpen] = useState(false);

  // The location catalog picker. Unlike the vehicle/weapon catalogs above,
  // this one is NOT fetched-once-and-cached: a row's `status` can flip from
  // Approximate to Confirmed between scenes (a checkpointed run landing and
  // being manually confirmed — see `location_confirmations.rs`), so caching
  // it for the tab's whole lifetime risks showing a stale badge. Refetched on
  // every open instead; `null` means "loading", same convention as the other
  // two pickers.
  const [locationCatalog, setLocationCatalog] = useState<LocationCatalogEntry[] | null>(null);
  const [locationPickerOpen, setLocationPickerOpen] = useState(false);

  // The map planner takes the tab's place while it's open.
  /** The map is open, for this kind of route. */
  const [planning, setPlanning] = useState<Kind | null>(null);

  // "Advanced setup" starts collapsed, mirroring egui's default_open(false).
  const [advancedOpen, setAdvancedOpen] = useState(false);

  // The fair-comparison fine print starts collapsed too — it's reference
  // guidance you read once before sharing a scene, not a daily-use control.
  const [fairOpen, setFairOpen] = useState(false);

  // Inline scene rename: which row is being edited and its draft. Keyed by
  // the scene's `name` — a stable identity independent of its position in
  // `state.scenes` — rather than its array index, so a reorder or mutation
  // mid-edit (a pending-scene refresh, a save/import inserting at the front, a
  // delete shifting everything after it) can't make a commit land on the wrong
  // row. `name` is unique per scene (the backend's collision guard refuses
  // duplicate sanitized filenames), so resolving by it at commit time always
  // finds the scene that was actually being edited, wherever it now sits in
  // the array. (Not `content_hash`: identical timed events share one hash, so
  // two such scenes would both enter rename mode at once.)
  const [renamingScene, setRenamingScene] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState('');
  // Mirrors renamingScene but is mutable, so the blur-on-unmount guard in
  // commitRename isn't fooled by a stale closure (state captured at render time
  // would still read the old identity when the editor unmounts after Enter/Escape).
  const renameSessionRef = useRef<string | null>(null);

  const pending = state?.pending ?? null;

  // Seed the pending-card drafts when a pending scene appears (or on mount if
  // one is already there). Keyed on presence only, so later pending updates
  // never clobber in-progress edits. `state.recording_name` carries the
  // template name pre-fill that `apply_selected_template` stamps at stop.
  useEffect(() => {
    if (state === null) return;
    const p = state.pending;
    if (p === null) return;
    setPendingName(state.recording_name);
    setCategoryDraft(p.category);
    setCheckpointDraft(p.starting_checkpoint);
    setRequiresDraft(p.requires_mods.join(', '));
    setEaseOverrideDraft('');
    // Keyed on presence only so in-progress edits survive later pending updates.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pending === null]);

  // Seed the scene-state drafts when a captured scene state first appears,
  // and leave them alone while it exists. Keyed on presence only, so
  // in-progress edits survive every intermediate update.
  useEffect(() => {
    const ss = pending?.scene_state;
    if (ss) {
      setWeatherDraft(ss.weather);
      setFrozenDraft(ss.weather_frozen);
      setWantedDraft(ss.clear_wanted_level);
      setGodDraft(ss.invincible);
      setVehicleNameDraft(ss.vehicle_name ?? '');
      setWeaponNameDraft(ss.weapon_name ?? '');
    }
    // Keyed on presence only so in-progress edits survive intermediate updates.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [!pending?.scene_state]);

  if (state === null) return null;

  const recording = live?.recording ?? state.recording;
  const playing = live?.playing ?? state.playing;
  const sceneState = pending?.scene_state ?? null;
  const hasVicehook = state.config.vicehook_plugin_dir !== null;
  const hasKerosene = state.config.kerosene_addon_dir !== null;
  // egui hides the template picker while recording AND while a pending scene
  // exists — the pending editor replaces it.
  const showTemplatePicker = !recording.active && pending === null;
  // The pending editor replaces the start/stop control, so the whole row is
  // hidden while a pending scene is being edited (unless still recording).
  const canBenchmark =
    (live?.run ?? state.run) === null &&
    !(live?.checkpoint_pending ?? state.checkpoint_pending) &&
    !(live?.suite ?? state.suite).active &&
    (live?.creator_relaunch ?? state.creator_relaunch) === null &&
    !playing;
  const nothingYet = state.scenes.length === 0;
  const showRecordRow = recording.active || (pending === null && (creating ?? nothingYet));
  const tpl =
    state.selected_template !== null ? (state.templates[state.selected_template] ?? null) : null;

  // ── Inline scene rename ───────────────────────────────────────────────
  // Opening the editor seeds the draft with the current name. Committing goes
  // through `commit` (not `run`) so the busy gate can't re-render the buttons
  // disabled and swallow the blur/Enter that ends the edit (see `commit`).
  const startRename = (name: string) => {
    renameSessionRef.current = name;
    setRenamingScene(name);
    setRenameDraft(name);
  };
  const commitRename = (name: string, newName: string) => {
    // The browser fires `blur` when the editor unmounts after an Enter/Escape
    // commit; the ref (not state) makes this guard immune to a stale closure,
    // so the trailing blur is a no-op instead of a second rename.
    if (renameSessionRef.current !== name) return;
    renameSessionRef.current = null;
    setRenamingScene(null);
    // Resolve the scene by its stable identity at commit time, not by the
    // index it had when the edit started — the array may have reordered or
    // mutated since (a pending-scene refresh, a save/import unshifting a new
    // scene, a delete). A scene that vanished mid-edit (deleted elsewhere)
    // aborts the rename instead of silently renaming whatever now sits where
    // it used to.
    const scene = resolveRenamedScene(state.scenes, name);
    if (scene === undefined) {
      pushToast('That scene no longer exists — rename cancelled.', 'Warn');
      return;
    }
    const oldName = scene.name;
    const trimmed = newName.trim();
    // No-op when unchanged or empty — the backend would just reject it.
    if (trimmed === '' || trimmed === oldName) return;
    void commit(() => api.renameScene(oldName, trimmed));
  };
  const cancelRename = () => {
    renameSessionRef.current = null;
    setRenamingScene(null);
  };

  const templateOptions: DDOption[] = [
    { value: '', label: 'Blank — record from scratch' },
    ...state.templates.map((t, i) => ({ value: String(i), label: t.name })),
  ];
  const templateValue = state.selected_template === null ? '' : String(state.selected_template);

  const hotkeys = state.hotkey_label === null ? [] : state.hotkey_label.split(' + ').map(keyCap);
  const menuKey = state.config.game_menu_hotkey;
  const camWaypointHotkeys =
    state.cam_waypoint_hotkey_label === null ? [] : state.cam_waypoint_hotkey_label.split(' + ');
  const undoCamWaypointHotkeys =
    state.undo_cam_waypoint_hotkey_label === null
      ? []
      : state.undo_cam_waypoint_hotkey_label.split(' + ');
  const legIncreaseHotkeys =
    state.cam_waypoint_leg_increase_hotkey_label === null
      ? []
      : state.cam_waypoint_leg_increase_hotkey_label.split(' + ');
  const legDecreaseHotkeys =
    state.cam_waypoint_leg_decrease_hotkey_label === null
      ? []
      : state.cam_waypoint_leg_decrease_hotkey_label.split(' + ');

  /**
   * `api.updateSceneState` takes the WHOLE struct, so the manual fields merge
   * their drafts with the patch and send everything at once. Commits go through
   * `commit` (not `run`) so the busy gate can't flip `busy` on mid-edit and
   * swallow the blur/click that ends the field (see `commit`); each caller sets
   * one independent field, so none needs the busy gate.
   */
  const commitSceneState = (patch: Partial<SceneState>) => {
    if (!pending || pending.scene_state === null) return;
    const merged: SceneState = {
      ...pending.scene_state,
      weather: weatherDraft,
      weather_frozen: frozenDraft,
      clear_wanted_level: wantedDraft,
      invincible: godDraft,
      ...patch,
    };
    void commit(() => api.updateSceneState(merged));
  };

  /**
   * Alternative vehicle authoring path: confirm a typed name against the
   * backend's vehicle catalog, then stamp just the name onto the scene state.
   * The backend re-resolves the name to a model key at apply time, so the
   * 64-bit key never has to round-trip through JavaScript (which can't hold it
   * exactly). Capture Vehicle (manual spawn) stays the key-carrying path.
   */
  const resolveVehicle = async (nameOverride?: string) => {
    const name = (nameOverride ?? vehicleNameDraft).trim();
    if (name === '') return;
    try {
      // The call is a validation round-trip: it rejects for unknown/unkeyed
      // names. The returned key is intentionally not stored — scenes carry the
      // name and the backend resolves it when the checkpoint is applied.
      await api.resolveVehicleName(name);
      setVehicleNameDraft(name);
      commitSceneState({ vehicle_name: name });
    } catch (err) {
      // The backend message is already actionable: unknown names say so, and
      // known-but-unkeyed names point at the capture flow. Surface it as-is
      // (same as the weapon path below) instead of a generic toast.
      const msg = err instanceof Error ? err.message : String(err);
      pushToast(msg, 'Error');
      console.error('resolve_vehicle_name failed', err);
    }
  };

  /**
   * Alternative weapon authoring path: confirm a typed name against the
   * backend's weapon catalog, then stamp just the name onto the scene state.
   * The backend re-resolves the name to its 32-bit hash at apply time, so the
   * hash never has to round-trip through the picker. Capture Weapon (equip
   * in-game, capture the hash) stays the hash-carrying path — and the only one
   * that arms a unique variant, which the catalog deliberately can't.
   */
  const resolveWeapon = async (nameOverride?: string) => {
    const name = (nameOverride ?? weaponNameDraft).trim();
    if (name === '') return;
    try {
      // The call is a validation round-trip: it rejects for unknown names and
      // for unique variants (the error names the base weapon to arm instead).
      // The returned hash is intentionally not stored — scenes carry the name
      // and the backend resolves it when the checkpoint is applied.
      await api.resolveWeaponName(name);
      setWeaponNameDraft(name);
      commitSceneState({ weapon_name: name });
    } catch (err) {
      // The backend message is already actionable: unknown names say so, and
      // unique variants name the base weapon to arm instead. Surface it as-is.
      const msg = err instanceof Error ? err.message : String(err);
      pushToast(msg, 'Error');
      console.error('resolve_weapon_name failed', err);
    }
  };

  const needVehicles = () => {
    if (vehicleCatalog === null) {
      void api
        .listVehicleCatalog()
        .then(setVehicleCatalog)
        .catch(err => {
          pushToast(err instanceof Error ? err.message : String(err), 'Error');
          setVehiclePickerOpen(false);
        });
    }
  };

  const openVehiclePicker = () => {
    setVehiclePickerOpen(true);
    needVehicles();
  };

  const openWeaponPicker = () => {
    setWeaponPickerOpen(true);
    if (weaponCatalog === null) {
      void api
        .listWeaponCatalog()
        .then(setWeaponCatalog)
        .catch(err => {
          pushToast(err instanceof Error ? err.message : String(err), 'Error');
          setWeaponPickerOpen(false);
        });
    }
  };

  const openLocationPicker = () => {
    setLocationPickerOpen(true);
    // Always refetch — see `locationCatalog`'s own comment on why this one
    // isn't fetched-once-and-cached like the vehicle/weapon catalogs.
    void api
      .listLocationCatalog()
      .then(setLocationCatalog)
      .catch(err => {
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
        setLocationPickerOpen(false);
      });
  };

  const pickFiles = () => {
    void api
      .pickSceneFiles()
      .then(open)
      .catch(err => pushToast(err instanceof Error ? err.message : String(err), 'Error'));
  };

  const openPlanner = (kind: Kind) => {
    setPlanning(kind);
    // Only for the names of places: the map works without them.
    if (locationCatalog === null) {
      void api
        .listLocationCatalog()
        .then(setLocationCatalog)
        .catch(err => console.error('list_location_catalog failed', err));
    }
  };

  const savePlan = async (plan: ScenePlan): Promise<boolean> => {
    if (!(await run(() => api.planScene(plan)))) return false;
    setPlanning(null);
    return true;
  };

  /**
   * Picking a catalog location teleports the player there and makes it the
   * scene's start. The plugin finds the ground, so the scene gets the height
   * and heading they really landed with. When the teleport can't happen the
   * scene still gets the location's x/y, and the backend's message says so.
   */
  const useLocationForScene = (row: LocationCatalogEntry) => {
    const { x, y } = row;
    if (x === null || y === null) return;
    void run(() => api.teleportToCatalogLocation(x, y, row.source_id));
  };

  const pickedLocationLabel = (() => {
    const id = pending?.scene_state?.location_catalog_id ?? null;
    if (id === null) return null;
    const row = locationCatalog?.find(r => r.source_id === id);
    return row !== undefined ? `${row.region ?? 'Unregioned'} · ${row.name}` : id;
  })();

  const vehiclePickerRows: CatalogPickerItem[] | null =
    vehicleCatalog?.map((r, i) => ({
      key: `${i}:${r.name}`,
      name: r.name,
      label: r.display,
      category: r.category,
      meta: null,
      resolvable: r.resolvable,
    })) ?? null;

  const weaponPickerRows: CatalogPickerItem[] | null =
    weaponCatalog?.map((r, i) => ({
      key: `${i}:${r.name}`,
      name: r.name,
      label: r.name,
      category: r.category,
      meta: [r.maker, r.class, r.caliber].filter((v): v is string => v !== null).join(' · ') || null,
      resolvable: r.resolvable,
    })) ?? null;

  if (planning !== null) {
    return (
      <Planner
        busy={busy}
        attached={live?.attached ?? state.attached}
        hasVicehook={hasVicehook}
        sceneNames={state.scenes.map(s => s.name)}
        locations={locationCatalog}
        vehicles={vehicleCatalog}
        onNeedVehicles={needVehicles}
        onSave={savePlan}
        onTry={plan => void run(() => api.tryPlan(plan))}
        trying={playing}
        onStop={() => void run(() => api.stopPreview())}
        onClose={() => setPlanning(null)}
        start={planning}
      />
    );
  }

  return (
    <>
      <ErrorBanner message={state.listener_error} />
      <ErrorBanner message={state.playback_error} />

      <div className="page-head">
        <h2>Scenes</h2>
        <span className="meta-fine">{state.scenes.length} saved</span>
        <span className="spacer" />
        <Menu
          className="btn"
          disabled={busy}
          items={[
            { label: 'From files…', onClick: pickFiles },
            { label: 'The reference scenes', onClick: () => void run(() => api.installReferencePack()) },
            { label: 'Ready-made routes', onClick: () => void run(() => api.installRoutePack()) },
          ]}
        >
          Add scenes
        </Menu>
        {!recording.active && pending === null && (
          <button
            type="button"
            className="btn primary"
            aria-expanded={showRecordRow}
            onClick={() => setCreating(!showRecordRow)}
          >
            {showRecordRow ? 'Close' : 'New scene'}
          </button>
        )}
      </div>

      {/* ── Create a new scene ─────────────────────────────────────────── */}
      {showRecordRow && (
        <CreatePicker
          recording={recording}
          hasKerosene={hasKerosene}
          hasVicehook={hasVicehook}
          templateValue={templateValue}
          templateOptions={templateOptions}
          onSelectTemplate={index => void run(() => api.selectTemplate(index))}
          tpl={showTemplatePicker ? tpl : null}
          hotkeys={hotkeys}
          menuKey={menuKey === null ? null : keyCap(menuKey)}
          camWaypointHotkeys={camWaypointHotkeys}
          undoCamWaypointHotkeys={undoCamWaypointHotkeys}
          busy={busy}
          onStart={() => void run(() => api.startRecording())}
          onStop={() => void run(() => api.stopRecording())}
          onPlan={openPlanner}
          onStartFreecam={() => void run(() => api.startFreecamScene())}
          onGenerateOrbit={legMs => void run(() => api.generateFreecamOrbit(null, null, null, legMs))}
        />
      )}

      {/* ── Pending scene: recorded but not saved yet ──────────────────── */}
      {pending !== null && (
        <PendingCard
          pending={pending}
          busy={busy}
          hasVicehook={hasVicehook}
          hasKerosene={hasKerosene}
          playing={playing}
          sceneState={sceneState}
          advancedOpen={advancedOpen}
          onToggleAdvanced={() => setAdvancedOpen(o => !o)}
          saveDrafts={{
            name: pendingName,
            onName: setPendingName,
            category: categoryDraft,
            onCategory: setCategoryDraft,
            checkpoint: checkpointDraft,
            onCheckpoint: setCheckpointDraft,
            requires: requiresDraft,
            onRequires: setRequiresDraft,
            easeOverride: easeOverrideDraft,
            onEaseOverride: setEaseOverrideDraft,
          }}
          stateDrafts={{
            weather: weatherDraft,
            onWeather: setWeatherDraft,
            frozen: frozenDraft,
            onFrozen: setFrozenDraft,
            wanted: wantedDraft,
            onWanted: setWantedDraft,
            god: godDraft,
            onGod: setGodDraft,
            vehicleName: vehicleNameDraft,
            onVehicleName: setVehicleNameDraft,
            weaponName: weaponNameDraft,
            onWeaponName: setWeaponNameDraft,
            onCommit: commitSceneState,
            onResolveVehicle: () => void resolveVehicle(),
            onResolveWeapon: () => void resolveWeapon(),
          }}
          onCaptureAll={() => void run(() => api.captureSceneState())}
          onCapturePosition={() => void run(() => api.capturePosition())}
          onCaptureWeapon={() => void run(() => api.captureWeapon())}
          onCaptureWantedLevel={() => void run(() => api.captureWantedLevel())}
          onCaptureVehicle={() => void run(() => api.captureVehicle())}
          onClearState={() => void run(() => api.clearSceneState())}
          onSave={() => {
            const easeText = easeOverrideDraft.trim();
            const easeOverride = easeText === '' ? null : parseFloat(easeText);
            void run(() =>
              api.saveScene(
                pendingName.trim(),
                categoryDraft,
                checkpointDraft,
                requiresDraft
                  .split(',')
                  .map(s => s.trim())
                  .filter(s => s !== ''),
                easeOverride !== null && Number.isFinite(easeOverride) ? easeOverride : null,
              ),
            );
          }}
          onDiscard={() => {
            // Discarding destroys the only copy of the freshly recorded
            // capture (recovering means re-recording in-game) — the most
            // irreversible action in the app, so it gets the same guard the
            // other destructive actions (scene/run/session delete, baseline
            // re-pin) already have.
            requestConfirm(
              'Discard this pending scene? The recording will be lost.',
              () => void run(() => api.discardPending()),
              'Discard',
            );
          }}
          onPreview={() => void run(() => api.previewPending())}
          onStopPreview={() => void run(() => api.stopPreview())}
          isFreecam={pending.category === 'Freecam'}
          onAddCamWaypoint={() => void run(() => api.addCamWaypoint())}
          camWaypointHotkeys={camWaypointHotkeys}
          undoCamWaypointHotkeys={undoCamWaypointHotkeys}
          onRemoveCamWaypoint={(index) =>
            requestConfirm(
              `Remove camera stop ${index + 1}? There's no undo for this.`,
              () => void run(() => api.removeCamWaypoint(index)),
              'Remove',
            )
          }
          onRemoveCamWaypoints={(indices) =>
            requestConfirm(
              `Remove ${indices.length} camera stop${indices.length === 1 ? '' : 's'}? There's no undo for this.`,
              () => void run(() => api.removeCamWaypoints(indices)),
              'Remove',
            )
          }
          onMoveCamWaypointUp={(index) => void run(() => api.moveCamWaypointUp(index))}
          onMoveCamWaypointDown={(index) => void run(() => api.moveCamWaypointDown(index))}
          onReorderCamWaypoints={(newOrder) => void run(() => api.reorderCamWaypoints(newOrder))}
          onSetCamWaypointLabel={(index, label) => void run(() => api.setCamWaypointLabel(index, label))}
          onJumpCamWaypointTo={(index) => void run(() => api.jumpCamWaypointTo(index))}
          minLegMs={state.min_leg_ms}
          maxLegMs={state.max_leg_ms}
          onSetCamWaypointLeg={(index, legMs) => void run(() => api.setCamWaypointLeg(index, legMs))}
          legIncreaseHotkeys={legIncreaseHotkeys}
          legDecreaseHotkeys={legDecreaseHotkeys}
          appDefaultEase={state.config.freecam_ease}
          onBrowseVehicles={openVehiclePicker}
          onBrowseWeapons={openWeaponPicker}
          onBrowseLocations={openLocationPicker}
          pickedLocationLabel={pickedLocationLabel}
        />
      )}

      {vehiclePickerOpen && (
        <CatalogPickerModal
          title="Choose a vehicle"
          noun="vehicle"
          rows={vehiclePickerRows}
          onClose={() => setVehiclePickerOpen(false)}
          onUseForScene={name => void resolveVehicle(name)}
          onGiveNow={name => void run(() => api.spawnVehicleByName(name))}
          giveNowLabel="Spawn now"
          giveNowDisabled={!hasVicehook || !hasKerosene}
          giveNowNeeds={
            !hasVicehook || !hasKerosene
              ? hasVicehook ? 'plugin-kerosene' : 'plugin-natives'
              : null
          }
        />
      )}

      {weaponPickerOpen && (
        <CatalogPickerModal
          title="Choose a weapon"
          noun="weapon"
          rows={weaponPickerRows}
          onClose={() => setWeaponPickerOpen(false)}
          onUseForScene={name => void resolveWeapon(name)}
          onGiveNow={name => void run(() => api.giveWeaponByName(name))}
          giveNowLabel="Give now"
          giveNowDisabled={!hasVicehook}
          giveNowNeeds={
            !hasVicehook ? 'plugin-natives' : null
          }
        />
      )}

      {locationPickerOpen && (
        <LocationPickerModal
          rows={locationCatalog}
          onClose={() => setLocationPickerOpen(false)}
          onUseForScene={useLocationForScene}
        />
      )}

      {state.scenes.length === 0 ? (
        <EmptyNote>
          No scenes yet. Make one above, or add ready-made ones.
        </EmptyNote>
      ) : (
        <ScenesList
          canBenchmark={canBenchmark}
          keroseneInstalled={keroseneInstalled}
          rows={state.scenes.map((scene, i): ScenesListRow => {
            // The resolved layer this scene runs on (what Start pins to) and its
            // display name — hoisted into consts so the narrowing survives into
            // the lookup callback (a property access wouldn't).
            const layer = scene.layer;
            const layerName =
              layer === null
                ? null
                : (state.runner.options.find(o => o.id === layer)?.display_name ?? layer);
            // Start is refused when the scene's layer isn't the one in effect
            // and that layer's folder isn't set up — offer the jump instead of
            // letting the user hit the refusal toast.
            const needsSetup =
              layer !== null && layer !== state.runner.auto && layerRoot(state.config, layer) === null;
            return {
              scene,
              renaming: renamingScene === scene.name,
              layerName: needsSetup || layer !== state.runner.auto ? layerName : null,
              needsSetup,
              onSetup: () =>
                focusAppSettings(FOCUS_CARDS.paths, layer !== null ? layerRow(layer) : null),
              // The Dashboard shows how it's going.
              onBenchmark: () => {
                setTab('dashboard');
                void run(async () => {
                  await api.selectScene(i);
                  return api.requestStartBenchmark();
                });
              },
              onDrive: () => {
                void run(() => api.driveScene(scene.name));
              },
              onFly: () => {
                void run(() => api.flyScene(scene.name));
              },
              onShare: () => share(scene.name),
              onDelete: () => {
                requestConfirm(`Delete scene "${scene.name}"? This cannot be undone.`, () =>
                  void run(() => api.deleteScene(i)),
                );
              },
              onStartRename: () => startRename(scene.name),
              onCommitRename: (newName) => commitRename(scene.name, newName),
            };
          })}
          busy={busy}
          renameDraft={renameDraft}
          onRenameDraft={setRenameDraft}
          onCancelRename={cancelRename}
        />
      )}

      {/* ── Fair-comparison fine print ───────────────────────────────────
          The Compare tab already warns reactively when two checked runs
          disagree; this is the proactive counterpart — the rules to keep in
          mind when recording or sharing a scene, so a comparison holds up
          before anyone checks two boxes. Collapsed by default; the head keeps
          the short version visible. */}
      <Disclosure
        title="Fair comparison"
        subtitle="same scene file · same checkpoint · same sensitivity & FOV"
        collapsed={!fairOpen}
        onToggle={() => setFairOpen(v => !v)}
        variant="nested"
        className="mt-12"
      >
        <p className="meta-fine" style={{ margin: '8px 0 6px' }}>
          A scene replays literal input, so it only lines up when everyone starts from the same
          place and plays with the same look settings. Before comparing two runs — yours across a
          settings change, or someone else's — make sure:
        </p>
        <p className="meta-fine" style={{ margin: '0 0 4px' }}>• Both started from the same saved location/checkpoint.</p>
        <p className="meta-fine" style={{ margin: '0 0 4px' }}>
          • Mouse sensitivity and FOV match, or neither changed since the scene was recorded.
        </p>
        <p className="meta-fine m-0">
          • Both use the same scene — send it with Share… rather than re-recording
          &ldquo;the same route&rdquo; and assuming it plays out identically.
        </p>
      </Disclosure>

      {confirmDialog}
    </>
  );
}