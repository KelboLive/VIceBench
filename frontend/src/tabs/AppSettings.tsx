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
 * - `appsettings/icons.tsx`        — the tab's hand-drawn inline svg icons
 * - `appsettings/tier-group.tsx`   — the collapsible tier wrapper below
 *
 * The quick-glance strip (GPU / driver / runner) sits above everything, then
 * the nine cards are grouped into three collapsible tiers (`TierGroup`, the
 * App-settings adaptation of GameSettings' `GroupCard` — same shared
 * `Disclosure` primitive, a quieter dashed chrome since each tier wraps
 * already-full `.card`s rather than bare rows):
 *
 * - "Day to day" (open by default) — Run defaults, HUD overlay, Your hardware.
 * - "Set up once" (collapsed) — Paths, Companion plugins, Runner.
 * - "Advanced" (collapsed) — Getting started (while dismissed), Frame timing
 *   & hitches (itself still collapsed by its own nested disclosure, as
 *   before this tier existed), Contract check, Error log.
 *
 * `CARD_TIER` maps each deep-link target in `lib/focus`'s `FOCUS_CARDS` to
 * its tier, so a jump from another tab expands the right tier before the
 * existing scroll/flash effect runs. Paths' own "Advanced paths" disclosure
 * and the Frame-timing panel's collapse are unrelated to tiering and unchanged.
 *
 * Then a save subbar that only appears once the draft differs
 * from the saved config, pinned to the bottom of the scrollport so it stays
 * reachable on the long form. Everything except the runner pick is edited in
 * a LOCAL copy of `AppConfig` (Browse dialogs and inputs mutate the copy);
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
 * Visual language shared with the Dashboard/Scenes/HUD redesign: existing
 * globals.css classes (`.card`, `.kv`, `.path-wrap`, `.statgrid`, `.tile`,
 * `.btn`, `.subbar`, `.meta-fine`, `.dd` via the themed Dropdown) and the
 * shared `Pill` component, plus a small set of App-settings-scoped additions
 * (`.as-strip`, `.as-tier`, `.as-steps`, icon-headed `h3.with-icon`)
 * — no native `<select>`, no jarring motion.
 */
import { runnerChoice } from '../lib/runners';
import { useCallback, useEffect, useRef, useState } from 'react';
import {
  api,
  type AdapterRow,
  type AppConfig,
  type CompanionPluginStatus,
  type ContractCheckReport,
  type FrameSourceKind,
  type HudTileId,
  type KeroseneStatus,
  type PresentMonStatus,
} from '../lib/api';
import { useStore } from '../state';
import { useCommandRunner } from '../lib/useCommandRunner';
import type { DDOption } from '../components/Dropdown';
import { Pill } from '../components/Pill';
import { DonateLink } from '../components/DonateLink';
import { FOCUS_CARDS, FOCUS_ROWS } from '../lib/focus';
import {
  ContractCard,
  ErrorLogCard,
  GettingStartedCard,
  HardwareCard,
  PathsCard,
  RunnerCard,
  ThirdPartyCreditsCard,
} from './appsettings/setup-cards';
import { FrameTimingCard, HotkeysCard, HudCard, PluginsCard, RunDefaultsCard } from './appsettings/behavior-cards';
import { TierGroup } from './appsettings/tier-group';
import { CpuIcon, GitBranchIcon, RocketIcon } from './appsettings/icons';

/**
 * The three tiers the tab's cards are grouped into — daily-use controls
 * stay open by default, the rest starts collapsed. `CARD_TIER` maps each
 * deep-link target (`lib/focus`'s `FOCUS_CARDS`) to the tier that holds it,
 * so a jump from another tab (Runner, Paths, Plugins, the error log) expands
 * the right tier instead of scrolling to a card hidden under a collapsed one.
 */
const TIER_DEFAULT_COLLAPSED: Record<string, boolean> = {
  daily: false,
  setup: true,
  advanced: true,
};

const CARD_TIER: Record<string, string> = {
  [FOCUS_CARDS.paths]: 'setup',
  [FOCUS_CARDS.runner]: 'setup',
  [FOCUS_CARDS.plugins]: 'setup',
  [FOCUS_CARDS.errorlog]: 'advanced',
};

