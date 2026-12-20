/**
 * The Scenes tab: record a real driving/walkthrough lap once by hand, save
 * it, then pick it on the Dashboard to replay automatically for every later
 * benchmark run. Ports the egui `ui/scenes.rs` behavior onto the mockup's
 * markup — only existing globals.css classes, no native <select>.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { api, type AppConfig, type AppState, type Runner, type SceneRow, type SceneState } from '../lib/api';
import { useStore } from '../state';
import { fmtClock, fmtRecordedDate } from '../lib/format';
import { Dropdown, type DDOption } from '../components/Dropdown';
import { Pill } from '../components/Pill';
import { EmptyNote } from '../components/EmptyNote';
import { FOCUS_CARDS, FOCUS_ROWS, layerRow } from '../lib/focus';
import { SettingsLink } from '../components/SettingsLink';

/**
 * The install folder a layer's root slot points at (null when unset) —
 * mirrors `AppConfig::root_for` on the backend. A scene whose layer isn't
 * the one in effect needs that folder to relaunch; without it Start is
 * refused, so the row offers the jump to App settings → Paths instead.
 */
function layerRoot(config: AppConfig, runner: Runner): string | null {
  switch (runner) {
    case 'vodka':
      return config.vodka_root;
    case 'larpmorebetter':
      return config.larp_more_better_root;
    case 'larpcity':
      return config.larp_root;
  }
}

/** Number of placeholder density bars per scene row. */
const DENS_BARS = 26;

/**
 * Format a captured vehicle model key (decimal string) as hex for display.
 * A malformed key (not a valid integer string) falls back to the raw value
 * instead of throwing during render — the backend validates the key on load,
 * but a hand-edited scene file could still carry garbage, and a throw inside
 * render would take the whole tab down with the ErrorBoundary.
 */
export function vehicleKeyHex(key: string): string {
  try {
    return `0x${BigInt(key).toString(16)}`;
  } catch {
    return key;
  }
}

/**
 * Resolves the scene an in-progress rename should commit to, by its stable
 * `content_hash` identity rather than its (possibly stale) array index.
 * `undefined` means the scene is gone by commit time — the caller aborts
 * instead of renaming whatever now occupies its old slot. Exported as a pure
 * function so the "scene vanished mid-edit" abort path is unit-testable
 * without fighting React's unmount timing (the editor's row — keyed on the
 * same `content_hash` — disappears from the DOM the instant the scene is
 * gone, so there is no way to drive that path end-to-end through the UI).
 */
export function resolveRenamedScene(
  scenes: SceneRow[],
  contentHash: string,
): SceneRow | undefined {
  return scenes.find(s => s.content_hash === contentHash);
}

/**
 * Deterministic placeholder density strip. `SceneRow` carries no per-event
 * timestamps, so the bars are derived from a hash of the scene name — stable
 * across renders, different per scene. Heights are percentages of the 22px
 * `.dens` container.
 */
export function densBars(seed: string): number[] {
  let h = 2166136261;
  for (let i = 0; i < seed.length; i++) {
    h = Math.imul(h ^ seed.charCodeAt(i), 16777619);
  }
  const bars: number[] = [];
  for (let i = 0; i < DENS_BARS; i++) {
    h = Math.imul(h ^ (h >>> 15), 2246822507);
    h ^= h >>> 13;
    bars.push(16 + (Math.abs(h) % 85));
  }
  return bars;
}

