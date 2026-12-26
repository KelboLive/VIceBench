/**
 * The App settings tab, in five pages with a search over all of them. Nothing here
 * has a Save button: changes save themselves (`appsettings/useAutosave.ts`), with a
 * pill to undo the last one. The layer pick, the build and driver names and the
 * installs are commands of their own.
 *
 * Every page stays mounted, so a search finds what's on the others, and a link
 * from another tab (`lib/focus.ts`) can open the page its card is on.
 *
 * - `appsettings/behavior-cards.tsx` — how it runs and looks
 * - `appsettings/setup-cards.tsx`    — where things are, and what's wrong
 * - `appsettings/useSettingsSearch.ts` — the search
 */
import { runnerChoice } from '../lib/runners';
import { useAutosave } from './appsettings/useAutosave';
import { useCallback, useEffect, useRef, useState } from 'react';
import {
  api,
  type AdapterRow,
  type CompanionPluginStatus,
  type ContractCheckReport,
  type FrameSourceKind,
  type HudTileId,
  type KeroseneStatus,
  type PresentMonStatus,
} from '../lib/api';
import { useLive, useStore } from '../state';
import { useCommandRunner } from '../lib/useCommandRunner';
import type { DDOption } from '../components/Dropdown';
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
import { UpdatesCard } from './appsettings/UpdatesCard';
import { useSettingsSearch } from './appsettings/useSettingsSearch';

const PAGES = [
  { id: 'benchmarks', label: 'Benchmarks' },
  { id: 'hud', label: 'HUD' },
  { id: 'keys', label: 'Keys' },
  { id: 'game', label: 'Game and plugins' },
  { id: 'trouble', label: 'Troubleshooting' },
] as const;
type PageId = (typeof PAGES)[number]['id'];

/** The page each card another tab links to is on. */
const CARD_PAGE: Record<string, PageId> = {
  [FOCUS_CARDS.paths]: 'game',
  [FOCUS_CARDS.runner]: 'game',
  [FOCUS_CARDS.plugins]: 'game',
  [FOCUS_CARDS.errorlog]: 'trouble',
};

