/**
 * App settings — the React port of the egui `ui/app_settings.rs` tab.
 *
 * Cards: hardware snapshot, runner pick, configurable paths, companion
 * plugins (auto-detect + one-click install), frame timing & hitches / run
 * defaults, then a save subbar that only appears once the draft differs from
 * the saved config, pinned to the bottom of the scrollport so it stays
 * reachable on the long form. Everything except the runner pick is edited
 * in a LOCAL copy of `AppConfig` (Browse dialogs and inputs mutate the copy);
 * "Save App Settings" sends the whole copy in one `save_app_config` call,
 * which replicates the old `apply_and_save` sequence on the backend
 * (re-resolve the layer, persist, re-probe, reload settings.ini, notify).
 * The runner pick is the one field applied immediately via `set_runner_pick`.
 *
 * The companion-plugins card is the one card that isn't part of the draft:
 * `plugin_status` is local-only (refreshed on mount and after each install),
 * and `install_companion_plugin` downloads a plugin off the main thread, then
 * mirrors the backend's plugin-dir fill-in into the draft without discarding
 * other unsaved edits.
 *
 * Uses only existing globals.css classes (`.card`, `.kv`, `.path-wrap`,
 * `.statgrid`, `.tile`, `.btn`, `.subbar`, `.meta-fine`, `.dd` via the
 * themed Dropdown) and the shared `Pill` component — no new CSS, no native
 * `<select>`, no jarring motion.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import type { ReactElement } from 'react';
import {
  api,
  type AdapterRow,
  type AppConfig,
  type AppState,
  type CompanionPluginStatus,
  type ContractCheckReport,
  type FrameSourceKind,
  type HudCorner,
  type HudTileId,
  type KeroseneStatus,
  type Runner,
} from '../lib/api';
import { useStore } from '../state';
import { Dropdown, type DDOption } from '../components/Dropdown';
import { Pill } from '../components/Pill';
import { DonateLink } from '../components/DonateLink';
import { FOCUS_CARDS, FOCUS_PLUGIN_ROWS, FOCUS_ROWS } from '../lib/focus';
import { SettingsLink } from '../components/SettingsLink';
import { mbToGb } from '../lib/format';

// ── Row primitives (existing `.kv` grid: key / val / about) ──────────────

/** A path field: text input + a "Browse…" button inside `.path-wrap`.
 * `rowId` marks the row as a deep-link target (see lib/focus's FOCUS_ROWS);
 * rows without one are never jumped to. */
function PathRow(props: {
  label: string;
  about: string;
  value: string;
  placeholder?: string;
  rowId?: string;
  onInput: (value: string) => void;
  onBrowse: () => void;
}): ReactElement {
  return (
    <div className="kv" data-focus-row={props.rowId}>
      <span className="key">{props.label}</span>
      <span className="val">
        <span className="path-wrap">
          <input
            type="text"
            value={props.value}
            placeholder={props.placeholder}
            onChange={e => props.onInput(e.target.value)}
          />
          <button type="button" className="btn small ghost" onClick={props.onBrowse}>
            Browse…
          </button>
        </span>
      </span>
      <span className="about">{props.about}</span>
    </div>
  );
}

/**
 * A numeric field with a unit suffix (`.meta-fine`), clamped to its range.
 *
 * The raw text lives in local state so typing is never clamped mid-keystroke
 * (e.g. "0.5" in a min-1 field, or clearing the field to retype). The parsed +
 * clamped number is committed on blur or Enter; an empty/invalid draft reverts
 * to the last committed value. Re-syncs from the prop when the committed value
 * changes from outside (a config refresh) — but ONLY while there is no
 * in-progress edit to protect: the `editing` ref is set on the first keystroke
 * and cleared on commit, so an external refresh that lands mid-edit can't wipe
 * the text the user is still typing (the parent's `dirty` ref only flips on
 * commit, so it can't guard this window on its own).
 */
function NumberRow(props: {
  label: string;
  about: string;
  value: number;
  min: number;
  max: number;
  step: number;
  suffix: string;
  onInput: (value: number) => void;
}): ReactElement {
  const [draft, setDraft] = useState(() => String(props.value));
  // True while the user has typed something not yet committed. While true, an
  // external change to `props.value` must not clobber the in-progress text.
  const editing = useRef(false);

  // Re-sync the text when the committed value changes externally — unless the
  // user is mid-edit, in which case their draft wins until they commit.
  useEffect(() => {
    if (!editing.current) setDraft(String(props.value));
  }, [props.value]);

  const commit = () => {
    editing.current = false;
    const text = draft.trim();
    if (text === '') {
      setDraft(String(props.value)); // empty → revert to last committed value
      return;
    }
    const n = Number(text);
    if (!Number.isFinite(n)) {
      setDraft(String(props.value)); // invalid → revert
      return;
    }
    const clamped = Math.min(props.max, Math.max(props.min, n));
    setDraft(String(clamped));
    // Only commit when the value actually changed — prevents silent rewrites
    // when the user focuses and blurs without editing (e.g. a rounded minute
    // display like "2" for 90 s would commit 120 s).
    if (clamped !== props.value) {
      props.onInput(clamped);
    }
  };

  return (
    <div className="kv">
      <span className="key">{props.label}</span>
      <span className="val">
        <span className="path-wrap">
          <input
            type="number"
            value={draft}
            min={props.min}
            max={props.max}
            step={props.step}
            style={{ maxWidth: 150 }}
            onChange={e => {
              editing.current = true;
              setDraft(e.target.value);
            }}
            onBlur={commit}
            onKeyDown={e => {
              if (e.key === 'Enter') commit();
            }}
          />
          <span className="meta-fine">{props.suffix}</span>
        </span>
      </span>
      <span className="about">{props.about}</span>
    </div>
  );
}

