/**
 * App settings — the React port of the egui `ui/app_settings.rs` tab.
 *
 * This file owns the tab's STATE: the local draft copy of `AppConfig`, the
 * save/runner/install callbacks, the mount-time status refreshes and the
 * deep-link scroll. The cards themselves live in `./appsettings/` so each one is
 * a small presentational component with explicit props:
 *
 * - `appsettings/setup-cards.tsx`  — hardware, runner, paths, contract check, error log
 * - `appsettings/behavior-cards.tsx` — companion plugins, frame timing, HUD overlay
 * - `appsettings/rows.tsx`         — the `.kv` row primitives (path / number / text)
 * - `appsettings/meta.ts`          — the static label/blurbs tables
 *
 * Cards, daily-use first: hardware snapshot, runner pick, configurable paths
 * (layer folders + plugin dirs; the rest collapses under "Advanced paths"),
 * companion plugins (auto-detect + one-click install), run defaults (duration,
 * looping, checkpoint gate, recording hotkey), then the HUD overlay. The
 * frame-timing & hitches panel is collapsed by default — measurement tuning
 * set once — followed by the contract-drift diagnostic and the error log.
 * Then a save subbar that only appears once the draft differs from the saved
 * config, pinned to the bottom of the scrollport so it stays reachable on the
 * long form. Everything except the runner pick is edited in a LOCAL copy of
 * `AppConfig` (Browse dialogs and inputs mutate the copy); "Save App Settings"
 * sends the whole copy in one `save_app_config` call, which replicates the old
 * `apply_and_save` sequence on the backend (re-resolve the layer, persist,
 * re-probe, reload settings.ini, notify). The runner pick is the one field
 * applied immediately via `set_runner_pick`.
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
import {
  api,
  type AdapterRow,
  type AppConfig,
  type AppState,
  type CompanionPluginStatus,
  type ContractCheckReport,
  type FrameSourceKind,
  type HudTileId,
  type KeroseneStatus,
} from '../lib/api';
import { useStore } from '../state';
import type { DDOption } from '../components/Dropdown';
import { Pill } from '../components/Pill';
import { DonateLink } from '../components/DonateLink';
import { ContractCard, ErrorLogCard, GettingStartedCard, HardwareCard, PathsCard, RunnerCard } from './appsettings/setup-cards';
import { FrameTimingCard, HudCard, PluginsCard, RunDefaultsCard } from './appsettings/behavior-cards';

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
        // surface it here — otherwise the status card silently stays blank.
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
   * Brings the dismissed getting-started banner back (the inverse of the
   * banner's ✕). Same re-entry guard as `run`; the fresh AppState lands in the
   * store, so the banner reappears on the next render.
   */
  const reopenOnboarding = useCallback(async () => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    try {
      applyState(await api.reopenOnboarding());
    } catch (err) {
      // Command-level `Err` rejects `invoke` and never reaches the telemetry
      // toast slot, so surface it here — otherwise the failure is silent.
      console.error('reopen_onboarding failed', err);
      pushToast(err instanceof Error ? err.message : String(err), 'Error');
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }, [applyState, pushToast]);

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
      <HardwareCard
        hw={hw}
        driverLabel={state.driver_label}
        busy={busy}
        onRefresh={() => void run(() => api.refreshHardware())}
      />
      <RunnerCard
        pick={state.runner.pick}
        options={runnerOptions}
        layerNames={state.runner.options.map(o => o.display_name)}
        autoName={autoName}
        busy={busy}
        onPick={runner => void run(() => api.setRunnerPick(runner))}
      />
      <PathsCard
        draft={draft}
        options={state.runner.options}
        patch={patch}
        pickFolderInto={pickFolderInto}
        pickFileInto={pickFileInto}
      />
      <PluginsCard
        pluginStatus={pluginStatus}
        keroseneStatus={keroseneStatus}
        installing={installing}
        installingKerosene={installingKerosene}
        busy={busy}
        onInstallPlugin={plugin => void installPlugin(plugin)}
        onInstallAll={() => void installAllPlugins()}
        onInstallKerosene={() => void installKerosene()}
      />
      <RunDefaultsCard draft={draft} patch={patch} />
      <HudCard draft={draft} patch={patch} moveTile={moveTile} setTileVisible={setTileVisible} />

      {/* ── Getting started ───────────────────────────────────────────
          Only while the banner is dismissed: the ✕ hides it for good, so this
          is the way back. Renders nowhere else, so it never competes with the
          banner itself. */}
      {state.config.onboarding_dismissed && (
        <GettingStartedCard busy={busy} onReopen={() => void reopenOnboarding()} />
      )}

      {/* ── Advanced: measurement tuning ─────────────────────────────── */}
      {/* Collapsed by default — set once, rarely revisited; the Dashboard
          metabar shows which frame source is in effect. */}
      <FrameTimingCard draft={draft} patch={patch} frameSource={frameSource} adapterOptions={adapterOptions} />

      {/* ── Diagnostics & support ────────────────────────────────────── */}
      <ContractCard
        report={contractReport}
        options={state.runner.options}
        busy={busy}
        onRecheck={refreshContractReport}
      />
      <ErrorLogCard busy={busy} onExport={() => void run(() => api.exportErrorLogDialog())} />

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