/**
 * The History tab: every past run in a table, a per-run detail panel with the
 * frame-time time series / distribution graph, and a frontend-only Compare
 * view across any runs you check. Ports the egui `ui/history.rs` behavior onto
 * the mockup's markup — only existing globals.css classes, no new CSS.
 *
 * The compare panel intentionally does NOT port `noise_band` or
 * `shortlog_between` (not ported to Tauri); `macro_mismatch_warnings` is.
 */
import { useCallback, useEffect, useRef, useState, type ReactElement } from 'react';
import {
  api,
  type AppState,
  type DriftCall,
  type DriftVerdict,
  type RunDetail,
  type RunRecord,
  type Stats,
} from '../lib/api';
import { useStore } from '../state';
import { fmtRunDate, fmtMmSs } from '../lib/format';
import { median } from '../lib/verdict';
import { FrameGraph } from '../components/FrameGraph';
import { Pill } from '../components/Pill';
import { EmptyNote, CompareIcon } from '../components/EmptyNote';
import { ReportCard } from '../components/ReportCard';
import { ReportModal } from '../components/ReportModal';

/** `--accent` as a literal so inline SVG/div fills render without var() quirks. */
const ACCENT = '#4FE8D3';
/** Histogram bins for the distribution view (mockup uses 28; spec asks ~40). */
const HIST_BINS = 40;

/** Build label for display: user label, else git describe, else em dash. */
export function buildLabel(record: RunRecord): string {
  return record.build.label ?? record.build.git_describe ?? '—';
}

/** True when two settings snapshots disagree on any key or value (the
 *  backend's BTreeMap compare, done key-by-key over the union). */
export function settingsDiffer(a: Record<string, string>, b: Record<string, string>): boolean {
  const keys = new Set([...Object.keys(a), ...Object.keys(b)]);
  for (const k of keys) {
    if (a[k] !== b[k]) return true;
  }
  return false;
}

/** Drift call → pill tone. A likely-real drop is a regression (bad); a
 *  likely-real gain is an improvement (good). The remaining calls carry no
 *  direction yet — warn when data is missing/insufficient, default otherwise. */
export function driftCallTone(
  verdict: DriftVerdict,
): 'default' | 'good' | 'warn' | 'bad' | 'accent' {
  switch (verdict.call) {
    case 'BaselineMissing':
    case 'InsufficientData':
      return 'warn';
    case 'LikelyReal':
      return verdict.avg_fps_delta < 0 ? 'bad' : 'good';
    default:
      return 'default';
  }
}

/** Drift call → Title Case pill text (Pill's UI text rule). */
export function driftCallLabel(call: DriftCall): string {
  switch (call) {
    case 'BaselineMissing':
      return 'Baseline missing';
    case 'NoComparison':
      return 'No comparison yet';
    case 'InsufficientData':
      return 'No call yet';
    case 'WithinNoise':
      return 'Within noise';
    case 'LikelyReal':
      return 'Likely real';
  }
}

/**
 * Distribution view: a ~40-bin histogram of the run's frame times as simple
 * inline-styled vertical bars inside `.chart-wrap` (no new CSS classes), with
 * the mockup's legend underneath.
 */
