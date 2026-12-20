/**
 * The History tab: every past run in a table, a per-run detail panel with the
 * frame-time time series / distribution graph, and a frontend-only Compare
 * view across any runs you check. Ports the egui `ui/history.rs` behavior onto
 * the mockup's markup — only existing globals.css classes, no new CSS.
 *
 * This file owns the tab's STATE: the compare selection, the open detail panel
 * and its loading, the "Copied" feedback timer, and the run/pin/copy
 * callbacks. The table, cards and panel live in `./history/` so each one is a
 * small presentational component with explicit props:
 *
 * - `history/runs-table.tsx`    — the runs table
 * - `history/repeated-card.tsx` — median/spread over repeated scenes, plus
 *                                 the per-scene Compare shortcut
 * - `history/watch-card.tsx`    — pinned baselines + drift verdicts
 * - `history/detail-panel.tsx`  — one run's graph panel
 * - `history/compare-card.tsx`  — the frontend-only Compare view
 * - `history/helpers.ts`        — the pure label/tone helpers (re-exported
 *                                 below so the unit tests keep importing them
 *                                 from here)
 * - `history/histogram.tsx`     — the distribution view
 *
 * The components render the same DOM the monolith produced, so the
 * behavior-based tests (DOM queries) stay green.
 */
import { useCallback, useEffect, useRef, useState, type ReactElement } from 'react';
import { api, type AppState, type RunDetail, type RunRecord } from '../lib/api';
import { useStore } from '../state';
import { fmtRunDate, fmtMmSs } from '../lib/format';
import { EmptyNote } from '../components/EmptyNote';
import { ReportCard } from '../components/ReportCard';
import { ReportModal } from '../components/ReportModal';
import { RunsTable } from './history/runs-table';
import { RepeatedCard } from './history/repeated-card';
import { WatchCard } from './history/watch-card';
import { DetailPanel } from './history/detail-panel';
import { CompareCard } from './history/compare-card';
import { buildLabel } from './history/helpers';

export { buildLabel, driftCallLabel, driftCallTone, settingsDiffer } from './history/helpers';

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
  /** Anchor target for the per-scene Compare shortcut (RepeatedCard). */
  const compareRef = useRef<HTMLDivElement | null>(null);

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

  /** Per-scene compare shortcut: check the scene's last two runs (history is
   *  newest-first, so the group arrives newest-first too) and anchor to the
   *  Compare panel, so the comparison is visible without hunting for
   *  checkboxes and scrolling past the cards above. Replaces any manual
   *  selection — it's a quick action with a defined outcome. */
  const compareScene = (group: RunRecord[]) => {
    setSelected(new Set(group.slice(0, 2).map(r => r.id)));
    compareRef.current?.scrollIntoView({ behavior: 'smooth', block: 'start' });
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
        <RunsTable
          history={history}
          selected={selected}
          busy={busy}
          detailId={detailId}
          runnerName={runnerName}
          onToggleSelect={toggleSelect}
          onToggleGraph={toggleGraph}
          onPinBaseline={pinBaseline}
          onDeleteRun={deleteRun}
        />
      )}

      {/* ── Repeated runs: median + spread + per-scene Compare shortcut ── */}
      <RepeatedCard history={history} onCompare={compareScene} />

      {/* ── Regression watch: pinned baselines + drift verdicts ────────── */}
      {(state.watches.length > 0 || state.watches_unreadable > 0) && (
        <WatchCard
          watches={state.watches}
          watchesUnreadable={state.watches_unreadable}
          drift={state.drift}
          history={history}
          busy={busy}
          runnerName={runnerName}
          onDeleteBaseline={id => void run(() => api.deleteBaseline(id))}
        />
      )}

      {/* ── Detail panel: one run's graph, opened via "Graph" ──────────── */}
      {detailId !== null && (
        <DetailPanel
          detail={detail}
          detailMode={detailMode}
          onDetailMode={setDetailMode}
          copied={copied}
          onCopySummary={() => {
            if (detailRecord !== null) copySummary(detailRecord);
          }}
          onShare={() => setSharing(true)}
          onClose={() => setDetailId(null)}
          sparkMode={sparkMode}
        />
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
      {/* Wrapped so the per-scene Compare shortcut can anchor the view here. */}
      <div ref={compareRef}>
        <CompareCard checked={checked} runnerName={runnerName} />
      </div>
    </>
  );
}