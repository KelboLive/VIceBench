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
 * file) and a raw settings.ini preview of what the editor would write. The
 * search box sits at the top of the tab; the Reset/Save subbar only appears
 * once a setting is staged, and then pins to the bottom of the scrollport so
 * the save controls stay reachable on the long list.
 *
 * Persistence: the backend's `settings_pending` map is the single source of
 * truth. Each dropdown change calls `set_setting_pending(key, token)` with the
 * RAW ini token (`Choice.text`, never the numeric `Choice.value`); choosing
 * "Default" sends an empty token, which removes the key. `save_settings` then
 * writes that map to settings.ini, and `clear_settings_pending` backs the
 * "Reset to Defaults" button. There is no frontend-local overlay — what you
 * see is exactly what the backend would write.
 *
 * Uses existing globals.css classes (`.subbar`, `.search-wrap`,
 * `.banner.warn`, `.card`, `.group-card`, `.group-head`, `.kv`, `.pill`,
 * `.env-line`, `.ini-head`, `pre.ini`, `.btn`) plus the ported `.badge-restart`
 * chip — no native `<select>`, no jarring motion.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import type { ReactElement } from 'react';
import {
  api,
  type AppState,
  type RegistryDiffRow,
  type RegistryUpdateCheck,
  type RegistryUpdateStatus,
  type SettingRow,
} from '../lib/api';
import { useStore } from '../state';
import { Dropdown, type DDOption } from '../components/Dropdown';
import { Pill } from '../components/Pill';
import { EmptyNote, SearchIcon } from '../components/EmptyNote';
import { FOCUS_CARDS, layerRow } from '../lib/focus';
import { SettingsLink } from '../components/SettingsLink';
import { dispVal } from '../lib/format';

// ── Group definitions (egui render order: Picture, HDR tuning, Experimental) ─

interface GroupDef {
  id: string;
  title: string;
  subtitle: string;
}

const GROUPS: GroupDef[] = [
  { id: 'picture', title: 'Picture', subtitle: 'tested on this layer' },
  { id: 'hdr', title: 'HDR tuning', subtitle: 'only matters with HDR10 on' },
  {
    id: 'experimental',
    title: 'Experimental',
    subtitle: 'effect on this host not fully confirmed — change one at a time',
  },
];

/** The old UI's grouping: Picture keys starting with "hdr" are HDR tuning. */
export function groupOf(row: SettingRow): string {
  if (row.page === 'untested') return 'experimental';
  return row.key.startsWith('hdr') ? 'hdr' : 'picture';
}

// ── Row primitives ───────────────────────────────────────────────────────────

/** One registry setting: label + restart pill, value control, about + env. */
function SettingRowCard(props: {
  row: SettingRow;
  /** The backend's pending token for this key; '' means Default. */
  value: string;
  /** True while a command is in flight — disables the control. */
  disabled: boolean;
  onSet: (token: string) => void;
}): ReactElement {
  const { row } = props;
  const restart = row.when.kind === 'start';
  // Option value is the RAW token (Choice.text); the label is display-formatted.
  const options: DDOption[] = [
    { value: '', label: 'Default' },
    ...row.choices.map(c => ({ value: c.text, label: dispVal(c.text) })),
  ];

  return (
    <div className={restart ? 'kv restart' : 'kv'}>
      <span className="key">
        {row.label}
        {restart && (
          <span className="badge-restart" title={row.when.reason ?? undefined}>
            restart
          </span>
        )}
      </span>
      <span className="val">
        <Dropdown
          value={props.value}
          options={options}
          onChange={props.onSet}
          disabled={props.disabled}
          ariaLabel={row.label}
        />
      </span>
      <span className="about">
        {row.about}
        {row.env !== null && (
          <span className="env-line">
            Overridable via <span className="env-name">{row.env}</span>
          </span>
        )}
      </span>
    </div>
  );
}