function FrameHistogram({ samples }: { samples: RunDetail['samples'] }): ReactElement {
  let min = Infinity;
  let max = -Infinity;
  for (const s of samples) {
    if (s.frame_ms < min) min = s.frame_ms;
    if (s.frame_ms > max) max = s.frame_ms;
  }
  const span = Math.max(0.5, max - min);
  const counts = new Array<number>(HIST_BINS).fill(0);
  for (const s of samples) {
    const idx = Math.min(HIST_BINS - 1, Math.floor(((s.frame_ms - min) / span) * HIST_BINS));
    counts[idx] += 1;
  }
  const maxCount = Math.max(...counts);

  return (
    <>
      <div className="chart-wrap">
        <div
          style={{
            display: 'flex',
            alignItems: 'flex-end',
            gap: 2,
            height: 160,
            padding: '0 2px',
            borderBottom: '1px solid rgba(255, 255, 255, 0.14)',
          }}
        >
          {counts.map((c, i) => {
            const lo = min + (i * span) / HIST_BINS;
            const hi = min + ((i + 1) * span) / HIST_BINS;
            return (
              <div
                key={i}
                title={`${lo.toFixed(1)}–${hi.toFixed(1)} ms · ${c} frames`}
                style={{
                  flex: 1,
                  minWidth: 2,
                  height: `${Math.max(2, (c / maxCount) * 100)}%`,
                  background: `linear-gradient(180deg, #9FF8EC 0%, ${ACCENT} 55%, rgba(79, 232, 211, 0.28) 100%)`,
                  borderRadius: '3px 3px 0 0',
                }}
              />
            );
          })}
        </div>
      </div>
      <div className="legend">
        <span>
          <span className="sw" style={{ background: ACCENT }} />
          Frame time distribution ({HIST_BINS} bins)
        </span>
        <span>tight hump = smooth · long tail = stutter</span>
      </div>
    </>
  );
}