/** A plain text field (no browse) — used for the PresentMon command and hotkey. */
function TextRow(props: {
  label: string;
  about: string;
  value: string;
  placeholder?: string;
  onInput: (value: string) => void;
}): ReactElement {
  return (
    <div className="kv">
      <span className="key">{props.label}</span>
      <span className="val">
        <input
          type="text"
          value={props.value}
          placeholder={props.placeholder}
          onChange={e => props.onInput(e.target.value)}
        />
      </span>
      <span className="about">{props.about}</span>
    </div>
  );
}

/** The HUD's stat tiles: labels + blurbs for the settings card. The HUD
 * itself renders the same labels (see hud.tsx). */
const HUD_TILE_META: Record<HudTileId, { label: string; about: string }> = {
  Fps: { label: 'FPS', about: 'The big FPS headline above the frametime graph.' },
  Frame: { label: 'Frame time', about: 'Average frame time in milliseconds.' },
  Cpu: { label: 'CPU', about: "CPU use of 'coming soon'." },
  Vram: { label: 'VRAM', about: 'Video memory used by the selected GPU.' },
  Ram: { label: 'RAM', about: "Memory used by 'coming soon'." },
  Hitches: { label: 'Hitches', about: 'Hitches detected so far in the run.' },
};

/** The two companion plugins, in install order. */
const PLUGIN_ROWS: { id: 'natives' | 'control'; name: string; blurb: string }[] = [
  {
    id: 'natives',
    name: 'ViceBenchNatives',
    blurb: 'Lets scenes auto-apply their starting position, weather and wanted level.',
  },
  {
    id: 'control',
    name: 'ViceBenchControl',
    blurb: 'Captures and respawns a Kerosene-spawned vehicle. Needs Kerosene.asi next to it.',
  },
];

/** Layer id → display name, mirroring `Runner::display_name` for the
 * contract-check card's headline — the wire carries the id only. */
const RUNNER_NAMES: Record<Runner, string> = {
  vodka: 'VODKA',
  larpmorebetter: 'larp-more-better',
  larpcity: 'LARPCity',
};

