/**
 * Game settings — the React port of the egui `ui/game_settings.rs` tab.
 *
 * The settings.ini editor: every option the active layer's registry knows
 * about, grouped Picture / HDR tuning / Experimental exactly like the old UI
 * (Picture keys starting with "hdr" split off into HDR tuning), each row with
 * its real label, description, a themed dropdown of only the values the
 * setting accepts, a compact restart badge when the change only lands on the
 * next launch, and the env var that overrides it. Below the groups: the
 * launch-only settings (passed as a launch option instead of written to the
 * file) and — collapsed under "Show what will be written" — the raw
 * settings.ini preview of what the editor would write. Experimental starts
 * collapsed too; the caveat stays visible in its head. The
 * search box sits at the top of the tab; the Reset/Save subbar only appears
 * once a setting is staged, and then pins to the bottom of the scrollport so
 * the save controls stay reachable on the long list.
 *
 * Hybrid editor: a layer that ships no settings registry (a runtime layer with
 * no vendored registry and no override applied — `settings.has_registry` is
 * false) has no typed surface to render. The tab then falls back to
 * `RawEditorCard`, which reads the file's text (`read_settings_raw`) and saves
 * it byte-for-byte (`write_settings_raw`). The search subbar, restart banner
 * and typed save/reset subbar are hidden in that mode; the registry-update
 * card stays, since applying an upstream registry flips the layer to the typed
 * editor on the next state snapshot.
 *
 * Persistence: the backend's `settings_pending` map is the single source of
 * truth. Each dropdown change calls `set_setting_pending(key, token)` with the
 * RAW ini token (`Choice.text`, never the numeric `Choice.value`); choosing
 * "Default" sends an empty token, which removes the key. `save_settings` then
 * writes that map to settings.ini, and `clear_settings_pending` backs the
 * "Reset to Defaults" button. There is no frontend-local overlay — what you
 * see is exactly what the backend would write. In raw mode there is no pending
 * map: the editor text is the whole file, and Save writes it straight back.
 *
 * This file owns the tab's STATE: the search filter, per-group collapse, the
 * busy guard, the "Copied" feedback timer, the raw editor's text/loading state,
 * and the runtime-registry check/apply/discard state. The cards live in
 * `./gamesettings/` so each one is a small presentational component with
 * explicit props:
 *
 * - `gamesettings/meta.ts`           — group definitions + the grouping rule
 *                                      (groupOf is re-exported below so the
 *                                      unit test keeps importing it from here)
 * - `gamesettings/setting-row.tsx`   — one registry setting row
 * - `gamesettings/group-card.tsx`    — a collapsible group card
 * - `gamesettings/registry-update.tsx` — the check → review → apply flow
 * - `gamesettings/launch-only-card.tsx` — the launch-only settings card
 * - `gamesettings/ini-preview-card.tsx` — the raw settings.ini preview
 * - `gamesettings/raw-editor-card.tsx` — the raw settings.ini editor fallback
 *
 * The components render the same DOM the monolith produced, so the
 * behavior-based tests (DOM queries) stay green.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import { api, type LayerFreshnessRow, type RegistryUpdateCheck, type RegistryUpdateStatus, type SettingRow } from '../lib/api';
import { useCommandRunner } from '../lib/useCommandRunner';
import { useConfirmDialog } from '../lib/useConfirmDialog';
import { useCopiedFeedback } from '../lib/useCopiedFeedback';
import { useStore } from '../state';
import { EmptyNote, SearchIcon } from '../components/EmptyNote';
import { WarnBanner } from '../components/WarnBanner';
import { FOCUS_CARDS, layerRow } from '../lib/focus';
import { SettingsLink } from '../components/SettingsLink';
import { GROUPS, groupOf, rowsOf } from './gamesettings/meta';
import { SettingRowCard } from './gamesettings/setting-row';
import { GroupCard } from './gamesettings/group-card';
import { describesItself } from '../lib/runners';
import { RegistryUpdateCard } from './gamesettings/registry-update';
import { LaunchOnlyCard } from './gamesettings/launch-only-card';
import { IniPreviewCard } from './gamesettings/ini-preview-card';
import { RawEditorCard } from './gamesettings/raw-editor-card';

export { groupOf } from './gamesettings/meta';

export function GameSettings() {
  const { state, applyState, layerName, pushToast } = useStore();

  const [filter, setFilter] = useState('');
  const [onlyChanged, setOnlyChanged] = useState(false);
  /** Collapse state per group; frontend-only. What matters most starts open. */
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  // Busy-guarded command runner (shared hook — see lib/useCommandRunner).
  const { busy, run } = useCommandRunner('game settings command');
  const { requestConfirm, confirmDialog } = useConfirmDialog();
  /** Brief "Copied" feedback on the Copy button (shared hook —
   *  see lib/useCopiedFeedback). */
  const { copied, copy } = useCopiedFeedback();

  // ── Runtime registry update state ─────────────────────────────────────
  /** The status line (active override + provenance), refreshed on mount. */
  const [regStatus, setRegStatus] = useState<RegistryUpdateStatus | null>(null);
  /** The checked diff awaiting review; null = nothing checked yet. */
  const [regCheck, setRegCheck] = useState<RegistryUpdateCheck | null>(null);
  /** True while the check/apply command is in flight. */
  const [regBusy, setRegBusy] = useState(false);
  const regBusyRef = useRef(false);
  /** What the background freshness pass found for every layer (badge source). */
  const [freshness, setFreshness] = useState<LayerFreshnessRow[] | null>(null);

  // Refresh the status on mount, and again whenever the active runner
  // changes — each runner has its own cached pending check and override, so
  // a status/review panel left over from the previous runner would otherwise
  // misrepresent this one (local-only command — no network). The cancelled
  // guard drops a response that lands after the runner changed mid-fetch, so
  // the previous runner's status can't overwrite the new one's.
  useEffect(() => {
    let cancelled = false;
    api
      .registryUpdateStatus()
      .then(status => {
        if (!cancelled) setRegStatus(status);
      })
      .catch(() => {
        // Status is informational; a failure just leaves the card neutral.
      });
    return () => {
      cancelled = true;
    };
  }, [state?.runner.auto]);

  // Same trigger as the status refresh: the badge follows the active runner,
  // and the background pass may have covered more layers since the last fetch
  // (local-only — reads the stored results, no network). Same cancelled guard.
  useEffect(() => {
    let cancelled = false;
    api
      .layerFreshness()
      .then(rows => {
        if (!cancelled) setFreshness(rows);
      })
      .catch(() => {
        // Informational; a failure just leaves the badge absent.
      });
    return () => {
      cancelled = true;
    };
  }, [state?.runner.auto]);

  // An unapplied reviewed diff belongs to the runner that was active when it
  // was checked — switching runners invalidates it instead of leaving a
  // stale review panel (and its Apply button) showing against the new one.
  useEffect(() => {
    setRegCheck(null);
  }, [state?.runner.auto]);

  /** Run the registry check: fetch + diff, cache for review. */
  const onCheck = useCallback(() => {
    if (regBusyRef.current) return;
    regBusyRef.current = true;
    setRegBusy(true);
    api
      .checkRegistryUpdate()
      .then(check => {
        setRegCheck(check);
        setRegStatus(prev => (prev === null ? prev : { ...prev, check_pending: true }));
      })
      .catch(err => {
        console.error('registry check failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      })
      .finally(() => {
        regBusyRef.current = false;
        setRegBusy(false);
      });
  }, [pushToast]);

  /** Apply the checked registry: persist + swap the override store. */
  const onApply = useCallback(() => {
    if (regBusyRef.current) return;
    regBusyRef.current = true;
    setRegBusy(true);
    api
      .applyRegistryUpdate()
      .then(state => {
        applyState(state);
        setRegCheck(null);
        setRegStatus(prev => (prev === null ? prev : { ...prev, active: true, check_pending: false }));
      })
      .catch(err => {
        console.error('registry apply failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      })
      .finally(() => {
        regBusyRef.current = false;
        setRegBusy(false);
      });
  }, [applyState, pushToast]);

  /**
   * Discard the checked diff without applying anything. Clears the local
   * review panel immediately, then clears the backend's cached pending check
   * too — otherwise `registry_update_status`'s `check_pending` keeps
   * reporting `true` after this visible Discard (the backend has no way to
   * know the review was dismissed otherwise). Best-effort: a failure here
   * just leaves the status stale until the next check/apply, so it's logged
   * rather than toasted on top of an action the user already considers done.
   */
  const onDiscard = useCallback(() => {
    setRegCheck(null);
    setRegStatus(prev => (prev === null ? prev : { ...prev, check_pending: false }));
    api
      .discardRegistryUpdate()
      .then(applyState)
      .catch(err => {
        console.error('discard registry update failed', err);
      });
  }, [applyState]);

  const runnerAuto = state?.runner.auto ?? null;
  const settingsPath = state?.settings.path ?? null;
  const hasRegistry = state?.settings.has_registry ?? false;
  // Raw mode: a layer with no registry, once there's a runner and a file to
  // edit (the two early-return cards cover the missing-runner/file cases).
  const rawMode = !hasRegistry && runnerAuto !== null && settingsPath !== null;

  // ── Raw editor state (registry-less layers) ───────────────────────────
  const [rawText, setRawText] = useState('');
  const [rawOriginal, setRawOriginal] = useState('');
  const [rawLoading, setRawLoading] = useState(false);
  const [rawError, setRawError] = useState<string | null>(null);

  // Load the file's text when raw mode is active, and again whenever the
  // runner or the settings.ini path changes — the previous layer's text would
  // otherwise be saved over this layer's file.
  useEffect(() => {
    if (!rawMode) return;
    let cancelled = false;
    setRawLoading(true);
    setRawError(null);
    api
      .readSettingsRaw()
      .then(text => {
        if (cancelled) return;
        setRawText(text);
        setRawOriginal(text);
      })
      .catch(err => {
        if (cancelled) return;
        setRawError(err instanceof Error ? err.message : String(err));
        setRawText('');
        setRawOriginal('');
      })
      .finally(() => {
        if (!cancelled) setRawLoading(false);
      });
    return () => {
      cancelled = true;
    };
  }, [rawMode, runnerAuto, settingsPath]);

  const rawDirty = rawText !== rawOriginal;

  /** Save the raw editor text, then re-baseline so the editor reads clean. */
  const onSaveRaw = () => {
    if (!rawDirty) return;
    const text = rawText;
    void run(async () => {
      const next = await api.writeSettingsRaw(text);
      setRawOriginal(text);
      return next;
    });
  };

  if (state === null) return null;

  const settings = state.settings;

  // The backend's pending map is the source of truth. A key absent from it is
  // at Default (nothing written for it on save).
  const pending = settings.pending;
  const values = settings.values;

  // Whole-map dirty check, mirroring egui's `settings_pending != settings_values`.
  const pendingKeys = Object.keys(pending);
  const dirty =
    pendingKeys.length !== Object.keys(values).length ||
    pendingKeys.some(k => pending[k] !== values[k]);

  /** Per-row dirty: this key's pending differs from what's in the file. */
  const isDirty = (key: string): boolean => pending[key] !== values[key];

  // The save pill's "N settings changed" count: every key staged differently
  // from what's in the file, in either map (a key dropped back to Default
  // still counts as a change even though it's then absent from `pending`).
  const changedKeys = new Set([...Object.keys(pending), ...Object.keys(values)]);
  const changedCount = [...changedKeys].filter(isDirty).length;

  /** Stage one edit: empty token = Default (key removed). Token is raw Choice.text. */
  const setKey = (key: string, token: string) => {
    void run(() => api.setSettingPending(key, token));
  };

  // ── Filter + grouping (egui: label lowercased contains, or key contains) ──
  const q = filter.trim().toLowerCase();
  const keep = (row: SettingRow): boolean =>
    (!onlyChanged || pending[row.key] !== undefined || isDirty(row.key)) &&
    (q === '' || row.label.toLowerCase().includes(q) || row.key.toLowerCase().includes(q));
  const visible = settings.registry.filter(keep);

  // Looking for something: show where it is.
  const looking = q !== '' || onlyChanged;
  const isCollapsed = (id: string) => !looking && (collapsed[id] ?? id !== firstGroup);
  const firstGroup = GROUPS.find(def => settings.registry.some(row => groupOf(row) === def.id))?.id;
  const groups = GROUPS.map(def => ({
    def,
    rows: rowsOf(def.id, visible),
  }));

  // ── Raw ini preview: the pending map as raw tokens, never display-formatted ──
  const pendingMap: Array<[string, string]> = Object.entries(pending);
  const iniText =
    '[ViceBench]\n' + pendingMap.map(([key, value]) => `${key}=${value}`).join('\n');

  const copyIni = () => {
    void copy(iniText);
  };

  // ── Reset to Defaults: clear every staged edit back to Default ──────────
  // Every staged (unsaved) tuning edit is discarded in one click, so confirm
  // when something is staged — same discipline as scene/run/session deletes.
  // Saved settings are safe either way; this only guards the draft.
  const onReset = () => {
    if (!dirty) {
      void run(() => api.clearSettingsPending());
      return;
    }
    requestConfirm(
      'Reset all staged changes to defaults? Your unsaved edits will be discarded.',
      () => void run(() => api.clearSettingsPending()),
      'Reset',
    );
  };

  // Save needs a path, a runner, no command in flight, and something changed.
  const canSave = settingsPath !== null && runnerAuto !== null && !busy && dirty;

  // Why the Save button is disabled (null when it's enabled) — the button
  // carries it as a title so a disabled control explains itself instead of
  // leaving the user guessing. The "nothing changed yet" case can't reach
  // here: the save bar only renders once something is staged (`dirty`).
  const saveDisabledReason =
    runnerAuto === null
      ? 'No compatibility layer picked yet — choose one in App settings, Layer.'
      : settingsPath === null
        ? `${layerName}'s settings.ini wasn't found yet.`
        : busy
          ? 'A command is in flight.'
          : null;

  return (
    <>
      {/* ── Search subbar (typed editor only — raw mode has nothing to search) ── */}
      {hasRegistry && (
        <div className="page-head">
          <h2>Game settings</h2>
          <span className="spacer" />
          <span className="search-wrap">
            <SearchIcon />
            <input
              type="text"
              aria-label="Search settings"
              placeholder="Search settings"
              value={filter}
              onChange={e => setFilter(e.target.value)}
            />
          </span>
          <button
            type="button"
            className={onlyChanged ? 'btn primary' : 'btn'}
            aria-pressed={onlyChanged}
            onClick={() => setOnlyChanged(o => !o)}
          >
            Only what I changed
          </button>
        </div>
      )}

      {/* ── The game only reads the file when it starts ─────────────────── */}
      {(dirty || rawDirty) && state.attached && (
        <WarnBanner>
          <b>The game is open.</b> It reads these settings when it starts, so restart it after saving
          to use them.
        </WarnBanner>
      )}

      {/* ── No runner / no file yet: the two early-return cards ────────── */}
      {runnerAuto === null ? (
        <div className="card">
          <p className="desc">
            No compatibility layer picked yet. Choose one in{' '}
            <SettingsLink card={FOCUS_CARDS.runner}>App settings</SettingsLink> — once the game has
            run at least once, its settings.ini is found automatically.
          </p>
        </div>
      ) : settingsPath === null ? (
        <div className="card">
          <p className="desc">
            {layerName}&apos;s settings.ini wasn&apos;t found yet. Set its folder in{' '}
            <SettingsLink card={FOCUS_CARDS.paths} row={layerRow(runnerAuto)}>
              App settings
            </SettingsLink>{' '}
            — once the game has run at least once to create the file.
          </p>
        </div>
      ) : !hasRegistry ? (
        /* ── No registry: the raw settings.ini editor fallback ────────── */
        <RawEditorCard
          layerName={layerName}
          path={settingsPath}
          text={rawText}
          dirty={rawDirty}
          loading={rawLoading}
          error={rawError}
          busy={busy}
          onEdit={setRawText}
          onSave={onSaveRaw}
        />
      ) : (
        <>
          {/* ── Setting groups ─────────────────────────────────────────── */}
          {groups.map(({ def, rows }) =>
            rows.length === 0 ? null : (
              <GroupCard
                key={def.id}
                id={def.id}
                title={def.title}
                subtitle={def.subtitle}
                rows={rows}
                collapsed={isCollapsed(def.id)}
                onToggle={() => setCollapsed(prev => ({ ...prev, [def.id]: !isCollapsed(def.id) }))}
                renderRow={row => (
                  <SettingRowCard
                    key={row.key}
                    row={row}
                    value={pending[row.key] ?? ''}
                    disabled={busy}
                    onSet={token => setKey(row.key, token)}
                  />
                )}
              />
            ),
          )}

          {visible.length === 0 && (
            <EmptyNote icon={<SearchIcon />}>
              {onlyChanged && q === '' ? 'You haven’t changed anything. Every setting is at its default.' : 'No settings match. Try a shorter search.'}
            </EmptyNote>
          )}

          {/* ── Launch-only settings ───────────────────────────────────── */}
          {settings.launch_only.length > 0 && (
            <LaunchOnlyCard items={settings.launch_only} layerName={layerName} />
          )}

          {/* ── Raw settings.ini preview ───────────────────────────────── */}
          <IniPreviewCard pendingMap={pendingMap} copied={copied} onCopy={copyIni} />
        </>
      )}

      {/* ── Runtime registry update (check → review → apply) ──────────── */}
      {describesItself(runnerAuto) ? (
        hasRegistry && (
          <p className="desc">
            These come from {layerName}&apos;s own settings file. Its menu in the game, on F1, has more.
          </p>
        )
      ) : (
        <RegistryUpdateCard
          status={regStatus}
          check={regCheck}
          busy={regBusy}
          onCheck={onCheck}
          onApply={onApply}
          onDiscard={onDiscard}
          activeRunner={runnerAuto}
          freshness={freshness}
        />
      )}

      {/* ── Save/reset subbar ───────────────────────────────────────────
          Only rendered once a setting is staged (`dirty`), so the bar shows
          up exactly when there's something to save or reset. It sits at the
          end of the tab and is pinned to the bottom of <main>'s scrollport
          with `.subbar.sticky` (globals.css), so the save controls stay
          reachable while the long settings list scrolls — same placement as
          App Settings. The search box stays at the top of the tab, where
          filtering is expected. Hidden in raw mode — the raw editor carries
          its own Save button. */}
      {hasRegistry && dirty && (
        <div className="save-pill sticky">
          <span className="change-count">
            {changedCount} setting{changedCount === 1 ? '' : 's'} changed
          </span>
          <button type="button" className="btn ghost" disabled={busy} onClick={onReset}>
            Reset to Defaults
          </button>
          <button
            type="button"
            className="btn teal"
            disabled={!canSave}
            title={saveDisabledReason ?? undefined}
            onClick={() => void run(() => api.saveSettings())}
          >
            Save settings.ini
          </button>
        </div>
      )}

      {confirmDialog}
    </>
  );
}