export function AppSettings() {
  const { state, pushToast, focus, clearFocus } = useStore();

  // Local editable copy of the config. Seeded from `state.config`; re-synced
  // when the backend config changes — unless the user has unsaved edits, in
  // which case the copy wins so Browse/input work isn't clobbered.
  const [draft, setDraft] = useState<AppConfig | null>(() => state?.config ?? null);
  const [adapters, setAdapters] = useState<AdapterRow[]>([]);
  // Busy-guarded command runner (shared hook — see lib/useCommandRunner).
  // `busyRef` is exposed so the install commands can pre-check the guard
  // before flipping their own `installing` indicator.
  const { busy, run, busyRef } = useCommandRunner('App settings command');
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
  // A failed status fetch leaves the card stuck on "Checking…" forever with no
  // retry affordance — a new user on the onboarding step-3 card can be
  // permanently misled. `failed` flips the card to an error state with a
  // Retry button instead.
  const [pluginStatusFailed, setPluginStatusFailed] = useState(false);
  const [installing, setInstalling] = useState<'natives' | 'control' | 'all' | null>(null);

  // Kerosene — the third-party mod loader the vehicle spawn rides on. Same
  // local-only status pattern as the companion plugins (refreshed on mount and
  // after each install); the backend pins the release and SHA-256-checks the
  // zip before writing anything, so the button only triggers it.
  const [keroseneStatus, setKeroseneStatus] = useState<KeroseneStatus | null>(null);
  const [keroseneStatusFailed, setKeroseneStatusFailed] = useState(false);
  const [installingKerosene, setInstallingKerosene] = useState(false);

  // PresentMon — same local-only status pattern as Kerosene (refreshed on
  // mount and after each install); the backend pins the release and
  // SHA-256-checks it before writing anything, so the button only triggers it.
  const [presentMonStatus, setPresentMonStatus] = useState<PresentMonStatus | null>(null);
  const [presentMonStatusFailed, setPresentMonStatusFailed] = useState(false);
  const [installingPresentMon, setInstallingPresentMon] = useState(false);

  // Tier collapse state ("Day to day" / "Set up once" / "Advanced"):
  // frontend-only, each tier starts at `TIER_DEFAULT_COLLAPSED`. Purely
  // presentational — every card underneath keeps fetching/refreshing its own
  // status whether or not its tier is open.
  const [tierCollapsed, setTierCollapsed] = useState<Record<string, boolean>>({});
  const [advancedPaths, setAdvancedPaths] = useState(false);
  const isTierCollapsed = (id: string) => tierCollapsed[id] ?? TIER_DEFAULT_COLLAPSED[id];
  const toggleTier = (id: string) =>
    setTierCollapsed(prev => ({ ...prev, [id]: !isTierCollapsed(id) }));

  const refreshKeroseneStatus = useCallback(() => {
    api
      .keroseneStatus()
      .then(status => {
        setKeroseneStatus(status);
        setKeroseneStatusFailed(false);
      })
      .catch(err => {
        // Command-level `Err` never reaches the telemetry toast slot, so
        // surface it here — otherwise the Kerosene row silently stays blank.
        console.error('kerosene_status failed', err);
        setKeroseneStatusFailed(true);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      });
  }, [pushToast]);

  const refreshPresentMonStatus = useCallback(() => {
    api
      .presentmonStatus()
      .then(status => {
        setPresentMonStatus(status);
        setPresentMonStatusFailed(false);
      })
      .catch(err => {
        // Command-level `Err` never reaches the telemetry toast slot, so
        // surface it here — otherwise the PresentMon row silently stays blank.
        console.error('presentmon_status failed', err);
        setPresentMonStatusFailed(true);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      });
  }, [pushToast]);

  const refreshPluginStatus = useCallback(() => {
    api
      .pluginStatus()
      .then(status => {
        setPluginStatus(status);
        setPluginStatusFailed(false);
      })
      .catch(err => {
        // Command-level `Err` never reaches the telemetry toast slot, so
        // surface it here — otherwise the status card silently stays blank.
        console.error('plugin_status failed', err);
        setPluginStatusFailed(true);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      });
  }, [pushToast]);

  // Contract-drift diagnostic: local-only, read-only status over the
  // install folder of the layer in effect (refreshed on mount and on
  // demand, like the plugin status). The backend probes the pinned
  // contract constants, so nothing here can drift from what it checks.
  const [contractReport, setContractReport] = useState<ContractCheckReport | null>(null);
  const [contractFailed, setContractFailed] = useState(false);

  const refreshContractReport = useCallback(() => {
    api
      .checkContracts()
      .then(report => {
        setContractReport(report);
        setContractFailed(false);
      })
      .catch(err => {
        // Command-level `Err` never reaches the telemetry toast slot, so
        // surface it here — otherwise the card silently stays blank.
        console.error('check_contracts failed', err);
        setContractFailed(true);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      });
  }, [pushToast]);

  const layerRoots = state && JSON.stringify(state.config.layer_roots);
  const setupWaiting = state?.setup_waiting ?? false;
  useEffect(() => {
    if (layerRoots === null) return;
    refreshPluginStatus();
    refreshKeroseneStatus();
    refreshPresentMonStatus();
    refreshContractReport();
  }, [
    refreshPluginStatus,
    refreshKeroseneStatus,
    refreshPresentMonStatus,
    refreshContractReport,
    // The folder was found, or an install that waited for the game is done.
    layerRoots,
    setupWaiting,
  ]);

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

  // A deep-linked card can live inside a collapsed tier — expand that tier
  // first so the scroll/flash effect below lands on a card that's actually
  // visible, instead of a display:none one.
  const focusTier = focus === null ? undefined : CARD_TIER[focus.card];
  const focusHidden = focusTier !== undefined && isTierCollapsed(focusTier);
  const focusInAdvancedPaths =
    focus !== null && focus.card === FOCUS_CARDS.paths && (focus.row === FOCUS_ROWS.natives || focus.row === FOCUS_ROWS.kerosene);
  useEffect(() => {
    if (focusHidden && focusTier !== undefined) setTierCollapsed(prev => ({ ...prev, [focusTier]: false }));
    if (focusInAdvancedPaths) setAdvancedPaths(true);
  }, [focusHidden, focusTier, focusInAdvancedPaths]);

  // Deep-link consumption: when a focus target is pending (some "in App
  // settings" reference was clicked, possibly from another tab), scroll to the
  // target card, flash it once, focus the target row's input, then clear the
  // target. If the card isn't rendered yet, the target stays pending and this
  // effect re-fires once it appears.
  useEffect(() => {
    // Not on screen until the effect above has opened what it's in.
    if (focus === null || focusHidden || (focusInAdvancedPaths && !advancedPaths)) return;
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
      if (focus.card === FOCUS_CARDS.plugins && row !== null) {
        // Marked until another one is, and the button that installs it ready.
        card.querySelectorAll('.focus-row').forEach(other => other.classList.remove('focus-row'));
        row.classList.add('focus-row');
        (card.querySelector<HTMLElement>('[data-install-all]') ?? row.querySelector('button'))?.focus({ preventScroll: true });
      } else row?.querySelector('input')?.focus();
    }
    clearFocus();
  }, [focus, clearFocus, focusHidden, focusInAdvancedPaths, advancedPaths]);

  const patch = useCallback((partial: Partial<AppConfig>) => {
    dirty.current = true;
    setUnsaved(true);
    setDraft(prev => (prev ? { ...prev, ...partial } : prev));
  }, []);

  /**
   * Brings the dismissed getting-started banner back (the inverse of the
   * banner's ✕). The shared hook carries the re-entry guard; the fresh
   * AppState lands in the store, so the banner reappears on the next render.
   */
  const reopenOnboarding = useCallback(
    () => void run(() => api.reopenOnboarding(), 'reopen_onboarding'),
    [run],
  );

  /**
   * Downloads + installs one companion plugin from the latest release, then
   * mirrors the backend's plugin-dir fill-in into the draft. The shared hook
   * carries the re-entry guard (install and save can't overlap); the pre-check
   * below flips the local `installing` indicator only once the guard is known
   * free, so a second click can't clobber an in-flight install's label. The
   * draft merge keeps other unsaved edits alive — `dirty` stays as it was, so
   * a fresh config re-sync doesn't clobber them.
   */
  const installPlugin = useCallback(
    async (plugin: 'natives' | 'control') => {
      if (busyRef.current) return;
      setInstalling(plugin);
      try {
        await run(async () => {
          const fresh = await api.installCompanionPlugin(plugin);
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
          return fresh;
        }, 'install_companion_plugin');
      } finally {
        setInstalling(null);
      }
    },
    [run, busyRef, refreshPluginStatus],
  );

  /**
   * Installs Kerosene and both companion plugins in one click.
   * Same guard pattern and draft merge as `installPlugin`; the backend's
   * summary notify (0/1/2 failures → Info/Warn/Error) arrives as a telemetry
   * toast, so no extra toast is pushed here — only command-level `Err`
   * (busy / no game dir) is surfaced.
   */
  const installAllPlugins = useCallback(async () => {
    if (busyRef.current) return;
    setInstalling('all');
    try {
      await run(async () => {
        const fresh = await api.installAllCompanionPlugins();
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
        refreshKeroseneStatus();
        return fresh;
      }, 'install_all_companion_plugins');
    } finally {
      setInstalling(null);
    }
  }, [run, busyRef, refreshPluginStatus, refreshKeroseneStatus]);

  /**
   * Downloads + installs Kerosene (the pinned larp zip) into the native mods
   * folder. Same guard pattern as the plugin installs. No draft merge: Kerosene
   * installs straight into the native mods folder and fills no config field, so
   * only the status row needs refreshing afterwards.
   */
  const installKerosene = useCallback(async () => {
    if (busyRef.current) return;
    setInstallingKerosene(true);
    try {
      await run(async () => {
        const fresh = await api.installKerosene();
        refreshKeroseneStatus();
        return fresh;
      }, 'install_kerosene');
    } finally {
      setInstallingKerosene(false);
    }
  }, [run, busyRef, refreshKeroseneStatus]);

  /**
   * Downloads + installs PresentMon itself (the pinned console application)
   * beside the VIceBench executable, then mirrors the backend's
   * `presentmon_exe` fill-in into the draft — same guard and draft-merge
   * pattern as `installPlugin`, since this install (unlike Kerosene) fills a
   * config field the Frame-timing card reads.
   */
  const installPresentMon = useCallback(async () => {
    if (busyRef.current) return;
    setInstallingPresentMon(true);
    try {
      await run(async () => {
        const fresh = await api.installPresentmon();
        setDraft(prev =>
          prev
            ? { ...prev, presentmon_exe: fresh.config.presentmon_exe, window_title_only: false }
            : prev,
        );
        refreshPresentMonStatus();
        return fresh;
      }, 'install_presentmon');
    } finally {
      setInstallingPresentMon(false);
    }
  }, [run, busyRef, refreshPresentMonStatus]);

  if (state === null || draft === null) return null;

  const hw = state.hardware;
  const autoName =
    state.runner.auto !== null
      ? state.runner.options.find(o => o.id === state.runner.auto)?.display_name ?? null
      : null;

  const runnerOptions: DDOption[] = [
    { value: '', label: 'Auto-detect' },
    ...state.runner.options.map(runnerChoice),
  ];

  // The quick-glance strip's "Runner" value: the pinned pick's display name,
  // falling back to the auto-detected layer, same precedence as RunnerCard's
  // "Detected: …" copy.
  const runnerStripValue =
    (state.runner.pick !== null
      ? state.runner.options.find(o => o.id === state.runner.pick)?.display_name
      : undefined) ?? autoName ?? 'Not detected';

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
    !draft.window_title_only && draft.presentmon_exe !== null && draft.presentmon_exe.trim() !== '' ? 'PresentMon' : 'WindowCaption';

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
    // The shared hook carries the re-entry guard (same rationale as before):
    // a double-click on Save must not fire `save_app_config` twice before
    // `busy` re-renders.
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
    void run(async () => {
      const fresh = await api.saveAppConfig(next);
      setDraft(fresh.config);
      dirty.current = false;
      setUnsaved(false);
      return fresh;
    }, 'save_app_config');
  };

  return (
    <>
      {/* ── Quick glance ─────────────────────────────────────────────
          GPU / driver / runner at a glance, before the detail cards below. */}
      <div className="as-strip">
        <div className="as-strip-item">
          <span className="as-strip-icon">
            <CpuIcon />
          </span>
          <span className="as-strip-text">
            <div className="label">GPU</div>
            <div className="value">{hw.gpu_name}</div>
          </span>
        </div>
        <div className="as-strip-item">
          <span className="as-strip-icon">
            <GitBranchIcon />
          </span>
          <span className="as-strip-text">
            <div className="label">Driver</div>
            <div className="value">{state.driver_label !== '' ? state.driver_label : 'Not detected'}</div>
          </span>
        </div>
        <div className="as-strip-item">
          <span className="as-strip-icon">
            <RocketIcon />
          </span>
          <span className="as-strip-text">
            <div className="label">Runner</div>
            <div className="value">{runnerStripValue}</div>
          </span>
        </div>
      </div>

      {/* ── Day to day: the controls a benchmarking session actually touches ── */}
      <TierGroup
        title="Day to day"
        subtitle="the controls you touch most runs"
        collapsed={isTierCollapsed('daily')}
        onToggle={() => toggleTier('daily')}
      >
        <RunDefaultsCard draft={draft} patch={patch} />
        <HotkeysCard draft={draft} patch={patch} />
        <HudCard draft={draft} patch={patch} moveTile={moveTile} setTileVisible={setTileVisible} />
        <HardwareCard
          hw={hw}
          driverLabel={state.driver_label}
          busy={busy}
          onRefresh={() => void run(() => api.refreshHardware())}
        />
      </TierGroup>

      {/* ── Set up once: point VIceBench at the game, then forget it ───── */}
      <TierGroup
        title="Set up once"
        subtitle="point VIceBench at the game once, then leave it"
        collapsed={isTierCollapsed('setup')}
        onToggle={() => toggleTier('setup')}
      >
        <PathsCard
          draft={draft}
          options={state.runner.options}
          patch={patch}
          pickFolderInto={pickFolderInto}
          pickFileInto={pickFileInto}
          advancedOpen={advancedPaths}
          setAdvancedOpen={setAdvancedPaths}
        />
        <PluginsCard
          pluginStatus={pluginStatus}
          pluginStatusFailed={pluginStatusFailed}
          keroseneStatus={keroseneStatus}
          keroseneStatusFailed={keroseneStatusFailed}
          presentMonStatus={presentMonStatus}
          presentMonStatusFailed={presentMonStatusFailed}
          installing={installing}
          setupWaiting={state.setup_waiting}
          installingKerosene={installingKerosene}
          installingPresentMon={installingPresentMon}
          busy={busy}
          onInstallPlugin={plugin => void installPlugin(plugin)}
          onInstallAll={() => void installAllPlugins()}
          onInstallKerosene={() => void installKerosene()}
          onInstallPresentMon={() => void installPresentMon()}
          onRetryPluginStatus={refreshPluginStatus}
          onRetryKeroseneStatus={refreshKeroseneStatus}
          onRetryPresentMonStatus={refreshPresentMonStatus}
        />
        <RunnerCard
          pick={state.runner.pick}
          options={runnerOptions}
          autoName={autoName}
          busy={busy}
          onPick={runner => void run(() => api.setRunnerPick(runner))}
          addNewSettings={draft.auto_apply_additive}
          onAddNewSettings={on => patch({ auto_apply_additive: on })}
        />
      </TierGroup>

      {/* ── Advanced: the setup checklist, measurement tuning and diagnostics —
          set once or checked only when something seems off. Frame timing
          keeps its own nested disclosure (it was already one card collapsed
          inside another before this tier existed). */}
      <TierGroup
        title="Advanced"
        subtitle="tuning, diagnostics, and the setup checklist"
        collapsed={isTierCollapsed('advanced')}
        onToggle={() => toggleTier('advanced')}
      >
        {/* Only while the banner is dismissed: the ✕ hides it for good, so
            this is the way back. Renders nowhere else, so it never competes
            with the banner itself. */}
        {state.config.onboarding_dismissed && (
          <GettingStartedCard busy={busy} onReopen={() => void reopenOnboarding()} />
        )}
        <FrameTimingCard draft={draft} patch={patch} frameSource={frameSource} presentMonPath={presentMonStatus?.installed ? presentMonStatus.exe_path : null} adapterOptions={adapterOptions} />
        <ContractCard
          report={contractReport}
          failed={contractFailed}
          options={state.runner.options}
          busy={busy}
          onRecheck={refreshContractReport}
        />
        <ErrorLogCard busy={busy} onExport={() => void run(() => api.exportErrorLogDialog())} />
        <ThirdPartyCreditsCard />
      </TierGroup>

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