export function AppSettings() {
  const { state, applyState, pushToast, focus, clearFocus } = useStore();
  const { live } = useLive();

  const page = useRef<HTMLDivElement>(null);
  const { draft, patch, flush, status, undo, retry } = useAutosave({
    config: state?.config ?? null,
    busy: (live?.run ?? state?.run ?? null) !== null || (live?.playing ?? state?.playing ?? false),
    within: page,
    applyState,
    onError: message => pushToast(message, 'Error'),
  });
  const [adapters, setAdapters] = useState<AdapterRow[]>([]);
  // Busy-guarded command runner (shared hook — see lib/useCommandRunner).
  // `busyRef` is exposed so the install commands can pre-check the guard
  // before flipping their own `installing` indicator.
  const { busy, run, commit, busyRef } = useCommandRunner('App settings command');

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

  const [open, setOpen] = useState<PageId>('benchmarks');
  const [query, setQuery] = useState('');
  useSettingsSearch(page, query);
  const [advancedPaths, setAdvancedPaths] = useState(false);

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
  const activeLayer = state?.runner.auto ?? null;
  const pluginTrouble = state?.plugin_need?.trouble ?? null;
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
    // Another layer, or an install from the notice at the top.
    activeLayer,
    pluginTrouble,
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

  // The page a linked card is on has to open before it can be scrolled to.
  const focusPage = focus === null ? undefined : CARD_PAGE[focus.card];
  const focusHidden = focusPage !== undefined && (open !== focusPage || query !== '');
  const focusInAdvancedPaths =
    focus !== null && focus.card === FOCUS_CARDS.paths && (focus.row === FOCUS_ROWS.natives || focus.row === FOCUS_ROWS.kerosene);
  useEffect(() => {
    if (focusHidden && focusPage !== undefined) {
      setQuery('');
      setOpen(focusPage);
    }
    if (focusInAdvancedPaths) setAdvancedPaths(true);
  }, [focusHidden, focusPage, focusInAdvancedPaths]);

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
   * Installs one companion plugin. The shared hook carries the re-entry guard; the
   * pre-check below flips the local `installing` indicator only once the guard is
   * known free, so a second click can't clobber an in-flight install's label.
   */
  const installPlugin = useCallback(
    async (plugin: 'natives' | 'control') => {
      if (busyRef.current) return;
      setInstalling(plugin);
      try {
        await run(async () => {
          const fresh = await api.installCompanionPlugin(plugin);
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
   * Same guard pattern as `installPlugin`; the backend's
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
        refreshPresentMonStatus();
        return fresh;
      }, 'install_presentmon');
    } finally {
      setInstallingPresentMon(false);
    }
  }, [run, busyRef, refreshPresentMonStatus]);

  if (state === null || draft === null) return null;

  const searching = query.trim() !== '';
  const shown = (id: PageId) => searching || open === id;

  const hw = state.hardware;
  const autoName =
    state.runner.auto !== null
      ? state.runner.options.find(o => o.id === state.runner.auto)?.display_name ?? null
      : null;

  const runnerOptions: DDOption[] = [
    { value: '', label: 'Auto-detect' },
    ...state.runner.options.map(runnerChoice),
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

  // ── HUD overlay customization helpers ─────────────────────────────────

  /** Moves a tile to another place in the arrangement. */
  const moveTile = (from: number, to: number) => {
    const next = draft.hud.tiles.slice();
    if (from === to || to < 0 || to >= next.length) return;
    next.splice(to, 0, ...next.splice(from, 1));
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

  return (
    <div
      ref={page}
      className={searching ? 'as-searching' : undefined}
      onBlur={flush}
      onKeyDown={e => {
        if (e.key === 'Enter' && e.target instanceof HTMLInputElement) flush();
      }}
    >
      <div className="page-head">
        <h2>App settings</h2>
        <span className="meta-fine">Changes save by themselves</span>
        <span className="spacer" />
        <input
          type="text"
          className="as-find"
          aria-label="Find a setting"
          placeholder="Find a setting"
          value={query}
          onChange={e => setQuery(e.target.value)}
        />
      </div>

      <div className="as-tabs" role="group" aria-label="Kinds of settings">
        {PAGES.map(p => (
          <button
            key={p.id}
            type="button"
            aria-pressed={!searching && open === p.id}
            onClick={() => {
              setQuery('');
              setOpen(p.id);
            }}
          >
            {p.label}
          </button>
        ))}
      </div>

      {searching && <p className="desc as-nothing">Nothing by that name. Try “key”, “HUD” or “folder”.</p>}

      <div className="as-page" hidden={!shown('benchmarks')}>
        <RunDefaultsCard
          draft={draft}
          patch={patch}
          buildLabel={state.build_label}
          onBuildLabel={label => void commit(() => api.setBuildLabel(label))}
          driverLabel={state.driver_label}
          onDriverLabel={label => void commit(() => api.setDriverLabel(label))}
        />
        <UpdatesCard
          atStartup={draft.check_for_updates}
          onAtStartup={on => patch({ check_for_updates: on })}
        />
      </div>

      <div className="as-page" hidden={!shown('hud')}>
        <HudCard draft={draft} patch={patch} moveTile={moveTile} setTileVisible={setTileVisible} />
      </div>

      <div className="as-page" hidden={!shown('keys')}>
        <HotkeysCard draft={draft} patch={patch} />
      </div>

      <div className="as-page" hidden={!shown('game')}>
        <RunnerCard
          pick={state.runner.pick}
          options={runnerOptions}
          autoName={autoName}
          busy={busy}
          onPick={runner => void run(() => api.setRunnerPick(runner))}
          addNewSettings={draft.auto_apply_additive}
          onAddNewSettings={on => patch({ auto_apply_additive: on })}
        />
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
      </div>

      <div className="as-page" hidden={!shown('trouble')}>
        <ContractCard
          report={contractReport}
          failed={contractFailed}
          options={state.runner.options}
          busy={busy}
          onRecheck={refreshContractReport}
        />
        <ErrorLogCard busy={busy} onExport={() => void run(() => api.exportErrorLogDialog())} />
        {state.config.onboarding_dismissed && (
          <GettingStartedCard busy={busy} onReopen={() => void reopenOnboarding()} />
        )}
        <HardwareCard
          hw={hw}
          driverLabel={state.driver_label}
          busy={busy}
          onRefresh={() => void run(() => api.refreshHardware())}
        />
        <FrameTimingCard
          draft={draft}
          patch={patch}
          frameSource={frameSource}
          presentMonPath={presentMonStatus?.installed ? presentMonStatus.exe_path : null}
          adapterOptions={adapterOptions}
        />
        <ThirdPartyCreditsCard />
      </div>

      {status !== 'idle' && (
        <div className="save-pill sticky" role="status">
          <span className="change-count">
            {status === 'saved'
              ? 'Saved'
              : status === 'undone'
                ? 'Changed back'
                : status === 'waiting'
                  ? 'Saves when the run is over'
                  : 'Not saved'}
          </span>
          {status === 'saved' && (
            <button type="button" className="btn ghost" onClick={undo}>
              Undo
            </button>
          )}
          {status === 'failed' && (
            <button type="button" className="btn teal" onClick={retry}>
              Try again
            </button>
          )}
        </div>
      )}

      {/* ── Support ──────────────────────────────────────────────────── */}
      <div className="subbar">
        <span className="meta-fine">VIceBench is free — if it helps, fuel the next release.</span>
        <span className="spacer" />
        <DonateLink />
      </div>
    </div>
  );
}