export function AppSettings() {
  const { state, applyState, pushToast, focus, clearFocus } = useStore();

  // Local editable copy of the config. Seeded from `state.config`; re-synced
  // when the backend config changes — unless the user has unsaved edits, in
  // which case the copy wins so Browse/input work isn't clobbered.
  const [draft, setDraft] = useState<AppConfig | null>(() => state?.config ?? null);
  const [adapters, setAdapters] = useState<AdapterRow[]>([]);
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  const dirty = useRef(false);
  /** State mirror of `dirty` so the save subbar can gate on unsaved edits —
   * the bar only renders while there's something to save, and shows an
   * "Unsaved changes" chip. The ref alone doesn't re-render. */
  const [unsaved, setUnsaved] = useState(false);

  // Companion-plugin status card: local-only status (no network), refreshed
  // on mount and after each install. `installing` tracks which plugin's
  // download is in flight ('all' for the bundled install-both) so only its
  // button shows the busy label.
  const [pluginStatus, setPluginStatus] = useState<CompanionPluginStatus | null>(null);
  const [installing, setInstalling] = useState<'natives' | 'control' | 'all' | null>(null);

  // Kerosene — the third-party mod loader the vehicle spawn rides on. Same
  // local-only status pattern as the companion plugins (refreshed on mount and
  // after each install); the backend pins the release and SHA-256-checks the
  // zip before writing anything, so the button only triggers it.
  const [keroseneStatus, setKeroseneStatus] = useState<KeroseneStatus | null>(null);
  const [installingKerosene, setInstallingKerosene] = useState(false);

  const refreshKeroseneStatus = useCallback(() => {
    api
      .keroseneStatus()
      .then(setKeroseneStatus)
      .catch(err => {
        // Command-level `Err` never reaches the telemetry toast slot, so
        // surface it here — otherwise the Kerosene row silently stays blank.
        console.error('kerosene_status failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      });
  }, [pushToast]);

  const refreshPluginStatus = useCallback(() => {
    api
      .pluginStatus()
      .then(setPluginStatus)
      .catch(err => {
        // Command-level `Err` never reaches the telemetry toast slot, so
        // surface it here - otherwise the status card silently stays blank.
        console.error('plugin_status failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      });
  }, [pushToast]);

  // Contract-drift diagnostic: local-only, read-only status over the
  // install folder of the layer in effect (refreshed on mount and on
  // demand, like the plugin status). The backend probes the pinned
  // contract constants, so nothing here can drift from what it checks.
  const [contractReport, setContractReport] = useState<ContractCheckReport | null>(null);

  const refreshContractReport = useCallback(() => {
    api
      .checkContracts()
      .then(setContractReport)
      .catch(err => {
        // Command-level `Err` never reaches the telemetry toast slot, so
        // surface it here — otherwise the card silently stays blank.
        console.error('check_contracts failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      });
  }, [pushToast]);

  useEffect(() => {
    refreshPluginStatus();
    refreshKeroseneStatus();
    refreshContractReport();
  }, [refreshPluginStatus, refreshKeroseneStatus, refreshContractReport]);

  // GPU adapter list for the VRAM adapter picker (loaded once).
  useEffect(() => {
    let cancelled = false;
    api
      .listAdapters()
      .then(adapters => {
        if (!cancelled) setAdapters(adapters);
      })
      .catch(err => {
        // Command-level `Err` never reaches the telemetry toast slot, so
        // surface it here or the picker silently stays empty.
        console.error('list_adapters failed', err);
        if (!cancelled) pushToast(err instanceof Error ? err.message : String(err), 'Error');
      });
    return () => {
      cancelled = true;
    };
  }, [pushToast]);

  // Re-sync the editable copy when the backend config changes.
  const config = state?.config ?? null;
  useEffect(() => {
    if (config === null) return;
    setDraft(prev => (prev === null || !dirty.current ? config : prev));
  }, [config]);

  // Deep-link consumption: when a focus target is pending (some "in App
  // settings" reference was clicked, possibly from another tab), scroll to the
  // target card, flash it once, focus the target row's input, then clear the
  // target. If the card isn't rendered yet, the target stays pending and this
  // effect re-fires once it appears.
  useEffect(() => {
    if (focus === null) return;
    const card = document.querySelector<HTMLElement>(`[data-focus-card="${focus.card}"]`);
    if (card === null) return;
    card.scrollIntoView({ behavior: 'smooth', block: 'start' });
    // Restart the one-shot flash even when re-jumping to the same card: drop
    // the class, force a reflow, re-add it.
    card.classList.remove('focus-flash');
    void card.offsetWidth;
    card.classList.add('focus-flash');
    if (focus.row !== null) {
      const row = card.querySelector<HTMLElement>(`[data-focus-row="${focus.row}"]`);
      row?.querySelector('input')?.focus();
    }
    clearFocus();
  }, [focus, clearFocus]);

  const patch = useCallback((partial: Partial<AppConfig>) => {
    dirty.current = true;
    setUnsaved(true);
    setDraft(prev => (prev ? { ...prev, ...partial } : prev));
  }, []);

  /** Run one mutation command, then apply the fresh AppState it returns. */
  const run = useCallback(
    async (fn: () => Promise<AppState>): Promise<boolean> => {
      // Synchronous re-entry guard: the `busy` state lags a click by a render,
      // so a second click in the same frame would slip past it. The ref flips on
      // immediately, so only the first click proceeds.
      if (busyRef.current) return false;
      busyRef.current = true;
      setBusy(true);
      try {
        applyState(await fn());
        return true;
      } catch (err) {
        // Command-level `Err` rejects `invoke` and never reaches the telemetry
        // toast slot, so surface it here — otherwise the failure is silent.
        console.error('App settings command failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
        return false;
      } finally {
        busyRef.current = false;
        setBusy(false);
      }
    },
    [applyState, pushToast],
  );

  /**
   * Downloads + installs one companion plugin from the latest release, then
   * mirrors the backend's plugin-dir fill-in into the draft. Same synchronous
   * re-entry guard as `run` (shared busyRef: install and save can't overlap).
   * The draft merge keeps other unsaved edits alive — `dirty` stays as it was,
   * so a fresh config re-sync doesn't clobber them.
   */
  const installPlugin = useCallback(
    async (plugin: 'natives' | 'control') => {
      if (busyRef.current) return;
      busyRef.current = true;
      setBusy(true);
      setInstalling(plugin);
      try {
        const fresh = await api.installCompanionPlugin(plugin);
        applyState(fresh);
        // The backend just set (and persisted) the plugin-dir field this
        // plugin fills in; show it in the Paths rows immediately.
        setDraft(prev =>
          prev
            ? {
                ...prev,
                vicehook_plugin_dir: fresh.config.vicehook_plugin_dir,
                kerosene_addon_dir: fresh.config.kerosene_addon_dir,
              }
            : prev,
        );
        refreshPluginStatus();
      } catch (err) {
        // Command-level `Err` rejects `invoke` and never reaches the telemetry
        // toast slot, so surface it here — otherwise the failure is silent.
        console.error('install_companion_plugin failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      } finally {
        busyRef.current = false;
        setBusy(false);
        setInstalling(null);
      }
    },
    [applyState, pushToast, refreshPluginStatus],
  );

  /**
   * Installs BOTH companion plugins in one click (the bundled fast path).
   * Same re-entry guard and draft merge as `installPlugin`; the backend's
   * summary notify (0/1/2 failures → Info/Warn/Error) arrives as a telemetry
   * toast, so no extra toast is pushed here — only command-level `Err`
   * (busy / no game dir) is surfaced.
   */
  const installAllPlugins = useCallback(async () => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    setInstalling('all');
    try {
      const fresh = await api.installAllCompanionPlugins();
      applyState(fresh);
      setDraft(prev =>
        prev
          ? {
              ...prev,
              vicehook_plugin_dir: fresh.config.vicehook_plugin_dir,
              kerosene_addon_dir: fresh.config.kerosene_addon_dir,
            }
          : prev,
      );
      refreshPluginStatus();
    } catch (err) {
      console.error('install_all_companion_plugins failed', err);
      pushToast(err instanceof Error ? err.message : String(err), 'Error');
    } finally {
      busyRef.current = false;
      setBusy(false);
      setInstalling(null);
    }
  }, [applyState, pushToast, refreshPluginStatus]);

  /**
   * Downloads + installs Kerosene (the pinned larp zip) into the native mods
   * folder. Same re-entry guard as the plugin installs. No draft merge: Kerosene
   * installs straight into the native mods folder and fills no config field, so
   * only the status row needs refreshing afterwards.
   */
  const installKerosene = useCallback(async () => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    setInstallingKerosene(true);
    try {
      const fresh = await api.installKerosene();
      applyState(fresh);
      refreshKeroseneStatus();
    } catch (err) {
      // Command-level `Err` rejects `invoke` and never reaches the telemetry
      // toast slot, so surface it here — otherwise the failure is silent.
      console.error('install_kerosene failed', err);
      pushToast(err instanceof Error ? err.message : String(err), 'Error');
    } finally {
      busyRef.current = false;
      setBusy(false);
      setInstallingKerosene(false);
    }
  }, [applyState, pushToast, refreshKeroseneStatus]);

  if (state === null || draft === null) return null;

  const hw = state.hardware;
  const autoName =
    state.runner.auto !== null
      ? state.runner.options.find(o => o.id === state.runner.auto)?.display_name ?? null
      : null;

  const runnerOptions: DDOption[] = [
    { value: '', label: 'Auto-detect' },
    ...state.runner.options.map(o => ({ value: o.id, label: o.display_name })),
  ];

  // "Auto-detect" (value '') mirrors the runner picker's pattern: picking it
  // turns `auto_detect_vram_adapter` back on and clears the pinned index back
  // to 0 ("no explicit choice" — `App::new`'s auto-pick condition), so the
  // largest-VRAM adapter is probed again at the next launch. Picking any
  // other adapter turns auto-detect off, same as it always has.
  const adapterOptions: DDOption[] = [
    { value: '', label: 'Auto-detect' },
    ...(adapters.length > 0
      ? adapters.map(a => ({ value: String(a.index), label: `${a.name} (${a.dedicated_vram_mb} MB)` }))
      : [{ value: String(draft.vram_adapter_index), label: 'Default adapter' }]),
  ];

  // The frame source has no setter command — the backend derives it from
  // whether the PresentMon exe is set (metrics.rs `ensure_frame_source`).
  // The dropdown reflects the DRAFT config so clearing the exe shows up
  // immediately: choosing "Window caption" clears the exe, and choosing
  // "PresentMon" with no exe set is a no-op (the about text points at the
  // Paths card).
  const frameSource: FrameSourceKind =
    draft.presentmon_exe !== null && draft.presentmon_exe.trim() !== '' ? 'PresentMon' : 'WindowCaption';

  const pickFolderInto = (set: (value: string) => void) => {
    void api
      .pickFolder()
      .then(p => {
        if (p !== null) set(p);
      })
      .catch(err => {
        // Command-level `Err` never reaches the telemetry toast slot, so
        // surface it here — otherwise Browse… silently does nothing.
        console.error('pick_folder failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      });
  };

  const pickFileInto = (set: (value: string) => void) => {
    void api
      .pickFile()
      .then(p => {
        if (p !== null) set(p);
      })
      .catch(err => {
        // Command-level `Err` never reaches the telemetry toast slot, so
        // surface it here — otherwise Browse… silently does nothing.
        console.error('pick_file failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      });
  };

  // ── HUD overlay customization helpers (draft-side only; nothing is sent
  // until "Save App Settings") ─────────────────────────────────────────────

  /** Swap a tile with its neighbour in the arrangement. */
  const moveTile = (index: number, delta: number) => {
    const tiles = draft.hud.tiles;
    const target = index + delta;
    if (target < 0 || target >= tiles.length) return;
    const next = tiles.slice();
    [next[index], next[target]] = [next[target], next[index]];
    patch({ hud: { ...draft.hud, tiles: next } });
  };

  /** Toggle one tile's visibility, keeping the rest of the arrangement. */
  const setTileVisible = (id: HudTileId, visible: boolean) => {
    patch({
      hud: {
        ...draft.hud,
        tiles: draft.hud.tiles.map(t => (t.id === id ? { ...t, visible } : t)),
      },
    });
  };

  const onSave = () => {
    // Synchronous re-entry guard (same rationale as `run`): a double-click on
    // Save must not fire `save_app_config` twice before `busy` re-renders.
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    const hotkey = draft.recording_hotkey;
    const hudHotkey = draft.hud_hotkey;
    const next: AppConfig = {
      ...draft,
      // The runner pick is applied immediately by `set_runner_pick`, so the
      // store is the source of truth for it (the draft copy may lag).
      runner: state.runner.pick,
      // Empty hotkey text disables it (egui: `then_some`).
      recording_hotkey: hotkey !== null && hotkey.trim() !== '' ? hotkey : null,
      hud_hotkey: hudHotkey !== null && hudHotkey.trim() !== '' ? hudHotkey : null,
    };
    api
      .saveAppConfig(next)
      .then(fresh => {
        applyState(fresh);
        setDraft(fresh.config);
        dirty.current = false;
        setUnsaved(false);
      })
      .catch(err => {
        console.error('save_app_config failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      })
      .finally(() => {
        busyRef.current = false;
        setBusy(false);
      });
  };

  return (
    <>
      {/* ── Hardware ─────────────────────────────────────────────────── */}
      <div className="card">
        <div className="row">
          <h3 style={{ margin: 0 }}>Your hardware</h3>
          <span className="spacer" />
          <button
            type="button"
            className="btn small ghost"
            disabled={busy}
            onClick={() => void run(() => api.refreshHardware())}
          >
            Refresh
          </button>
        </div>
        <p className="desc" style={{ marginTop: 6 }}>
          Recorded with every benchmark run so results stay comparable across machines.
        </p>
        <div className="statgrid" style={{ marginTop: 12, marginBottom: 0 }}>
          <div className="tile">
            <div className="label">CPU</div>
            <div className="value" style={{ fontSize: 16 }}>{hw.cpu_name}</div>
          </div>
          <div className="tile">
            <div className="label">GPU</div>
            <div className="value" style={{ fontSize: 16 }}>
              {hw.gpu_name} · {Math.round(mbToGb(hw.gpu_vram_total_mb))} GB
            </div>
          </div>
          <div className="tile">
            <div className="label">RAM</div>
            <div className="value" style={{ fontSize: 16 }}>{Math.round(mbToGb(hw.ram_total_mb))} GB</div>
          </div>
        </div>
        {state.driver_label !== '' && (
          <p className="meta-fine" style={{ marginTop: 10, marginBottom: 0 }}>
            GPU driver auto-detected: <span className="mono">{state.driver_label}</span> — stamped on
            every run and pinned by new A/B sessions.
          </p>
        )}
      </div>

      {/* ── Runner ───────────────────────────────────────────────────── */}
      <div className="card" data-focus-card={FOCUS_CARDS.runner}>
        <h3>Runner</h3>
        <p className="desc" style={{ marginBottom: 10 }}>
          Which compatibility layer to benchmark. Auto-detect picks VODKA, larp-more-better, or LARPCity from the
          folder you point at.
        </p>
        <div className="kv">
          <span className="key">Runner</span>
          <span className="val">
            <Dropdown
              value={state.runner.pick ?? ''}
              options={runnerOptions}
              disabled={busy}
              ariaLabel="Runner"
              onChange={v => void run(() => api.setRunnerPick(v === '' ? null : (v as Runner)))}
            />
          </span>
          <span className="about">
            {autoName !== null ? (
              `Detected: ${autoName}`
            ) : (
              <>
                No layer detected yet — point VIceBench at a folder in{' '}
                <SettingsLink card={FOCUS_CARDS.paths}>Paths</SettingsLink>.
              </>
            )}
          </span>
        </div>
      </div>

      {/* ── Paths ────────────────────────────────────────────────────── */}
      <div className="card" data-focus-card={FOCUS_CARDS.paths}>
        <h3>Paths</h3>
        <PathRow
          label="VODKA folder"
          about="Where vodka.exe lives. Used to auto-find settings.ini and, on a git checkout, tag each run with its commit."
          value={draft.vodka_root ?? ''}
          placeholder="not set"
          rowId={FOCUS_ROWS.vodka}
          onInput={v => patch({ vodka_root: v === '' ? null : v })}
          onBrowse={() => pickFolderInto(v => patch({ vodka_root: v }))}
        />
        <PathRow
          label="larp-more-better folder"
          about="The folder whose bin\\larp.exe and bin\\settings-template.ini mark it. Used to auto-find settings.ini and tag runs with its commit."
          value={draft.larp_more_better_root ?? ''}
          placeholder="not set"
          rowId={FOCUS_ROWS.larpMoreBetter}
          onInput={v => patch({ larp_more_better_root: v === '' ? null : v })}
          onBrowse={() => pickFolderInto(v => patch({ larp_more_better_root: v }))}
        />
        <PathRow
          label="LARPCity folder"
          about="The Larp folder whose bin\\larp.exe is the runtime. Used to auto-find settings.ini and tag runs with its commit."
          value={draft.larp_root ?? ''}
          placeholder="not set"
          rowId={FOCUS_ROWS.larpCity}
          onInput={v => patch({ larp_root: v === '' ? null : v })}
          onBrowse={() => pickFolderInto(v => patch({ larp_root: v }))}
        />
        <PathRow
          label="ViceBenchNatives plugin dir"
          about="Optional — where ViceBenchNatives.asi loads from, letting scenes auto-apply their starting position/weather/wanted level."
          value={draft.vicehook_plugin_dir ?? ''}
          placeholder="not set"
          rowId={FOCUS_ROWS.natives}
          onInput={v => patch({ vicehook_plugin_dir: v === '' ? null : v })}
          onBrowse={() => pickFolderInto(v => patch({ vicehook_plugin_dir: v }))}
        />
        <PathRow
          label="Kerosene addon dir"
          about="Optional — where ViceBenchControl.asi writes from, for capturing and respawning a Kerosene-spawned vehicle."
          value={draft.kerosene_addon_dir ?? ''}
          placeholder="not set"
          rowId={FOCUS_ROWS.kerosene}
          onInput={v => patch({ kerosene_addon_dir: v === '' ? null : v })}
          onBrowse={() => pickFolderInto(v => patch({ kerosene_addon_dir: v }))}
        />
        <PathRow
          label="Target exe"
          about="The process name VIceBench watches for CPU, memory and frame timing. Browse picks a file and keeps just its name."
          value={draft.target_exe}
          onInput={v => patch({ target_exe: v })}
          onBrowse={() => pickFileInto(v => patch({ target_exe: v.split(/[/\\]/).pop() ?? v }))}
        />
        <PathRow
          label="settings.ini override"
          about="Leave unset to use the active layer's folder. Set this only if settings.ini lives somewhere the layer doesn't look."
          value={draft.settings_ini_override ?? ''}
          placeholder="not set"
          onInput={v => patch({ settings_ini_override: v === '' ? null : v })}
          onBrowse={() => pickFileInto(v => patch({ settings_ini_override: v }))}
        />
        <PathRow
          label="PresentMon exe"
          about="Optional — Intel's PresentMon for a fine-grained per-present frame timeline. Left unset, the window caption is used."
          value={draft.presentmon_exe ?? ''}
          placeholder="not set"
          onInput={v => patch({ presentmon_exe: v === '' ? null : v })}
          onBrowse={() => pickFileInto(v => patch({ presentmon_exe: v }))}
        />
        <TextRow
          label="PresentMon template"
          about="How PresentMon is launched; {exe}, {pid} and {out} are filled in automatically."
          value={draft.presentmon_template}
          onInput={v => patch({ presentmon_template: v })}
        />
        <PathRow
          label="Output dir"
          about="Where each run's run.json, samples.csv and hitches.csv are saved. Relative paths resolve next to the tool."
          value={draft.output_dir}
          onInput={v => patch({ output_dir: v })}
          onBrowse={() => pickFolderInto(v => patch({ output_dir: v }))}
        />
        <PathRow
          label="Scenes dir"
          about="Where recorded input macros (Scenes tab) are saved. Relative paths resolve next to the tool."
          value={draft.scenes_dir}
          onInput={v => patch({ scenes_dir: v })}
          onBrowse={() => pickFolderInto(v => patch({ scenes_dir: v }))}
        />
        <PathRow
          label="Reference scenes dir"
          about="Where bundled reference scenes are looked for when installing the reference scene pack."
          value={draft.reference_scenes_dir}
          onInput={v => patch({ reference_scenes_dir: v })}
          onBrowse={() => pickFolderInto(v => patch({ reference_scenes_dir: v }))}
        />
      </div>

      {/* ── Contract check ────────────────────────────────────────────── */}
      <div className="card">
        <div className="row">
          <h3 style={{ margin: 0 }}>Contract check</h3>
          <span className="spacer" />
          <button
            type="button"
            className="btn small ghost"
            disabled={busy}
            onClick={refreshContractReport}
          >
            Re-check
          </button>
        </div>
        <p className="desc" style={{ marginTop: 6 }}>
          Probes the install folder of the layer in effect against the pinned contracts VIceBench
          depends on — install-folder markers, launch entrypoints and the settings-file layout. A
          failed row means the layer's files moved or were renamed (or the folder is incomplete).
          Runtime contracts — window captions, process matching — can only be verified with the
          game running.
        </p>
        {contractReport === null ? (
          <p className="muted">Checking…</p>
        ) : (
          <>
            <div className="kv">
              <span className="key">Result</span>
              <span className="val">
                {contractReport.all_ok ? (
                  <Pill tone="good">All Checks Passed</Pill>
                ) : (
                  <Pill tone="bad">Drift Or Missing Files</Pill>
                )}
              </span>
              <span className="about">
                {contractReport.runner === null
                  ? 'No layer in effect yet.'
                  : `Layer in effect: ${RUNNER_NAMES[contractReport.runner]}`}
                {contractReport.root !== null ? ` — ${contractReport.root}` : ''}
              </span>
            </div>
            {contractReport.rows.map(row => (
              <div className="kv" key={row.check}>
                <span className="key">{row.check}</span>
                <span className="val">
                  <Pill tone={row.ok ? 'good' : 'bad'}>{row.ok ? 'Passed' : 'Failed'}</Pill>{' '}
                  <span className="meta-fine">Expects: {row.expected}</span>
                </span>
                <span className="about">{row.detail}</span>
              </div>
            ))}
          </>
        )}
      </div>

      {/* ── Error log ─────────────────────────────────────────────────── */}
      <div className="card" data-focus-card={FOCUS_CARDS.errorlog}>
        <div className="row">
          <h3 style={{ margin: 0 }}>Error log</h3>
          <span className="spacer" />
          <button
            type="button"
            className="btn small ghost"
            disabled={busy}
            onClick={() => void run(() => api.exportErrorLogDialog())}
          >
            Export…
          </button>
        </div>
        <p className="desc" style={{ marginTop: 6 }}>
          Every error and warning ViceBench hits is logged to a file next to the tool
          (<span className="mono">vicebench-error-log.txt</span>), so nothing vanishes with its
          toast. Export a copy to share when something goes wrong — the log survives restarts, so
          a crash before a relaunch is still in there.
        </p>
      </div>

      {/* ── Companion plugins ────────────────────────────────────────── */}
      <div className="card" data-focus-card={FOCUS_CARDS.plugins}>
        <h3>Companion plugins</h3>
        <p className="desc" style={{ marginBottom: 12 }}>
          Optional in-game automation plugins. VIceBench finds 'coming soon's
          folder and installs the prebuilt .asi files straight from the latest
          release — no browsing, no manual copying.
        </p>

        <div className="kv">
          <span className="key">Game folder</span>
          <span className="val">
            {pluginStatus === null ? (
              <span className="muted">…</span>
            ) : pluginStatus.game_dir !== null ? (
              <span className="mono" style={{ fontSize: 12 }}>{pluginStatus.game_dir}</span>
            ) : (
              <span className="muted">Not found</span>
            )}
          </span>
          <span className="about">
            {pluginStatus === null
              ? 'Checking…'
              : pluginStatus.game_dir !== null
                ? pluginStatus.game_dir_source === 'running process'
                  ? "Found via the running 'coming soon' process."
                  : "Found via VODKA's launcher config."
                : <>Launch 'coming soon' through the layer first, or set the plugin dirs by hand in <SettingsLink card={FOCUS_CARDS.paths}>Paths</SettingsLink>.</>}
          </span>
        </div>

        <div className="kv">
          <span className="key">Install both</span>
          <span className="val">
            <button
              type="button"
              className="btn"
              disabled={busy || installing !== null}
              onClick={() => void installAllPlugins()}
            >
              {installing === 'all' ? 'Installing…' : 'Install both plugins'}
            </button>
          </span>
          <span className="about">
            Downloads and installs ViceBenchNatives and ViceBenchControl in one click. A partial
            failure still installs the other plugin and reports what went wrong.
          </span>
        </div>

        {PLUGIN_ROWS.map(row => {
          const status = pluginStatus === null ? undefined : pluginStatus[row.id];
          const gameDirKnown = pluginStatus !== null && pluginStatus.game_dir !== null;
          return (
            <div className="kv" key={row.id}>
              <span className="key">{row.name}</span>
              <span className="val">
                <span className="row">
                  {status === undefined ? (
                    <Pill>Checking…</Pill>
                  ) : status.installed ? (
                    <Pill tone="good">Installed</Pill>
                  ) : gameDirKnown ? (
                    <Pill tone="warn">Not Installed</Pill>
                  ) : (
                    <Pill tone="warn">Game Folder Not Found</Pill>
                  )}
                  {!status?.installed && gameDirKnown && (
                    <button
                      type="button"
                      className="btn small"
                      disabled={busy || installing !== null}
                      onClick={() => void installPlugin(row.id)}
                    >
                      {installing === row.id ? 'Installing…' : 'Download & Install'}
                    </button>
                  )}
                </span>
              </span>
              <span className="about">
                {row.blurb}
                {status?.asi_path ? (
                  <span className="meta-fine" style={{ display: 'block', marginTop: 4 }}>
                    {status.asi_path}
                  </span>
                ) : null}
              </span>
            </div>
          );
        })}

        <div className="kv" data-focus-row={FOCUS_PLUGIN_ROWS.kerosene}>
          <span className="key">Kerosene</span>
          <span className="val">
            <span className="row">
              {keroseneStatus === null ? (
                <Pill>Checking…</Pill>
              ) : keroseneStatus.installed ? (
                <Pill tone="good">Installed</Pill>
              ) : keroseneStatus.mods_dir !== null ? (
                <Pill tone="warn">Not Installed</Pill>
              ) : (
                <Pill tone="warn">Game Folder Not Found</Pill>
              )}
              {!keroseneStatus?.installed && keroseneStatus?.mods_dir !== null && (
                <button
                  type="button"
                  className="btn small"
                  disabled={busy || installing !== null || installingKerosene}
                  onClick={() => void installKerosene()}
                >
                  {installingKerosene ? 'Installing…' : 'Download & Install'}
                </button>
              )}
            </span>
          </span>
          <span className="about">
            The third-party mod loader vehicle spawning rides on (F4 menu). VIceBench
            downloads the pinned release, verifies its SHA-256, and installs it beside
            'coming soon' — no browsing, no manual copying.
            {keroseneStatus?.asi_path ? (
              <span className="meta-fine" style={{ display: 'block', marginTop: 4 }}>
                {keroseneStatus.asi_path}
              </span>
            ) : null}
          </span>
        </div>
      </div>

      {/* ── Frame timing & hitches / run defaults ────────────────────── */}
      <div className="card">
        <h3>Frame timing &amp; hitches</h3>
        <div className="kv">
          <span className="key">Frame source</span>
          <span className="val">
            <Dropdown
              value={frameSource}
              options={[
                { value: 'PresentMon', label: 'PresentMon (per-present)' },
                { value: 'WindowCaption', label: 'Window caption (coarse)' },
              ]}
              ariaLabel="Frame source"
              onChange={v => {
                if (v === 'WindowCaption') patch({ presentmon_exe: null });
              }}
            />
          </span>
          <span className="about">
            How frame times are captured. PresentMon needs its executable set in Paths; without it, the window caption is used.
          </span>
        </div>
        <NumberRow
          label="Hitch multiplier"
          about="A frame this many times the rolling median frame time counts as a hitch."
          value={draft.hitch_multiplier}
          min={1.1}
          max={10}
          step={0.1}
          suffix="× Median"
          onInput={v => patch({ hitch_multiplier: v })}
        />
        <NumberRow
          label="Hitch floor"
          about="A frame is never called a hitch if it's faster than this, however it compares to recent frames."
          value={draft.hitch_floor_ms}
          min={1}
          max={200}
          step={0.5}
          suffix="ms"
          onInput={v => patch({ hitch_floor_ms: v })}
        />
        <NumberRow
          label="Benchmark duration"
          about="How long a run lasts by default (also editable per run on the Dashboard)."
          value={Math.min(60, Math.max(1, Math.round(draft.benchmark_duration_s / 60)))}
          min={1}
          max={60}
          step={1}
          suffix="min"
          onInput={v => patch({ benchmark_duration_s: v * 60 })}
        />
        <NumberRow
          label="Pre-roll"
          about="Pause after Start benchmark, before the recorded scene begins replaying — time to let 'coming soon' load."
          value={draft.pre_roll_s}
          min={0}
          max={30}
          step={0.5}
          suffix="s"
          onInput={v => patch({ pre_roll_s: v })}
        />
        <NumberRow
          label="Checkpoint settle"
          about="After a checkpoint's starting state is applied automatically, wait this long before the measured run starts on its own — lets the world stream in around the teleport so it isn't scored. 0 starts right away."
          value={draft.checkpoint_settle_s}
          min={0}
          max={60}
          step={0.5}
          suffix="s"
          onInput={v => patch({ checkpoint_settle_s: v })}
        />
        <div className="kv">
          <span className="key">Auto-confirm checkpoint</span>
          <span className="val">
            <input
              type="checkbox"
              aria-label="Auto-confirm checkpoint"
              checked={draft.auto_confirm_checkpoint}
              onChange={e => patch({ auto_confirm_checkpoint: e.target.checked })}
            />
          </span>
          <span className="about">
            When on, a scene's starting state is applied and the run starts on its own after the
            settle wait above — no “in position?” confirm. When off, you confirm each scene yourself
            before it starts.
          </span>
        </div>
        <NumberRow
          label="Mid-recording idle trim"
          about="Collapses any single input-idle gap longer than this during a recording. 0 disables it."
          value={draft.mid_recording_idle_trim_s}
          min={0}
          max={30}
          step={0.5}
          suffix="s"
          onInput={v => patch({ mid_recording_idle_trim_s: v })}
        />
        <div className="kv">
          <span className="key">Loop the scene to fill the duration</span>
          <span className="val">
            <input
              type="checkbox"
              aria-label="Loop the scene to fill the duration"
              checked={draft.loop_scene_to_fill_duration}
              onChange={e => patch({ loop_scene_to_fill_duration: e.target.checked })}
            />
          </span>
          <span className="about">
            If the recorded scene is shorter than the duration, repeat it from the start until the duration is reached.
          </span>
        </div>
        <div className="kv">
          <span className="key">GPU for VRAM readings</span>
          <span className="val">
            <Dropdown
              value={draft.auto_detect_vram_adapter ? '' : String(draft.vram_adapter_index)}
              options={adapterOptions}
              ariaLabel="GPU for VRAM readings"
              onChange={v =>
                patch(
                  v === ''
                    ? { auto_detect_vram_adapter: true, vram_adapter_index: 0 }
                    : { vram_adapter_index: Number(v), auto_detect_vram_adapter: false },
                )
              }
            />
          </span>
          <span className="about">
            {draft.auto_detect_vram_adapter
              ? 'Which graphics adapter’s memory use is shown and recorded. Auto-picks the adapter with the most VRAM at the next launch — choosing one here turns that off.'
              : 'Which graphics adapter’s memory use is shown and recorded. Auto-pick is off — this adapter stays pinned across restarts. Pick "Auto-detect" to turn it back on.'}
          </span>
        </div>
        <TextRow
          label="Recording hotkey"
          about="Starts or stops a Scenes recording from anywhere, without switching focus. Clear the box to disable it."
          value={draft.recording_hotkey ?? ''}
          placeholder="e.g. F10"
          onInput={v => patch({ recording_hotkey: v })}
        />
      </div>

      {/* ── HUD overlay ──────────────────────────────────────────────── */}
      <div className="card">
        <h3>HUD overlay</h3>
        <p className="desc" style={{ marginBottom: 12 }}>
          The always-on-top overlay's appearance. Changes apply live when the overlay is open, and
          stick for the next time it opens.
        </p>
        <div className="kv">
          <span className="key">Screen corner</span>
          <span className="val">
            <Dropdown
              value={draft.hud.corner}
              options={[
                { value: 'TopLeft', label: 'Top-left' },
                { value: 'TopRight', label: 'Top-right' },
                { value: 'BottomLeft', label: 'Bottom-left' },
                { value: 'BottomRight', label: 'Bottom-right' },
              ]}
              ariaLabel="Screen corner"
              onChange={v =>
                patch({ hud: { ...draft.hud, corner: v as HudCorner } })
              }
            />
          </span>
          <span className="about">Where the overlay sits, keeping a small margin from the edge.</span>
        </div>
        <NumberRow
          label="Opacity"
          about="How see-through the overlay is — 'coming soon' shows through it."
          value={draft.hud.opacity}
          min={0.2}
          max={1}
          step={0.05}
          suffix="×"
          onInput={v => patch({ hud: { ...draft.hud, opacity: v } })}
        />
        <NumberRow
          label="Scale"
          about="How large the overlay is, including its text."
          value={draft.hud.scale}
          min={0.5}
          max={2}
          step={0.1}
          suffix="×"
          onInput={v => patch({ hud: { ...draft.hud, scale: v } })}
        />
        <p className="meta-fine" style={{ margin: '10px 0 6px' }}>
          Stat tiles — shown in this order, top to bottom. FPS is the headline above the graph,
          not a grid row.
        </p>
        {draft.hud.tiles.map((tile, i) => {
          const meta = HUD_TILE_META[tile.id];
          return (
            <div className="kv" key={tile.id}>
              <span className="key">
                <Pill tone={tile.visible ? 'good' : 'default'}>{tile.visible ? 'Shown' : 'Hidden'}</Pill>
                {meta.label}
              </span>
              <span className="val">
                <span className="row">
                  <input
                    type="checkbox"
                    aria-label={`Show the ${meta.label} tile`}
                    checked={tile.visible}
                    onChange={e => setTileVisible(tile.id, e.target.checked)}
                  />
                  <button
                    type="button"
                    className="btn small ghost"
                    disabled={i === 0}
                    aria-label={`Move ${meta.label} up`}
                    onClick={() => moveTile(i, -1)}
                  >
                    ↑
                  </button>
                  <button
                    type="button"
                    className="btn small ghost"
                    disabled={i === draft.hud.tiles.length - 1}
                    aria-label={`Move ${meta.label} down`}
                    onClick={() => moveTile(i, 1)}
                  >
                    ↓
                  </button>
                </span>
              </span>
              <span className="about">{meta.about}</span>
            </div>
          );
        })}
        <TextRow
          label="HUD toggle hotkey"
          about="Shows or hides the overlay from anywhere, without switching focus. The press is swallowed — never recorded into a scene. Clear the box to disable it."
          value={draft.hud_hotkey ?? ''}
          placeholder="e.g. F9"
          onInput={v => patch({ hud_hotkey: v })}
        />
      </div>

      {/* ── Save ─────────────────────────────────────────────────────
          Only rendered while the draft differs from the saved config
          (`unsaved`), so the bar shows up exactly when there's something
          to save. `sticky` pins it to the bottom of <main>'s scrollport so
          the button (and the Unsaved-changes pill) stays reachable while
          the long form scrolls — see `.subbar.sticky` in globals.css. */}
      {unsaved && (
        <div className="subbar sticky">
          <span className="meta-fine">Stored in your VIceBench config — the next benchmark run picks changes up.</span>
          <span className="spacer" />
          <Pill tone="warn">Unsaved changes</Pill>
          <button type="button" className="btn teal" disabled={busy} onClick={onSave}>
            Save App Settings
          </button>
        </div>
      )}

      {/* ── Support ──────────────────────────────────────────────────── */}
      <div className="subbar">
        <span className="meta-fine">VIceBench is free — if it helps, fuel the next release.</span>
        <span className="spacer" />
        <DonateLink />
      </div>
    </>
 );
}