/** A collapsible group card with the "{n} settings, {subtitle}" header. */
function GroupCard(props: {
  title: string;
  subtitle: string;
  rows: SettingRow[];
  collapsed: boolean;
  onToggle: () => void;
  renderRow: (row: SettingRow) => ReactElement;
}): ReactElement {
  return (
    <div className={props.collapsed ? 'card group-card collapsed' : 'card group-card'}>
      <div
        className="group-head clickable"
        role="button"
        tabIndex={0}
        aria-expanded={props.collapsed ? 'false' : 'true'}
        onClick={props.onToggle}
        onKeyDown={e => {
          if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            props.onToggle();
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
        <h3>{props.title}</h3>
        <span className="muted group-sub">
          {props.rows.length} settings, {props.subtitle}
        </span>
      </div>
      <div className="group-body">{props.rows.map(props.renderRow)}</div>
    </div>
  );
}

// ── Runtime registry update (check → review → apply) ────────────────────────

/** One changed setting in the diff: before → after, with the changed fields. */
function ChangeRow(props: { change: RegistryDiffRow['changed'][number] }): ReactElement {
  const { change } = props;
  return (
    <div className="kv" key={change.key}>
      <span className="key">
        {change.after.label}
        <span className="muted" style={{ fontSize: 11.5 }}>
          {' '}({change.key})
        </span>
      </span>
      <span className="val">
        <span className="muted" style={{ fontSize: 12.5 }}>
          {change.fields.join(', ')} changed
        </span>
      </span>
      <span className="about">
        <span className="muted">Before: </span>
        {change.before.about}
        <br />
        <span className="muted">After: </span>
        {change.after.about}
      </span>
    </div>
  );
}

/** The review panel: what the check found, with Apply / Discard. */
function ReviewPanel(props: {
  check: RegistryUpdateCheck;
  busy: boolean;
  onApply: () => void;
  onDiscard: () => void;
}): ReactElement {
  const { check } = props;
  const d = check.diff;
  // The row counts are only for the label text; whether anything differs at
  // all comes straight off the wire (`RegistryDiff::is_empty()`) instead of
  // being recomputed here from the same counts.
  const total = d.added.length + d.removed.length + d.changed.length + d.renamed_added.length + d.renamed_removed.length;
  return (
    <div className="card">
      <div className="ini-head">
        <h3>Registry update — review</h3>
        <span className="spacer" />
        <Pill tone={d.is_empty ? 'good' : 'warn'}>
          {d.is_empty ? 'Up to date' : `${total} change${total === 1 ? '' : 's'}`}
        </Pill>
      </div>
      <p className="desc">
        Fetched <span className="muted">{check.fetched_at}</span> from{' '}
        <span className="muted">{check.source_url}</span> — {check.setting_count} settings.
        Nothing changes until you apply.
      </p>
      {d.is_empty ? (
        <EmptyNote>No drift — the vendored registry matches upstream.</EmptyNote>
      ) : (
        <>
          {d.added.length > 0 && (
            <div className="kv">
              <span className="key">Added</span>
              <span className="val">
                <Pill tone="good">{d.added.length}</Pill>
              </span>
              <span className="about">
                {d.added.map(s => s.key).join(', ')}
              </span>
            </div>
          )}
          {d.removed.length > 0 && (
            <div className="kv">
              <span className="key">Removed</span>
              <span className="val">
                <Pill tone="bad">{d.removed.length}</Pill>
              </span>
              <span className="about">
                {d.removed.map(s => s.key).join(', ')}
              </span>
            </div>
          )}
          {d.changed.map(change => (
            <ChangeRow key={change.key} change={change} />
          ))}
          {d.renamed_added.length > 0 && (
            <div className="kv">
              <span className="key">Renamed keys added</span>
              <span className="val">
                <Pill tone="good">{d.renamed_added.length}</Pill>
              </span>
              <span className="about">
                {d.renamed_added.map(r => `${r.old} → ${r.new}`).join(', ')}
              </span>
            </div>
          )}
          {d.renamed_removed.length > 0 && (
            <div className="kv">
              <span className="key">Renamed keys removed</span>
              <span className="val">
                <Pill tone="bad">{d.renamed_removed.length}</Pill>
              </span>
              <span className="about">
                {d.renamed_removed.map(r => `${r.old} → ${r.new}`).join(', ')}
              </span>
            </div>
          )}
        </>
      )}
      <div className="subbar" style={{ marginTop: 12 }}>
        <span className="spacer" />
        <button type="button" className="btn ghost" disabled={props.busy} onClick={props.onDiscard}>
          Discard
        </button>
        <button type="button" className="btn teal" disabled={props.busy} onClick={props.onApply}>
          Apply update
        </button>
      </div>
    </div>
  );
}

/** The runtime-registry card: status line + Check button, or the review panel. */
function RegistryUpdateCard(props: {
  status: RegistryUpdateStatus | null;
  check: RegistryUpdateCheck | null;
  busy: boolean;
  onCheck: () => void;
  onApply: () => void;
  onDiscard: () => void;
}): ReactElement {
  const { status, check } = props;
  return (
    <div className="card">
      <div className="ini-head">
        <h3>Runtime registry</h3>
        <span className="spacer" />
        {status?.active === true ? (
          <Pill tone="accent" title={status.source_url ?? undefined}>
            Updated registry active
          </Pill>
        ) : (
          <Pill>Vendored registry</Pill>
        )}
        <button
          type="button"
          className="btn small ghost"
          disabled={props.busy || check !== null}
          onClick={props.onCheck}
        >
          {props.busy ? 'Checking…' : 'Check for updates'}
        </button>
      </div>
      {status?.active === true && status.fetched_at !== null && (
        <p className="desc">
          Applied <span className="muted">{status.fetched_at}</span> from{' '}
          <span className="muted">{status.source_url}</span>. The editor and its key/value
          validation now follow upstream.
        </p>
      )}
      {check !== null ? (
        <ReviewPanel check={check} busy={props.busy} onApply={props.onApply} onDiscard={props.onDiscard} />
      ) : (
        <p className="desc">
          Fetch the layer&apos;s upstream settings registry and review the diff before applying
          anything. Checking never changes what the app writes.
        </p>
      )}
    </div>
  );
}

// ── The tab ──────────────────────────────────────────────────────────────────

export function GameSettings() {
  const { state, applyState, layerName, pushToast } = useStore();

  const [filter, setFilter] = useState('');
  /** Collapse state per group; frontend-only, groups start open. */
  const [collapsed, setCollapsed] = useState<Record<string, boolean>>({});
  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  /** Brief "Copied" feedback on the Copy button (mirrors History). */
  const [copied, setCopied] = useState(false);
  /** Pending "Copied" reset timer — tracked so repeat clicks don't stack
   *  timers (which would reset `copied` early) and unmount clears it. */
  const copiedTimer = useRef<number | null>(null);

  // ── Runtime registry update state ─────────────────────────────────────
  /** The status line (active override + provenance), refreshed on mount. */
  const [regStatus, setRegStatus] = useState<RegistryUpdateStatus | null>(null);
  /** The checked diff awaiting review; null = nothing checked yet. */
  const [regCheck, setRegCheck] = useState<RegistryUpdateCheck | null>(null);
  /** True while the check/apply command is in flight. */
  const [regBusy, setRegBusy] = useState(false);
  const regBusyRef = useRef(false);

  // Refresh the status on mount, and again whenever the active runner
  // changes — each runner has its own cached pending check and override, so
  // a status/review panel left over from the previous runner would otherwise
  // misrepresent this one (local-only command — no network).
  useEffect(() => {
    api
      .registryUpdateStatus()
      .then(setRegStatus)
      .catch(() => {
        // Status is informational; a failure just leaves the card neutral.
      });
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

  // Clear the pending "Copied" reset on unmount so the timer can't fire
  // against a torn-down component.
  useEffect(() => {
    return () => {
      if (copiedTimer.current !== null) window.clearTimeout(copiedTimer.current);
    };
  }, []);

  const runnerAuto = state?.runner.auto ?? null;
  const settingsPath = state?.settings.path ?? null;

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
        // Command-level `Err` rejects `invoke` and never reaches the telemetry
        // toast slot, so surface it here — otherwise the failure is silent.
        console.error('game settings command failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      } finally {
        busyRef.current = false;
        setBusy(false);
      }
    },
    [applyState, pushToast],
  );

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

  /** Stage one edit: empty token = Default (key removed). Token is raw Choice.text. */
  const setKey = (key: string, token: string) => {
    void run(() => api.setSettingPending(key, token));
  };

  // ── Filter + grouping (egui: label lowercased contains, or key contains) ──
  const q = filter.trim().toLowerCase();
  const keep = (row: SettingRow): boolean =>
    q === '' || row.label.toLowerCase().includes(q) || row.key.toLowerCase().includes(q);
  const visible = settings.registry.filter(keep);

  const groups = GROUPS.map(def => ({
    def,
    rows: visible.filter(row => groupOf(row) === def.id),
  }));

  // Restart banner: visible "start" settings whose pending differs from file.
  const restartDirty = visible.filter(row => row.when.kind === 'start' && isDirty(row.key)).length;

  // ── Raw ini preview: the pending map as raw tokens, never display-formatted ──
  const pendingMap: Array<[string, string]> = Object.entries(pending);
  const iniText =
    '[ViceBench]\n' + pendingMap.map(([key, value]) => `${key}=${value}`).join('\n');

  const copyIni = () => {
    if (!navigator.clipboard) return;
    // Only show "Copied" on success — don't lie to the user if the clipboard
    // write fails (e.g. permission denied, insecure context).
    navigator.clipboard.writeText(iniText).then(() => {
      setCopied(true);
      // One timer at a time: a second click re-arms the full 1.5 s instead of
      // letting the first timer reset `copied` mid-feedback.
      if (copiedTimer.current !== null) window.clearTimeout(copiedTimer.current);
      copiedTimer.current = window.setTimeout(() => {
        setCopied(false);
        copiedTimer.current = null;
      }, 1500);
    }).catch(err => {
      // Clipboard write failed — surface it instead of failing silently.
      console.error('clipboard copy failed', err);
      pushToast("Couldn't copy to the clipboard.", 'Error');
    });
  };

  // ── Reset to Defaults: clear every staged edit back to Default ──────────
  const onReset = () => {
    void run(() => api.clearSettingsPending());
  };

  // Save needs a path, a runner, no command in flight, and something changed.
  const canSave = settingsPath !== null && runnerAuto !== null && !busy && dirty;

  // Why the Save button is disabled (null when it's enabled) — the button
  // carries it as a title so a disabled control explains itself instead of
  // leaving the user guessing. The "nothing changed yet" case can't reach
  // here: the save bar only renders once something is staged (`dirty`).
  const saveDisabledReason =
    runnerAuto === null
      ? 'No compatibility layer picked yet — choose one in App settings → Runner.'
      : settingsPath === null
        ? `${layerName}'s settings.ini wasn't found yet.`
        : busy
          ? 'A command is in flight.'
          : null;

  return (
    <>
      {/* ── Search subbar ─────────────────────────────────────────────── */}
      <div className="subbar">
        <span className="search-wrap">
          <svg
            width="14"
            height="14"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            strokeWidth="2.4"
            strokeLinecap="round"
          >
            <circle cx="11" cy="11" r="7" />
            <line x1="16.5" y1="16.5" x2="21" y2="21" />
          </svg>
          <input
            type="text"
            aria-label="Search settings"
            placeholder="Search settings… e.g. hdr, frame generation, draw scale"
            value={filter}
            onChange={e => setFilter(e.target.value)}
          />
        </span>
      </div>

      {/* ── Runtime registry update (check → review → apply) ──────────── */}
      <RegistryUpdateCard
        status={regStatus}
        check={regCheck}
        busy={regBusy}
        onCheck={onCheck}
        onApply={onApply}
        onDiscard={onDiscard}
      />

      {/* ── Restart banner ─────────────────────────────────────────────── */}
      {restartDirty > 0 && (
        <div className="banner warn">
          ◆&nbsp;
          <span>
            <b>
              {restartDirty} change{restartDirty === 1 ? '' : 's'} need{restartDirty === 1 ? 's' : ''}
            </b>{' '}
            a Runner restart — {restartDirty === 1 ? 'it' : 'they'} take{restartDirty === 1 ? 's' : ''}{' '}
            effect on the next launch.
          </span>
        </div>
      )}

      {/* ── No runner / no file yet: the two early-return cards ────────── */}
      {runnerAuto === null ? (
        <div className="card">
          <p className="desc">
            No compatibility layer picked yet. Choose one in{' '}
            <SettingsLink card={FOCUS_CARDS.runner}>App settings</SettingsLink> — once 'coming soon' has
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
            — once 'coming soon' has run at least once to create the file.
          </p>
        </div>
      ) : (
        <>
          {/* ── Setting groups ─────────────────────────────────────────── */}
          {groups.map(({ def, rows }) =>
            rows.length === 0 ? null : (
              <GroupCard
                key={def.id}
                title={def.title}
                subtitle={def.subtitle}
                rows={rows}
                collapsed={collapsed[def.id] ?? false}
                onToggle={() =>
                  setCollapsed(prev => ({ ...prev, [def.id]: !(prev[def.id] ?? false) }))
                }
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
            <EmptyNote icon={<SearchIcon />}>No settings match — try a shorter search.</EmptyNote>
          )}

          {/* ── Launch-only settings ───────────────────────────────────── */}
          {settings.launch_only.length > 0 && (
            <div className="card">
              <div className="ini-head">
                <h3>Set at launch, not here</h3>
                <span className="spacer" />
                <Pill>
                  {settings.launch_only.length} Key{settings.launch_only.length === 1 ? '' : 's'}
                </Pill>
              </div>
              {settings.launch_only.map(item => (
                <div className="kv" key={item.label}>
                  <span className="key">{item.label}</span>
                  <span className="val">
                    <span className="muted" style={{ fontSize: 12.5 }}>
                      These are passed as a launch option (by the {layerName} launcher, or its
                      environment variable) instead — change them there.
                    </span>
                  </span>
                  <span className="about">
                    {item.about}
                    {item.env !== null && (
                      <span className="env-line">
                        Overridable via <span className="env-name">{item.env}</span>
                      </span>
                    )}
                  </span>
                </div>
              ))}
            </div>
          )}

          {/* ── Raw settings.ini preview ───────────────────────────────── */}
          <div className="card">
            <div className="ini-head">
              <h3>Raw settings.ini preview</h3>
              <span className="spacer" />
              <button type="button" className="btn small ghost" onClick={copyIni}>
                {copied ? 'Copied' : 'Copy'}
              </button>
            </div>
            <pre className="ini">
              <span className="sec">[ViceBench]</span>
              {'\n'}
              {pendingMap.length === 0 ? (
                <span className="muted">; every setting is at Default — nothing to write</span>
              ) : (
                pendingMap.map(([key, value]) => (
                  <span key={key}>
                    {'\n'}
                    <span className="k">{key}</span>=<span className="v">{value}</span>
                  </span>
                ))
              )}
            </pre>
          </div>
        </>
      )}

      {/* ── Save/reset subbar ───────────────────────────────────────────
          Only rendered once a setting is staged (`dirty`), so the bar shows
          up exactly when there's something to save or reset. It sits at the
          end of the tab and is pinned to the bottom of <main>'s scrollport
          with `.subbar.sticky` (globals.css), so the save controls stay
          reachable while the long settings list scrolls — same placement as
          App Settings. The search box stays at the top of the tab, where
          filtering is expected. */}
      {dirty && (
        <div className="subbar sticky">
          <span className="spacer" />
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
    </>
  );
}