export function History(): ReactElement | null {
  const { state, sparkMode, refresh, applyState, pushToast } = useStore();

  const [busy, setBusy] = useState(false);
  const busyRef = useRef(false);
  /** Run ids checked for the Compare panel (frontend-local). */
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  /** The run whose detail panel is open (frontend-local). */
  const [detailId, setDetailId] = useState<string | null>(null);
  const [detail, setDetail] = useState<RunDetail | null>(null);
  /** 'series' = time series, 'hist' = distribution (frontend-local). */
  const [detailMode, setDetailMode] = useState<'series' | 'hist'>('series');
  /** Brief "Copied" feedback on the Copy Summary button. */
  const [copied, setCopied] = useState(false);
  const [sharing, setSharing] = useState(false);
  /** Pending "Copied" reset timer — tracked so repeat clicks don't stack
   *  timers (which would reset `copied` early) and unmount clears it. */
  const copiedTimer = useRef<number | null>(null);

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
        console.error('History command failed', err);
        pushToast(err instanceof Error ? err.message : String(err), 'Error');
      } finally {
        busyRef.current = false;
        setBusy(false);
      }
    },
    [applyState, pushToast],
  );

  // Load the open run's detail from disk on demand; only one run is resident.
  useEffect(() => {
    if (detailId === null) {
      setDetail(null);
      return;
    }
    let cancelled = false;
    api
      .getRunDetail(detailId)
      .then(d => {
        if (!cancelled) setDetail(d);
      })
      .catch(err => {
        console.error('get_run_detail failed', err);
        if (!cancelled) {
          setDetailId(null);
          setDetail(null);
          // Don't close the panel silently — say why the graph didn't open.
          pushToast(err instanceof Error ? err.message : 'Could not load the run details.', 'Error');
        }
      });
    return () => {
      cancelled = true;
    };
  }, [detailId, pushToast]);

  // If the open run vanished from history (deleted elsewhere), close the panel
  // and drop its compare selection — ids that no longer exist in the loaded
  // history would otherwise linger in the Set forever.
  useEffect(() => {
    if (state === null) return;
    if (detailId !== null && !state.history.some(r => r.id === detailId)) {
      setDetailId(null);
    }
    const ids = new Set(state.history.map(r => r.id));
    setSelected(prev => {
      let changed = false;
      const next = new Set<string>();
      for (const id of prev) {
        if (ids.has(id)) next.add(id);
        else changed = true;
      }
      return changed ? next : prev;
    });
    // Keyed on history changes; `detailId` is read but re-checking on every open is unnecessary.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state]);

  // Clear the pending "Copied" reset on unmount so the timer can't fire
  // against a torn-down component.
  useEffect(() => {
    return () => {
      if (copiedTimer.current !== null) window.clearTimeout(copiedTimer.current);
    };
  }, []);

  if (state === null) return null;

  const history = state.history;
  const count = history.length;

  /** Resolve a record's runner to its display name; older records (null)
   *  predate the runner stamp and ran on the default layer, VODKA. */
  const runnerName = (record: RunRecord): string =>
    state.runner.options.find(o => o.id === record.runner)?.display_name ?? 'VODKA';

  const toggleSelect = (id: string) => {
    setSelected(prev => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  /** "Graph" toggles the detail panel for this run (history.rs behavior). */
  const toggleGraph = (id: string) => {
    setDetailId(prev => (prev === id ? null : id));
  };

  const deleteRun = (id: string) => {
    if (!window.confirm('Delete this run? This cannot be undone.')) return;
    setSelected(prev => {
      if (!prev.has(id)) return prev;
      const next = new Set(prev);
      next.delete(id);
      return next;
    });
    if (detailId === id) setDetailId(null);
    void run(() => api.deleteRun(id));
  };

  /** Pin this run as its scene's regression-watch baseline. Re-pinning a scene
   *  that already has a watch REPLACES its baseline (no history of old
   *  baselines), so confirm first when one exists — the old baseline choice
   *  is lost. The scene identity is name + macro hash, the same rule the
   *  backend's set_baseline uses. */
  const pinBaseline = (record: RunRecord) => {
    const existing = state.watches.find(
      w => w.scene_name === record.scene_name && w.scene_macro_hash === record.scene_macro_hash,
    );
    if (existing !== undefined) {
      const old = history.find(r => r.id === existing.baseline_run_id);
      const what = old !== undefined ? `run ${old.id}` : existing.baseline_run_id;
      if (
        !window.confirm(
          `Re-pin the baseline for ${record.scene_name}? The current watch (${what}) will be replaced.`,
        )
      ) {
        return;
      }
    }
    void run(() => api.setBaseline(record.id, null));
  };

  /** Plain-text run summary for a quick share (mockup shape, history.rs spirit). */
  const copySummary = (record: RunRecord) => {
    if (!navigator.clipboard) return;
    const s = record.stats;
    const text =
      `${record.scene_name} — ${buildLabel(record)} · ${runnerName(record)}\n` +
      `${fmtRunDate(record.started_at)} · Driver ${record.driver_version ?? '—'}\n` +
      `Avg ${s.avg_fps.toFixed(1)} FPS · 1% low ${s.low_1pct_fps.toFixed(1)} FPS\n` +
      `Hitches ${s.hitch_count} · Duration ${fmtMmSs(s.duration_s)}`;
    // Only show "Copied" on success — don't lie to the user if the clipboard
    // write fails (e.g. permission denied, insecure context).
    navigator.clipboard.writeText(text).then(() => {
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

  // ── Compare selection (frontend-only, over the current history) ─────────
  const checked = history.filter(r => selected.has(r.id));
  const baseline = checked.length >= 2 ? checked[0] : null;

  // ── Fairness warnings (macro_mismatch_warnings, ported from egui) ───────
  // Only surface a warning when the checked set actually disagrees on a
  // factor that changes what the numbers mean. `noise_band` and
  // `shortlog_between` stay unported.
  const fairnessWarnings: Array<{ lead: string; body: string }> = [];
  if (checked.length >= 2) {
    const first = checked[0];
    if (checked.some(r => r.scene_macro_hash !== first.scene_macro_hash)) {
      fairnessWarnings.push({
        lead: 'Scene Replay',
        body: "These runs replayed different input for the same scene — their numbers aren't comparable.",
      });
    }
    if (checked.some(r => settingsDiffer(r.settings_snapshot, first.settings_snapshot))) {
      fairnessWarnings.push({
        lead: 'Settings',
        body: 'These runs used different settings — the FPS delta may be a settings difference, not hardware/build.',
      });
    }
    if (
      checked.some(
        r => r.build.git_describe !== first.build.git_describe || r.build.label !== first.build.label,
      )
    ) {
      fairnessWarnings.push({ lead: 'Builds', body: 'Different builds.' });
    }
    if (
      checked.some(
        r => r.hardware.cpu_name !== first.hardware.cpu_name || r.hardware.gpu_name !== first.hardware.gpu_name,
      )
    ) {
      fairnessWarnings.push({ lead: 'Hardware', body: 'Different hardware.' });
    }
    const drivers = new Set(
      checked.map(r => r.driver_version).filter((d): d is string => d !== null),
    );
    if (drivers.size > 1) {
      fairnessWarnings.push({ lead: 'Drivers', body: 'Different driver versions.' });
    }
  }

  // ── Repeated-run aggregation: groups of 2+ runs that replayed the same
  // recording (scene name + macro hash). A single run isn't an aggregation.
  const groups = new Map<string, RunRecord[]>();
  for (const r of history) {
    const key = `${r.scene_name}\u0000${r.scene_macro_hash}`;
    const g = groups.get(key);
    if (g) g.push(r);
    else groups.set(key, [r]);
  }
  const aggregated = [...groups.values()].filter(g => g.length >= 2);

  /** One compare cell: value + % delta vs the baseline, toned by improvement. */
  const metricCell = (
    record: RunRecord,
    get: (s: Stats) => number,
    higherIsBetter: boolean,
    fmt: (v: number) => string,
  ): ReactElement => {
    const v = get(record.stats);
    let delta: ReactElement | null = null;
    if (baseline !== null && record.id !== baseline.id) {
      const b = get(baseline.stats);
      if (Math.abs(b) > 1e-9) {
        const pct = ((v - b) / b) * 100;
        const improved = higherIsBetter ? pct > 0 : pct < 0;
        const color = Math.abs(pct) < 1 ? 'var(--muted)' : improved ? 'var(--good)' : 'var(--bad)';
        delta = (
          <span style={{ color, fontSize: 11, marginLeft: 6, fontFamily: 'var(--font-mono)' }}>
            {pct >= 0 ? '+' : ''}
            {pct.toFixed(1)}%
          </span>
        );
      }
    }
    return (
      <td key={record.id} className="num">
        {fmt(v)}
        {delta}
      </td>
    );
  };

  const detailRecord = detail?.record ?? null;

  return (
    <>
      {/* ── Subbar: count + refresh / import / export ──────────────────── */}
      <div className="subbar">
        <span className="section-title" style={{ margin: 0 }}>
          {count} {count === 1 ? 'run' : 'runs'} recorded
        </span>
        <span className="spacer" />
        <button
          type="button"
          className="btn small ghost"
          disabled={busy}
          onClick={() => {
            void refresh();
          }}
        >
          Refresh
        </button>
        <button
          type="button"
          className="btn small ghost"
          disabled={busy}
          onClick={() => {
            void run(() => api.importRunDialog());
          }}
        >
          Import Run…
        </button>
        <button
          type="button"
          className="btn small ghost"
          disabled={busy}
          onClick={() => {
            void run(() => api.importRunsFolderDialog());
          }}
        >
          Import Folder of Runs…
        </button>
        <button
          type="button"
          className="btn small ghost"
          disabled={busy}
          onClick={() => {
            void run(() => api.exportAllCsvDialog());
          }}
        >
          Export All as CSV…
        </button>
      </div>

      <p className="desc" style={{ marginBottom: 12 }}>
        Check two or more runs to compare builds side by side. Open <b>Graph</b> on any run
        for its frame-time time series or distribution. <b>Watch</b> pins a run as its
        scene's regression baseline.
      </p>

      {/* ── Runs table ─────────────────────────────────────────────────── */}
      {count === 0 ? (
        <EmptyNote>No runs recorded yet — run a benchmark to populate History.</EmptyNote>
      ) : (
        <div className="card" style={{ padding: '6px 6px 2px' }}>
          <div className="table-scroll">
            <table>
              <thead>
                <tr>
                  <th style={{ width: 30 }}></th>
                  <th>Scene / Build</th>
                  <th>Date</th>
                  <th>Driver</th>
                  <th>Avg FPS</th>
                  <th>1% low</th>
                  <th>Hitches</th>
                  <th></th>
                </tr>
              </thead>
              <tbody>
                {history.map(record => (
                  <tr key={record.id}>
                    <td>
                      <input
                        type="checkbox"
                        checked={selected.has(record.id)}
                        onChange={() => toggleSelect(record.id)}
                        aria-label={`Compare ${record.scene_name}`}
                      />
                    </td>
                    <td>
                      <b>{record.scene_name}</b>{' '}
                      <Pill tone="accent">{buildLabel(record)}</Pill>{' '}
                      <Pill tone="accent" title="Compatibility layer this run used">
                        {runnerName(record)}
                      </Pill>
                    </td>
                    <td className="mono muted">{fmtRunDate(record.started_at)}</td>
                    <td className="mono muted">{record.driver_version ?? '—'}</td>
                    <td className="num">{record.stats.avg_fps.toFixed(1)}</td>
                    <td className="num">{record.stats.low_1pct_fps.toFixed(1)}</td>
                    <td>
                      <Pill tone={record.stats.hitch_count > 0 ? 'warn' : 'good'}>
                        {record.stats.hitch_count}
                      </Pill>
                    </td>
                    <td>
                      <div className="row" style={{ gap: 6 }}>
                        <button
                          type="button"
                          className="btn small ghost"
                          disabled={busy}
                          aria-pressed={detailId === record.id}
                          onClick={() => toggleGraph(record.id)}
                        >
                          Graph
                        </button>
                        <button
                          type="button"
                          className="btn small ghost"
                          disabled={busy}
                          title="Pin this run as its scene's regression-watch baseline"
                          onClick={() => pinBaseline(record)}
                        >
                          Watch
                        </button>
                        <button
                          type="button"
                          className="btn small ghost quiet danger-quiet"
                          disabled={busy}
                          onClick={() => deleteRun(record.id)}
                        >
                          Delete
                        </button>
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {/* ── Repeated runs: median + spread over each scene's replays ───── */}
      {aggregated.length > 0 && (
        <div className="card">
          <h3>Repeated runs</h3>
          <p className="desc" style={{ marginTop: 0 }}>
            Median and spread across every run that replayed the same recording.
          </p>
          <div className="table-scroll">
            <table>
              <thead>
                <tr>
                  <th>Scene</th>
                  <th>Runs</th>
                  <th>Avg FPS</th>
                  <th>1% Low</th>
                  <th>Hitches</th>
                </tr>
              </thead>
              <tbody>
                {aggregated.map(group => {
                  const avg = group.map(r => r.stats.avg_fps);
                  const low = group.map(r => r.stats.low_1pct_fps);
                  const hitches = group.map(r => r.stats.hitch_count);
                  const fmtCount = (v: number) => (Number.isInteger(v) ? String(v) : v.toFixed(1));
                  return (
                    <tr key={`${group[0].scene_name}\u0000${group[0].scene_macro_hash}`}>
                      <td>
                        <b>{group[0].scene_name}</b>
                      </td>
                      <td className="num">{group.length}</td>
                      <td className="num">
                        {median(avg).toFixed(1)}
                        <span className="muted" style={{ marginLeft: 6 }}>
                          {Math.min(...avg).toFixed(1)}–{Math.max(...avg).toFixed(1)}
                        </span>
                      </td>
                      <td className="num">
                        {median(low).toFixed(1)}
                        <span className="muted" style={{ marginLeft: 6 }}>
                          {Math.min(...low).toFixed(1)}–{Math.max(...low).toFixed(1)}
                        </span>
                      </td>
                      <td className="num">
                        {fmtCount(median(hitches))}
                        <span className="muted" style={{ marginLeft: 6 }}>
                          {Math.min(...hitches)}–{Math.max(...hitches)}
                        </span>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      )}

      {/* ── Regression watch: pinned baselines + drift verdicts ────────── */}
      {(state.watches.length > 0 || state.watches_unreadable > 0) && (
        <div className="card">
          <h3>Regression watch</h3>
          <p className="desc" style={{ marginTop: 0 }}>
            A watch pins one saved run as the baseline for its scene. Later runs of the
            same scene are compared against it — the verdict reuses the A/B noise band,
            so a call needs at least 3 comparison runs.
          </p>
          {state.watches_unreadable > 0 && (
            <div className="banner warn">
              ◆&nbsp;
              <span>
                <b>Watches</b> — {state.watches_unreadable} saved watch(es) couldn't be
                read (a corrupt watch.json) and are missing.
              </span>
            </div>
          )}
          {state.watches.length > 0 && (
            <div className="table-scroll">
              <table>
                <thead>
                  <tr>
                    <th>Scene</th>
                    <th>Baseline</th>
                    <th>Pinned</th>
                    <th>Note</th>
                    <th>Drift</th>
                    <th></th>
                  </tr>
                </thead>
                <tbody>
                  {state.watches.map(watch => {
                    const verdict = state.drift.find(d => d.watch_id === watch.id) ?? null;
                    const baselineRecord =
                      history.find(r => r.id === watch.baseline_run_id) ?? null;
                    return (
                      <tr key={watch.id}>
                        <td>
                          <b>{watch.scene_name}</b>
                          <div className="meta-fine">
                            <span className="mono">{watch.scene_macro_hash}</span>
                          </div>
                        </td>
                        <td>
                          {baselineRecord !== null ? (
                            <>
                              {fmtRunDate(baselineRecord.started_at)} ·{' '}
                              {baselineRecord.stats.avg_fps.toFixed(1)} FPS
                              <div className="meta-fine">
                                {buildLabel(baselineRecord)} · {runnerName(baselineRecord)} ·{' '}
                                {baselineRecord.driver_version ?? '—'}
                              </div>
                            </>
                          ) : (
                            <span className="muted">run no longer in history</span>
                          )}
                        </td>
                        <td className="mono muted">{fmtRunDate(watch.created_at)}</td>
                        <td>{watch.note ?? '—'}</td>
                        <td>
                          {verdict === null ? (
                            <span className="muted">—</span>
                          ) : (
                            <>
                              <Pill tone={driftCallTone(verdict)} title={verdict.summary}>
                                {driftCallLabel(verdict.call)}
                              </Pill>
                              {(verdict.call === 'WithinNoise' || verdict.call === 'LikelyReal') && (
                                <div className="meta-fine" style={{ marginTop: 4 }}>
                                  {verdict.baseline_avg_fps.toFixed(1)} →{' '}
                                  {verdict.comparison_avg_fps_median.toFixed(1)} FPS
                                  <span
                                    style={{
                                      color:
                                        Math.abs(verdict.avg_fps_delta_pct) < 1
                                          ? 'var(--muted)'
                                          : verdict.avg_fps_delta >= 0
                                            ? 'var(--good)'
                                            : 'var(--bad)',
                                      marginLeft: 6,
                                      fontFamily: 'var(--font-mono)',
                                    }}
                                  >
                                    {verdict.avg_fps_delta >= 0 ? '+' : ''}
                                    {verdict.avg_fps_delta.toFixed(1)} (
                                    {verdict.avg_fps_delta_pct >= 0 ? '+' : ''}
                                    {verdict.avg_fps_delta_pct.toFixed(1)}%)
                                  </span>
                                  <span className="muted">
                                    {' '}· ±{verdict.noise_band.toFixed(1)} band ·{' '}
                                    {verdict.comparison_run_count} runs
                                  </span>
                                </div>
                              )}
                            </>
                          )}
                        </td>
                        <td>
                          <button
                            type="button"
                            className="btn small ghost quiet danger-quiet"
                            disabled={busy}
                            aria-label={`Delete watch for ${watch.scene_name}`}
                            title="Remove this watch — the runs stay untouched"
                            onClick={() => {
                              void run(() => api.deleteBaseline(watch.id));
                            }}
                          >
                            Delete
                          </button>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}

      {/* ── Detail panel: one run's graph, opened via "Graph" ──────────── */}
      {detailId !== null && (
        <div className="card">
          <div className="row" style={{ marginBottom: 8 }}>
            <h3 style={{ margin: 0 }}>
              {detailRecord !== null
                ? `${detailRecord.scene_name} — ${buildLabel(detailRecord)}`
                : 'Run detail'}
            </h3>
            <span className="spacer" />
            <div className="sparktoggle">
              <button
                type="button"
                className={detailMode === 'series' ? 'on' : ''}
                aria-pressed={detailMode === 'series'}
                onClick={() => setDetailMode('series')}
              >
                Time series
              </button>
              <button
                type="button"
                className={detailMode === 'hist' ? 'on' : ''}
                aria-pressed={detailMode === 'hist'}
                onClick={() => setDetailMode('hist')}
              >
                Distribution
              </button>
            </div>
            <button
              type="button"
              className="btn small ghost"
              disabled={detail === null}
              onClick={() => {
                if (detailRecord !== null) copySummary(detailRecord);
              }}
            >
              {copied ? 'Copied' : 'Copy Summary'}
            </button>
            <button
              type="button"
              className="btn small ghost"
              disabled={detail === null}
              onClick={() => setSharing(true)}
            >
              Share
            </button>
            <button
              type="button"
              className="btn small ghost quiet"
              aria-label="Close run detail"
              onClick={() => setDetailId(null)}
            >
              ✕
            </button>
          </div>

          {detailRecord !== null && (
            <div className="meta-fine" style={{ marginBottom: 8 }}>
              Scene hash <span className="mono">{detailRecord.scene_macro_hash}</span>
            </div>
          )}

          {detail === null ? (
            <div className="meta-fine">Loading run detail…</div>
          ) : detail.samples.length === 0 ? (
            <EmptyNote>No per-frame samples saved for this run.</EmptyNote>
          ) : detailMode === 'hist' ? (
            <FrameHistogram samples={detail.samples} />
          ) : (
            <>
              <FrameGraph samples={detail.samples} mode={sparkMode} />
              <div className="legend">
                <span>
                  <span className="sw" style={{ background: ACCENT }} />
                  Frame time (ms)
                </span>
              </div>
            </>
          )}
        </div>
      )}

      {sharing && detail !== null && (
        <ReportModal
          title={`${detail.record.scene_name} — shareable report`}
          baseName={detail.record.scene_name}
          onClose={() => setSharing(false)}
        >
          <ReportCard record={detail.record} samples={detail.samples} runnerDisplayName={runnerName(detail.record)} />
        </ReportModal>
      )}

      {/* ── Compare builds (frontend-only, over state.history) ─────────── */}
      <div className="card">
        <h3>Compare builds</h3>
        {checked.length < 2 ? (
          <EmptyNote icon={<CompareIcon />}>
            Check two or more runs above to compare builds side by side.
          </EmptyNote>
        ) : (
          <>
            {fairnessWarnings.map(w => (
              <div key={w.lead} className="banner warn">
                ◆&nbsp;
                <span>
                  <b>{w.lead}</b> — {w.body}
                </span>
              </div>
            ))}
            <div className="table-scroll">
              <table>
                <thead>
                  <tr>
                    <th></th>
                    {checked.map(record => (
                      <th key={record.id}>
                        {buildLabel(record)}
                        {record.id === baseline?.id && (
                          <span style={{ textTransform: 'none', marginLeft: 6 }}>
                            <Pill tone="accent">Baseline</Pill>
                          </span>
                        )}
                        <div className="muted" style={{ fontWeight: 400, textTransform: 'none' }}>
                          {record.scene_name} · {runnerName(record)}
                        </div>
                      </th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  <tr>
                    <td className="muted">Avg FPS</td>
                    {checked.map(record =>
                      metricCell(record, s => s.avg_fps, true, v => v.toFixed(1)),
                    )}
                  </tr>
                  <tr>
                    <td className="muted">1% low</td>
                    {checked.map(record =>
                      metricCell(record, s => s.low_1pct_fps, true, v => v.toFixed(1)),
                    )}
                  </tr>
                  <tr>
                    <td className="muted">Hitches</td>
                    {checked.map(record =>
                      metricCell(record, s => s.hitch_count, false, v => String(Math.round(v))),
                    )}
                  </tr>
                  <tr>
                    <td className="muted">Duration</td>
                    {checked.map(record =>
                      metricCell(record, s => s.duration_s, false, v => fmtMmSs(v)),
                    )}
                  </tr>
                  <tr>
                    <td className="muted">Driver</td>
                    {checked.map(record => (
                      <td key={record.id} className="mono muted">
                        {record.driver_version ?? '—'}
                      </td>
                    ))}
                  </tr>
                </tbody>
              </table>
            </div>
          </>
        )}
      </div>
    </>
  );
}
