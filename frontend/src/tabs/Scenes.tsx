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
 * - `scenes/record-card.tsx`  — the "Record a new scene" card
 * - `scenes/pending-card.tsx` — the pending-scene editor card
 * - `scenes/scene-item.tsx`   — one saved-scene row
 * - `scenes/helpers.ts`       — the pure display helpers (re-exported below
 *                               so the unit tests keep importing them here)
 *
 * The components render the same DOM the monolith produced, so the
 * behavior-based tests (DOM queries) stay green.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { api, type AppConfig, type AppState, type Runner, type SceneRow, type SceneState } from '../lib/api';
import { useStore } from '../state';
import type { DDOption } from '../components/Dropdown';
import { EmptyNote } from '../components/EmptyNote';
import { FOCUS_CARDS, layerRow } from '../lib/focus';
import { PendingCard } from './scenes/pending-card';
import { RecordCard } from './scenes/record-card';
import { SceneItem } from './scenes/scene-item';

export { densBars, vehicleKeyHex } from './scenes/helpers';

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
  const { state, live, applyState, pushToast, focusAppSettings } = useStore();
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);

  // Pending-card drafts. Seeded when a pending scene appears (see the effect
  // below). The category/checkpoint/requires fields no longer commit on blur —
  // the bundled Save carries them in one call — so partial edits ride along
  // with the save instead of firing a command per field.
  const [pendingName, setPendingName] = useState('');
  const [categoryDraft, setCategoryDraft] = useState('');
  const [checkpointDraft, setCheckpointDraft] = useState('');
  const [requiresDraft, setRequiresDraft] = useState('');

  // Scene-state drafts. Seeded when a captured scene state first appears.
  const [weatherDraft, setWeatherDraft] = useState('');
  const [frozenDraft, setFrozenDraft] = useState(false);
  const [wantedDraft, setWantedDraft] = useState(false);
  const [godDraft, setGodDraft] = useState(false);
  const [vehicleNameDraft, setVehicleNameDraft] = useState('');
  const [weaponNameDraft, setWeaponNameDraft] = useState('');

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

  /** Run one mutation command, then apply the fresh AppState it returns. */
  const run = useCallback(
    async (fn: () => Promise<AppState>) => {
      // Synchronous re-entry guard: the `busy` state lags a click by a render,
      // so a second click in the same frame would slip past it. The ref flips on
      // immediately, so only the first click proceeds.
      if (busyRef.current) return;
      busyRef.current = true;
      setBusy(true);
      try {
        applyState(await fn());
      } catch (err) {
        // Command-level `Err` returns reject the invoke and do NOT arrive as
        // telemetry toasts (only `notify()` messages do), so surface them here
        // instead of leaving the click with no feedback.
        const msg = err instanceof Error ? err.message : String(err);
        pushToast(msg, 'Error');
        console.error('Scenes command failed', err);
      } finally {
        busyRef.current = false;
        setBusy(false);
      }
    },
    [applyState, pushToast],
  );

  /**
   * Run a background draft-commit WITHOUT touching `busy`. Action buttons are
   * disabled while `busy`, so if a blur-commit went through `run` it would flip
   * `busy` on, re-render the buttons disabled, and swallow the very click that
   * moved focus away from the field (type a weather id, click Save → the Save
   * click is lost). The scene-state fields commit on blur this way; the
   * category/checkpoint/requires drafts ride along with the bundled Save
   * instead. Draft-commits each set one independent field, so they never need
   * the busy gate; Tauri serializes them.
   */
  const commit = useCallback(
    async (fn: () => Promise<AppState>) => {
      try {
        applyState(await fn());
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err);
        pushToast(msg, 'Error');
        console.error('Scenes commit failed', err);
      }
    },
    [applyState, pushToast],
  );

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
  const showRecordRow = recording.active || pending === null;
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

  const hotkeys = state.hotkey_label === null ? [] : state.hotkey_label.split(' + ');
  const camWaypointHotkeys =
    state.cam_waypoint_hotkey_label === null ? [] : state.cam_waypoint_hotkey_label.split(' + ');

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
  const resolveVehicle = async () => {
    const name = vehicleNameDraft.trim();
    if (name === '') return;
    try {
      // The call is a validation round-trip: it rejects for unknown/unkeyed
      // names. The returned key is intentionally not stored — scenes carry the
      // name and the backend resolves it when the checkpoint is applied.
      await api.resolveVehicleName(name);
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
  const resolveWeapon = async () => {
    const name = weaponNameDraft.trim();
    if (name === '') return;
    try {
      // The call is a validation round-trip: it rejects for unknown names and
      // for unique variants (the error names the base weapon to arm instead).
      // The returned hash is intentionally not stored — scenes carry the name
      // and the backend resolves it when the checkpoint is applied.
      await api.resolveWeaponName(name);
      commitSceneState({ weapon_name: name });
    } catch (err) {
      // The backend message is already actionable: unknown names say so, and
      // unique variants name the base weapon to arm instead. Surface it as-is.
      const msg = err instanceof Error ? err.message : String(err);
      pushToast(msg, 'Error');
      console.error('resolve_weapon_name failed', err);
    }
  };

  return (
    <>
      {state.listener_error !== null && (
        <div className="banner error">{state.listener_error}</div>
      )}
      {state.playback_error !== null && (
        <div className="banner error">{state.playback_error}</div>
      )}

      {/* ── Record a new scene ─────────────────────────────────────────── */}
      <RecordCard
        recording={recording}
        hasKerosene={hasKerosene}
        hasVicehook={hasVicehook}
        overlayOn={state.plugin_overlay_on}
        onToggleOverlay={on => void run(() => api.setPluginOverlay(on))}
        showRecordRow={showRecordRow}
        showTemplatePicker={showTemplatePicker}
        templateValue={templateValue}
        templateOptions={templateOptions}
        onSelectTemplate={index => void run(() => api.selectTemplate(index))}
        tpl={tpl}
        pendingExists={pending !== null}
        hotkeys={hotkeys}
        onStartFreecam={() => void run(() => api.startFreecamScene())}
        onGenerateOrbit={() => void run(() => api.generateFreecamOrbit(null, null, null))}
        busy={busy}
        onStart={() => void run(() => api.startRecording())}
        onStop={() => void run(() => api.stopRecording())}
      />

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
          onCaptureVehicle={() => void run(() => api.captureVehicle())}
          onClearState={() => void run(() => api.clearSceneState())}
          onSave={() =>
            void run(() =>
              api.saveScene(
                pendingName.trim(),
                categoryDraft,
                checkpointDraft,
                requiresDraft
                  .split(',')
                  .map(s => s.trim())
                  .filter(s => s !== ''),
              ),
            )
          }
          onDiscard={() => void run(() => api.discardPending())}
          onPreview={() => void run(() => api.previewPending())}
          onStopPreview={() => void run(() => api.stopPreview())}
          isFreecam={pending.category === 'Freecam'}
          onAddCamWaypoint={() => void run(() => api.addCamWaypoint())}
          camWaypointHotkeys={camWaypointHotkeys}
        />
      )}

      {/* ── Saved scenes ───────────────────────────────────────────────── */}
      <div className="subbar">
        <span className="meta-fine">{state.scenes.length} saved scenes</span>
        <span className="spacer" />
        <button
          type="button"
          className="btn small ghost"
          disabled={busy}
          title="Import a scene file someone shared with you — drop it in and it's ready to replay."
          onClick={() => {
            void run(() => api.importSceneDialog());
          }}
        >
          Import Scene…
        </button>
        <button
          type="button"
          className="btn small ghost"
          disabled={busy}
          title="Adds the bundled community reference scenes (if this build ships any) to the list below, alongside anything you've recorded yourself."
          onClick={() => {
            void run(() => api.installReferencePack());
          }}
        >
          Install Reference Scene Pack
        </button>
        <button
          type="button"
          className="btn small ghost"
          disabled={busy}
          title="Adds the bundled route files (if this build ships any) to the list below — world-space paths the closed-loop drive steers along, alongside anything you've recorded or scouted yourself."
          onClick={() => {
            void run(() => api.installRoutePack());
          }}
        >
          Install Route Pack
        </button>
      </div>

      {state.scenes.length === 0 ? (
        <EmptyNote>
          No scenes yet — record one above, or import/install one from the bar above.
        </EmptyNote>
      ) : (
        state.scenes.map((scene, i) => {
          // The resolved layer this scene runs on (what Start pins to) and its
          // display name — hoisted into consts so the narrowing survives into
          // the lookup callback (a property access wouldn't).
          const layer = scene.layer;
          const layerName =
            layer === null
              ? null
              : (state.runner.options.find(o => o.id === layer)?.display_name ?? layer);
          // Start is refused when the scene's layer isn't the one in effect and
          // that layer's folder isn't set up — offer the jump instead of letting
          // the user hit the refusal toast.
          const needsSetup =
            layer !== null && layer !== state.runner.auto && layerRoot(state.config, layer) === null;
          return (
            <SceneItem
              key={scene.name}
              scene={scene}
              selected={state.selected_scene === i}
              busy={busy}
              renaming={renamingScene === scene.name}
              renameDraft={renameDraft}
              layerName={layerName}
              needsSetup={needsSetup}
              onSetup={() =>
                focusAppSettings(FOCUS_CARDS.paths, layer !== null ? layerRow(layer) : null)
              }
              onSelect={() => {
                void run(() => api.selectScene(i));
              }}
              onDrive={() => {
                void run(() => api.driveScene(scene.name));
              }}
              onFly={() => {
                void run(() => api.flyScene(scene.name));
              }}
              onDelete={() => {
                if (!window.confirm(`Delete scene "${scene.name}"? This cannot be undone.`)) return;
                void run(() => api.deleteScene(i));
              }}
              onStartRename={() => startRename(scene.name)}
              onCommitRename={(newName) => commitRename(scene.name, newName)}
              onCancelRename={cancelRename}
              onRenameDraft={setRenameDraft}
            />
          );
        })
      )}

      {/* ── Fair-comparison fine print ───────────────────────────────────
          The Compare tab already warns reactively when two checked runs
          disagree; this is the proactive counterpart — the rules to keep in
          mind when recording or sharing a scene, so a comparison holds up
          before anyone checks two boxes. Collapsed by default; the head keeps
          the short version visible. */}
      <div
        className={fairOpen ? 'group-card' : 'group-card collapsed'}
        style={{
          marginTop: 12,
          padding: '10px 12px',
          border: '1px solid var(--glass-border)',
          borderRadius: 'var(--radius-sm)',
        }}
      >
        <div
          className="group-head clickable"
          role="button"
          tabIndex={0}
          aria-expanded={fairOpen ? 'true' : 'false'}
          onClick={() => setFairOpen(v => !v)}
          onKeyDown={e => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              setFairOpen(v => !v);
            }
          }}
        >
          <span className="caret" aria-hidden="true">
            <svg
              width="12"
              height="12"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2.6"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <polyline points="6 9 12 15 18 9" />
            </svg>
          </span>
          <h3>Fair comparison</h3>
          <span className="muted group-sub">same scene file · same checkpoint · same sensitivity &amp; FOV</span>
        </div>
        <div className="group-body">
          <p className="meta-fine" style={{ margin: '8px 0 6px' }}>
            A scene replays literal input, so it only lines up when everyone starts from the same
            place and plays with the same look settings. Before comparing two runs — yours across a
            settings change, or someone else's — make sure:
          </p>
          <p className="meta-fine" style={{ margin: '0 0 4px' }}>• Both started from the same saved location/checkpoint.</p>
          <p className="meta-fine" style={{ margin: '0 0 4px' }}>
            • Mouse sensitivity and FOV match, or neither changed since the scene was recorded.
          </p>
          <p className="meta-fine" style={{ margin: 0 }}>
            • Both use the same scene file — share the actual .vmacro.json rather than re-recording
            &ldquo;the same route&rdquo; and assuming it plays out identically.
          </p>
        </div>
      </div>
    </>
  );
}