function SceneItem({
  scene,
  selected,
  busy,
  renaming,
  renameDraft,
  layerName,
  needsSetup,
  onSetup,
  onSelect,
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
  onDelete: () => void;
  onStartRename: () => void;
  onCommitRename: (newName: string) => void;
  onCancelRename: () => void;
  onRenameDraft: (value: string) => void;
}) {
  const bars = densBars(scene.name);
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
              style={{ minWidth: 0, width: 230, padding: '4px 9px', fontSize: 13 }}
            />
          ) : (
            <>
              {scene.name}
              {scene.category !== '' && (
                <span style={{ marginLeft: 8 }}>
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
        {(scene.starting_checkpoint !== '' || scene.requires_mods.length > 0 || layerName !== null) && (
          <div className="row" style={{ marginTop: 6, gap: 6 }}>
            {scene.starting_checkpoint !== '' && (
              <Pill tone="accent">Starts at: {scene.starting_checkpoint}</Pill>
            )}
            {scene.requires_mods.map((m, i) => (
              <Pill key={`${i}:${m}`} tone="warn">Requires {m}</Pill>
            ))}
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

  // Inline scene rename: which row is being edited and its draft. Keyed by
  // the scene's `content_hash` — a stable identity independent of its
  // position in `state.scenes` — rather than its array index, so a reorder
  // or mutation mid-edit (a pending-scene refresh, a save/import inserting at
  // the front, a delete shifting everything after it) can't make a commit
  // land on the wrong row. `content_hash` survives a rename (it hashes only
  // the timed macro data, not the name), so resolving by it at commit time
  // always finds the scene that was actually being edited, wherever it now
  // sits in the array.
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
  const startRename = (contentHash: string, currentName: string) => {
    renameSessionRef.current = contentHash;
    setRenamingScene(contentHash);
    setRenameDraft(currentName);
  };
  const commitRename = (contentHash: string, newName: string) => {
    // The browser fires `blur` when the editor unmounts after an Enter/Escape
    // commit; the ref (not state) makes this guard immune to a stale closure,
    // so the trailing blur is a no-op instead of a second rename.
    if (renameSessionRef.current !== contentHash) return;
    renameSessionRef.current = null;
    setRenamingScene(null);
    // Resolve the scene by its stable identity at commit time, not by the
    // index it had when the edit started — the array may have reordered or
    // mutated since (a pending-scene refresh, a save/import unshifting a new
    // scene, a delete). A scene that vanished mid-edit (deleted elsewhere)
    // aborts the rename instead of silently renaming whatever now sits where
    // it used to.
    const scene = resolveRenamedScene(state.scenes, contentHash);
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
      // Command-level `Err` rejects the invoke — point at the manual path.
      pushToast(`Couldn't resolve '${name}' — spawn it in Kerosene and Capture Vehicle instead.`, 'Error');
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
      <div className="card">
        <div className="row">
          <h3 style={{ margin: 0 }}>Record a new scene</h3>
          <span className="spacer" />
          {recording.active ? (
            <span className="rec-hero recording">
              <span className="dot" />
              Recording… {fmtClock(recording.elapsed_s)}, {recording.event_count} events
            </span>
          ) : (
            <span className="rec-hero">
              <span className="dot" />
              Ready to record
            </span>
          )}
        </div>
        <p className="desc" style={{ marginTop: 8 }}>
          Stage the scene first —{' '}
          {hasKerosene
            ? "open Kerosene's menu (its hotkey, F7 or F6 depending on your build), spawn a vehicle, equip weapons, flip on god mode, then close the menu so none of that navigation is captured."
            : "spawn a vehicle, equip weapons, flip on god mode via your trainer's own menu, then close the menu so none of that navigation is captured."}
          {' '}Press <b style={{ color: 'var(--accent2)' }}>Start Recording</b>: every key
          press, mouse move and click from that point on is captured with its timing and
          replayed exactly the same way on every benchmark run, so repeated runs compare
          like for like.
        </p>
        <div className="cap-strip">
          <span className="cap-chip">Key Presses</span>
          <span className="cap-chip">Mouse Movement</span>
          <span className="cap-chip">Click Timing</span>
          <span className="meta-fine">
            captured with millisecond timing · replayed identically on every run
          </span>
        </div>
        {hasVicehook && (
          <label
            className="row"
            style={{ marginTop: 12, gap: 8, cursor: 'pointer' }}
            title="A small on-screen readout of your current coordinates, from ViceBenchNatives — handy while walking/driving to a scene's start spot."
          >
            <input
              type="checkbox"
              checked={state.plugin_overlay_on}
              onChange={e => {
                void run(() => api.setPluginOverlay(e.target.checked));
              }}
            />
            Show position overlay in-game
          </label>
        )}
        {showRecordRow && (
          <div className="row" style={{ marginTop: 12 }}>
            {showTemplatePicker && (
              <label className="field">
                Start from template:
                <Dropdown
                  value={templateValue}
                  options={templateOptions}
                  ariaLabel="Start from template"
                  onChange={v => {
                    const index = v === '' ? null : Number(v);
                    void run(() => api.selectTemplate(index));
                  }}
                />
              </label>
            )}
            <span className="spacer" />
            {recording.active ? (
              <button
                type="button"
                className="btn danger"
                disabled={busy}
                onClick={() => {
                  void run(() => api.stopRecording());
                }}
              >
                ■ Stop & Save
              </button>
            ) : pending === null ? (
              <button
                type="button"
                className="btn primary"
                disabled={busy}
                onClick={() => {
                  void run(() => api.startRecording());
                }}
              >
                ● Start Recording
              </button>
            ) : null}
          </div>
        )}
        {showTemplatePicker && tpl !== null && (
          <div
            style={{
              marginTop: 12,
              padding: '10px 12px',
              borderRadius: 'var(--radius-sm)',
              border: '1px solid color-mix(in srgb, var(--accent) 35%, transparent)',
              background: 'color-mix(in srgb, var(--accent) 7%, transparent)',
            }}
          >
            <p className="desc" style={{ margin: 0 }}>{tpl.targets}</p>
            <ol className="desc" style={{ margin: '8px 0 0', paddingLeft: 20 }}>
              {tpl.checklist.map((step, i) => (
                <li key={`${i}:${step}`}>{step}</li>
              ))}
            </ol>
            {tpl.requires.length > 0 && (
              <div className="row" style={{ marginTop: 8, gap: 6 }}>
                {tpl.requires.map((r, i) => (
                  <Pill key={`${i}:${r}`} tone="warn">Requires {r}</Pill>
                ))}
              </div>
            )}
            <div className="meta-fine" style={{ marginTop: 8 }}>
              Do the setup above first, then Start recording (or press the hotkey) and perform it.
            </div>
          </div>
        )}
        {hotkeys.length > 0 && (
          <div className="hotkey-line">
            <span>Hotkey</span>
            {hotkeys.map((k, i) => (
              <span key={`${i}:${k}`} style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                {i > 0 && <span>+</span>}
                <kbd>{k}</kbd>
              </span>
            ))}
            <span>start/stop from anywhere — no need to switch back to this window.</span>
          </div>
        )}
      </div>

      {/* ── Pending scene: recorded but not saved yet ──────────────────── */}
      {pending !== null && (
        <div className="card">
          <div className="row">
            <h3 style={{ margin: 0 }}>Pending scene</h3>
            <span className="spacer" />
            <span className="meta-fine">
              {pending.event_count} events · {fmtClock(pending.duration_s)}
              {pending.category !== '' ? ` · ${pending.category}` : ''}
            </span>
          </div>

          <div className="row" style={{ marginTop: 12 }}>
            <label className="field">
              Scene name
              <input
                type="text"
                value={pendingName}
                onChange={e => setPendingName(e.target.value)}
                placeholder="e.g. Downtown Cruise"
                disabled={busy}
              />
            </label>
            <span className="meta-fine" style={{ alignSelf: 'flex-end' }}>
              {Math.round(pending.duration_s)}s · {pending.event_count} events
            </span>
          </div>

          <div className="row" style={{ marginTop: 10 }}>
            <label className="field">
              Category (optional)
              <input
                type="text"
                value={categoryDraft}
                onChange={e => setCategoryDraft(e.target.value)}
                placeholder="e.g. Driving, Mayhem, Crowd"
                disabled={busy}
              />
            </label>
          </div>

          {/* Surfaced out of the collapsed "Advanced setup" group: the
              checkpoint is the one field that decides whether a later run
              matches, so it shouldn't hide behind a disclosure. */}
          <label
            className="field"
            style={{ marginTop: 10 }}
            title={
              'What has to be true right before you press Start, so a later run — yours or someone else\'s — matches. A short recipe for anything "Starting state" below doesn\'t capture.'
            }
          >
            Starting checkpoint
            <input
              type="text"
              value={checkpointDraft}
              onChange={e => setCheckpointDraft(e.target.value)}
              placeholder="e.g. Kerosene bookmark: Highway Loop Start"
              disabled={busy}
              style={{ width: '100%', minWidth: 0 }}
            />
          </label>

          <div
            className={advancedOpen ? 'group-card' : 'group-card collapsed'}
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
              aria-expanded={advancedOpen ? 'true' : 'false'}
              onClick={() => setAdvancedOpen(o => !o)}
              onKeyDown={e => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault();
                  setAdvancedOpen(o => !o);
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
              <h3>Advanced setup</h3>
            </div>
            <div className="group-body">
              <label
                className="field"
                style={{ marginTop: 10 }}
                title="Third-party tools a later run of this scene depends on. Comma-separated — shown to anyone who loads this scene."
              >
                Requires
                <input
                  type="text"
                  value={requiresDraft}
                  onChange={e => setRequiresDraft(e.target.value)}
                  placeholder="e.g. Kerosene"
                  disabled={busy}
                  style={{ width: '100%', minWidth: 0 }}
                />
              </label>

              <div style={{ marginTop: 12 }}>
                <div className="muted" style={{ fontSize: 11.5 }}>Starting state</div>
                <p className="desc" style={{ margin: '5px 0 0' }}>
                  Capture what you just set up so this scene applies it automatically next
                  run, instead of needing it redone by hand every time.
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
                  onClick={() => {
                    void run(() => api.captureSceneState());
                  }}
                >
                  Capture All
                </button>
                <button
                  type="button"
                  className="btn small ghost"
                  disabled={busy || !hasVicehook}
                  title={hasVicehook ? 'Stand where this scene should start, then click this.' : undefined}
                  onClick={() => {
                    void run(() => api.capturePosition());
                  }}
                >
                  Capture Position
                </button>
                <button
                  type="button"
                  className="btn small ghost"
                  disabled={busy || !hasVicehook}
                  title={hasVicehook ? 'Equip the weapon this scene should start with, then click this.' : undefined}
                  onClick={() => {
                    void run(() => api.captureWeapon());
                  }}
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
                  onClick={() => {
                    void run(() => api.captureVehicle());
                  }}
                >
                  Capture Vehicle
                </button>
                <button
                  type="button"
                  className="btn small ghost"
                  disabled={busy || sceneState === null}
                  title="Clears everything captured here for this scene."
                  onClick={() => {
                    void run(() => api.clearSceneState());
                  }}
                >
                  Clear
                </button>
              </div>

              {/* Visible prompts replace the old tooltip-only hints: a disabled
                  button with a hover-only reason is a dead end — the prompt sits
                  next to the buttons and deep-links to the exact row to fill. */}
              {!hasVicehook && (
                <p className="meta-fine" style={{ marginTop: 8 }}>
                  Capture Position and Capture Weapon need the ViceBenchNatives plugin dir —{' '}
                  <SettingsLink card={FOCUS_CARDS.paths} row={FOCUS_ROWS.natives}>
                    set it in App settings
                  </SettingsLink>
                  .
                </p>
              )}
              {!hasKerosene && (
                <p className="meta-fine" style={{ marginTop: 8 }}>
                  Capture Vehicle needs a Kerosene addon dir —{' '}
                  <SettingsLink card={FOCUS_CARDS.paths} row={FOCUS_ROWS.kerosene}>
                    set it in App settings
                  </SettingsLink>
                  .
                </p>
              )}

              {sceneState !== null && (
                <>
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
                  <div className="row" style={{ marginTop: 10, gap: 8 }}>
                    <label className="field">
                      Vehicle name
                      <input
                        type="text"
                        value={vehicleNameDraft}
                        onChange={e => setVehicleNameDraft(e.target.value)}
                        onKeyDown={e => {
                          if (e.key === 'Enter') void resolveVehicle();
                        }}
                        placeholder="e.g. Sports Coupe — or Capture Vehicle"
                        disabled={busy}
                        style={{ minWidth: 180 }}
                      />
                    </label>
                    <button
                      type="button"
                      className="btn small ghost"
                      disabled={busy || vehicleNameDraft.trim() === ''}
                      title="Resolve the name to its model key via the vehicle catalog."
                      onClick={() => {
                        void resolveVehicle();
                      }}
                    >
                      Resolve
                    </button>
                  </div>
                  <div className="row" style={{ marginTop: 10, gap: 8 }}>
                    <label className="field">
                      Weapon name
                      <input
                        type="text"
                        value={weaponNameDraft}
                        onChange={e => setWeaponNameDraft(e.target.value)}
                        onKeyDown={e => {
                          if (e.key === 'Enter') void resolveWeapon();
                        }}
                        placeholder="e.g. Duke 1922 — or Capture Weapon"
                        disabled={busy}
                        style={{ minWidth: 180 }}
                      />
                    </label>
                    <button
                      type="button"
                      className="btn small ghost"
                      disabled={busy || weaponNameDraft.trim() === ''}
                      title="Resolve the name to its item-catalog hash via the weapon catalog."
                      onClick={() => {
                        void resolveWeapon();
                      }}
                    >
                      Resolve
                    </button>
                  </div>
                  <div className="row" style={{ marginTop: 10, gap: 12 }}>
                    <label className="field">
                      Weather id
                      <input
                        type="text"
                        value={weatherDraft}
                        onChange={e => setWeatherDraft(e.target.value)}
                        onBlur={() => {
                          commitSceneState({ weather: weatherDraft });
                        }}
                        placeholder="e.g. am_clear — optional"
                        disabled={busy}
                        style={{ minWidth: 140 }}
                      />
                    </label>
                    <label className="row" style={{ gap: 8, cursor: 'pointer' }}>
                      <input
                        type="checkbox"
                        checked={frozenDraft}
                        disabled={busy}
                        onChange={e => {
                          setFrozenDraft(e.target.checked);
                          commitSceneState({ weather_frozen: e.target.checked });
                        }}
                      />
                      Frozen
                    </label>
                    <label className="row" style={{ gap: 8, cursor: 'pointer' }}>
                      <input
                        type="checkbox"
                        checked={wantedDraft}
                        disabled={busy}
                        onChange={e => {
                          setWantedDraft(e.target.checked);
                          commitSceneState({ clear_wanted_level: e.target.checked });
                        }}
                      />
                      Clear wanted level
                    </label>
                    <label
                      className="row"
                      style={{ gap: 8, cursor: 'pointer' }}
                      title={
                        'Set by hand — there\'s no way to read this back from \'coming soon\', so "Capture" can\'t fill it in for you.'
                      }
                    >
                      <input
                        type="checkbox"
                        checked={godDraft}
                        disabled={busy}
                        onChange={e => {
                          setGodDraft(e.target.checked);
                          commitSceneState({ invincible: e.target.checked });
                        }}
                      />
                      God mode
                    </label>
                  </div>
                </>
              )}
            </div>
          </div>

          <div className="row" style={{ marginTop: 12, gap: 8 }}>
            <button
              type="button"
              className="btn primary"
              disabled={busy || pendingName.trim() === ''}
              onClick={() => {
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
                );
              }}
            >
              Save Scene
            </button>
            <button
              type="button"
              className="btn danger"
              disabled={busy}
              onClick={() => {
                void run(() => api.discardPending());
              }}
            >
              Discard
            </button>
            {playing ? (
              <button
                type="button"
                className="btn"
                disabled={busy}
                onClick={() => {
                  void run(() => api.stopPreview());
                }}
              >
                ■ Stop Preview
              </button>
            ) : (
              <button
                type="button"
                className="btn"
                disabled={busy}
                onClick={() => {
                  void run(() => api.previewPending());
                }}
              >
                ▶ Preview
              </button>
            )}
            {pendingName.trim() === '' && (
              <span className="meta-fine" style={{ color: 'var(--warn)' }}>
                Name it before saving.
              </span>
            )}
          </div>
        </div>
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
      </div>

      {state.scenes.length === 0 ? (
        <EmptyNote>No scenes yet — record one above.</EmptyNote>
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
              key={scene.content_hash}
              scene={scene}
              selected={state.selected_scene === i}
              busy={busy}
              renaming={renamingScene === scene.content_hash}
              renameDraft={renameDraft}
              layerName={layerName}
              needsSetup={needsSetup}
              onSetup={() =>
                focusAppSettings(FOCUS_CARDS.paths, layer !== null ? layerRow(layer) : null)
              }
              onSelect={() => {
                void run(() => api.selectScene(i));
              }}
              onDelete={() => {
                if (!window.confirm(`Delete scene "${scene.name}"? This cannot be undone.`)) return;
                void run(() => api.deleteScene(i));
              }}
              onStartRename={() => startRename(scene.content_hash, scene.name)}
              onCommitRename={(newName) => commitRename(scene.content_hash, newName)}
              onCancelRename={cancelRename}
              onRenameDraft={setRenameDraft}
            />
          );
        })
      )}
    </>
  );
}