/**
 * The History tab: every past run in a table, a per-run detail panel with the
 * frame-time time series / distribution graph, and a frontend-only Compare
 * view across any runs you check. Ports the egui `ui/history.rs` behavior onto
 * the mockup's markup — only existing globals.css classes, no new CSS.
 *
 * This file owns the tab's STATE: the compare selection, the open detail panel
 * and its loading, the "Copied" feedback timer, the active analysis mode, and
 * the run/pin/copy callbacks. The table, cards and panel live in `./history/`
 * so each one is a small presentational component with explicit props:
 *
 * - `history/runs-table.tsx`      — the runs table, pinned at the top of the
 *                                   tab so it never scrolls out of view
 * - `history/detail-panel.tsx`    — one run's graph panel, opened via "Graph"
 *                                   and kept next to the table (contextual to
 *                                   whichever run opened it)
 * - `history/analysis-panel.tsx`  — the shared panel below the table: a mode
 *                                   switch (same on/off convention as
 *                                   `SparkToggle`) over the four analyses,
 *                                   only one of which renders at a time:
 *   - `history/repeated-card.tsx`      — median/spread over repeated scenes,
 *                                        plus the per-scene Compare shortcut
 *   - `history/repeatability-panel.tsx` — per-scene run-to-run noise (CV)
 *   - `history/watch-card.tsx`          — pinned baselines + drift verdicts
 *   - `history/compare-card.tsx`        — the frontend-only Compare view
 * - `history/helpers.ts`          — the pure label/tone helpers (re-exported
 *                                   below so the unit tests keep importing
 *                                   them from here)
 * - `history/histogram.tsx`       — the distribution view
 *
 * The components render the same DOM the monolith produced, so the
 * behavior-based tests (DOM queries) stay green.
 */
import { useEffect, useMemo, useRef, useState, type ReactElement } from 'react';
import { api, type RunDetail, type RunRecord } from '../lib/api';
import { useStore } from '../state';
import { useCommandRunner } from '../lib/useCommandRunner';
import { useConfirmDialog } from '../lib/useConfirmDialog';
import { useCopiedFeedback } from '../lib/useCopiedFeedback';
import { fmtRunDate, fmtMmSs } from '../lib/format';
import { Menu } from '../components/Menu';
import { EmptyNote } from '../components/EmptyNote';
import { ReportCard } from '../components/ReportCard';
import { ReportModal } from '../components/ReportModal';
import { RunsTable } from './history/runs-table';
import { AnalysisPanel, type AnalysisMode } from './history/analysis-panel';
import { DetailPanel } from './history/detail-panel';
import { FilterBar } from './history/filter-bar';
import {
  buildLabel,
  defaultHistoryFilters,
  distinctScenes,
  filterHistory,
  groupRepeatedRuns,
  type HistoryFilters,
} from './history/helpers';
import { exportRunCsv, exportRunJson } from '../lib/run-data-export';
import { EyeIcon, FilmIcon, ListCheckIcon, RepeatIcon } from './history/icons';

export { buildLabel, driftCallLabel, driftCallTone, settingsDiffer } from './history/helpers';

export function History(): ReactElement | null {
  const { state, sparkMode, pushToast, runToShow, showRun } = useStore();

  // Busy-guarded command runner (shared hook — see lib/useCommandRunner).
  const { busy, run } = useCommandRunner('History command');
  const { requestConfirm, confirmDialog } = useConfirmDialog();
  /** Run ids checked for the Compare panel (frontend-local). */
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  /** The run whose detail panel is open (frontend-local). */
  const [detailId, setDetailId] = useState<string | null>(null);
  const [detail, setDetail] = useState<RunDetail | null>(null);
  /** 'series' = time series, 'hist' = distribution (frontend-local). */
  const [detailMode, setDetailMode] = useState<'series' | 'hist' | 'lows'>('series');
  /** Brief "Copied" feedback on the Copy Summary button (shared hook —
   *  see lib/useCopiedFeedback). */
  const { copied, copy } = useCopiedFeedback();
  const [sharing, setSharing] = useState(false);
  /** The filter bar's current search/scene/date-range picks (frontend-only,
   *  client-side over the already-loaded `state.history` — no backend
   *  command). */
  const [filters, setFilters] = useState<HistoryFilters>(defaultHistoryFilters);
  /** Anchor target for the per-scene Compare shortcut (RepeatedCard). */
  const compareRef = useRef<HTMLDivElement | null>(null);
  /** Which analysis mode the shared panel below the runs table shows
   *  (Repeated runs / Repeatability / Regression watch / Compare builds). */
  const [analysisMode, setAnalysisMode] = useState<AnalysisMode>('repeated');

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

  // "See it" on a run that just finished: open it, and go to it.
  const detailRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    if (!runToShow) return;
    setDetailId(runToShow);
    showRun(null);
  }, [runToShow, showRun]);
  useEffect(() => {
    if (detail !== null) detailRef.current?.scrollIntoView?.({ behavior: 'smooth', block: 'nearest' });
  }, [detail]);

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

  /** Resolve a record's runner to its display name given a runner-options
   *  list; older records (null) predate the runner stamp and ran on the
   *  default layer, VODKA. Takes the options explicitly (rather than
   *  closing over `state`) so it can be built before the `state === null`
   *  early return below, for the hooks that must run unconditionally. */
  const runnerNameWith =
    (options: { id: string; display_name: string }[]) =>
    (record: RunRecord): string =>
      options.find(o => o.id === record.runner)?.display_name ?? 'VODKA';

  // Hooks must run unconditionally, ahead of the `state === null` early
  // return below — both read `state` defensively (empty fallback) so the
  // dependent values are safe to compute even before the store has loaded.
  const scenes = useMemo(() => distinctScenes(state?.history ?? []), [state]);
  const filteredHistory = useMemo(
    () =>
      state === null
        ? []
        : filterHistory(state.history, filters, runnerNameWith(state.runner.options)),
    [state, filters],
  );

  if (state === null) return null;

  const history = state.history;
  const count = history.length;
  // Stat strip, Watch card and Repeated-runs card all read the FULL history
  // — filtering only narrows which rows the runs list shows, never these.
  const scenesTracked = new Set(history.map(r => r.scene_name)).size;
  const repeatedCount = groupRepeatedRuns(history).length;

  /** Resolve a record's runner to its display name; older records (null)
   *  predate the runner stamp and ran on the default layer, VODKA. */
  const runnerName = runnerNameWith(state.runner.options);

  const filterActive =
    filters.search.trim() !== '' || filters.scene !== '' || filters.dateRange !== 'all';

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
    requestConfirm('Delete this run? This cannot be undone.', () => {
      setSelected(prev => {
        if (!prev.has(id)) return prev;
        const next = new Set(prev);
        next.delete(id);
        return next;
      });
      if (detailId === id) setDetailId(null);
      void run(() => api.deleteRun(id));
    });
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
      requestConfirm(
        `Re-pin the baseline for ${record.scene_name}? The current watch (${what}) will be replaced.`,
        () => void run(() => api.setBaseline(record.id, null)),
        'Re-pin',
      );
      return;
    }
    void run(() => api.setBaseline(record.id, null));
  };

  /** Plain-text run summary for a quick share (mockup shape, history.rs spirit). */
  const copySummary = (record: RunRecord) => {
    const s = record.stats;
    const text =
      `${record.scene_name} — ${buildLabel(record)} · ${runnerName(record)}\n` +
      `${fmtRunDate(record.started_at)} · Driver ${record.driver_version ?? '—'}\n` +
      `Avg ${s.avg_fps.toFixed(1)} FPS · 1% low ${s.low_1pct_fps.toFixed(1)} FPS\n` +
      `Stutters ${s.hitch_count} · Duration ${fmtMmSs(s.duration_s)}`;
    void copy(text);
  };

  /** Raw-data export: the open run's per-sample series + summary stats as
   *  CSV, or its full detail as one JSON file. Errors (e.g. the save dialog
   *  itself failing) surface as a toast rather than silently doing nothing —
   *  same treatment as the other command failures above. */
  const exportDetailCsv = () => {
    if (detail === null) return;
    exportRunCsv(detail, detail.record.scene_name).catch(err => {
      console.error('export run CSV failed', err);
      pushToast(err instanceof Error ? err.message : 'Could not export the run as CSV.', 'Error');
    });
  };
  const exportDetailJson = () => {
    if (detail === null) return;
    exportRunJson(detail, detail.record.scene_name).catch(err => {
      console.error('export run JSON failed', err);
      pushToast(err instanceof Error ? err.message : 'Could not export the run as JSON.', 'Error');
    });
  };

  // ── Compare selection (frontend-only, over the current history) ─────────
  // Oldest first: the earlier run is what a later one is measured against.
  const checked = history.filter(r => selected.has(r.id)).reverse();

  const showComparison = () => {
    setAnalysisMode('compare');
    // Once it's drawn: what's above it can still change height.
    setTimeout(() => compareRef.current?.scrollIntoView?.({ behavior: 'smooth', block: 'start' }));
  };

  /** Per-scene compare shortcut: check the scene's last two runs (history is
   *  newest-first, so the group arrives newest-first too) and anchor to the
   *  Compare panel, so the comparison is visible without hunting for
   *  checkboxes and scrolling past the cards above. Replaces any manual
   *  selection — it's a quick action with a defined outcome. */
  const compareScene = (group: RunRecord[]) => {
    setSelected(new Set(group.slice(0, 2).map(r => r.id)));
    showComparison();
  };

  const detailRecord = detail?.record ?? null;

  return (
    <>
      <div className="page-head">
        <h2>History</h2>
        <span className="spacer" />
        <Menu
          className="btn"
          disabled={busy}
          items={[
            { label: 'Import a run…', onClick: () => void run(() => api.importRunDialog()) },
            { label: 'Import a folder of runs…', onClick: () => void run(() => api.importRunsFolderDialog()) },
            { label: 'Export everything as CSV…', onClick: () => void run(() => api.exportAllCsvDialog()) },
            { label: 'Look for new runs', onClick: () => void run(() => api.findRuns()) },
          ]}
        >
          Import and export
        </Menu>
      </div>

      {/* ── Stat strip: at-a-glance counts for the tab ──────────────────── */}
      <div className="hr-strip">
        <div className="hr-stat">
          <span className="icn">
            <ListCheckIcon />
          </span>
          <div>
            <div className="label">Runs recorded</div>
            <div className="value">
              {filterActive ? `${filteredHistory.length} of ${count}` : count}
            </div>
          </div>
        </div>
        <div className="hr-stat">
          <span className="icn">
            <FilmIcon />
          </span>
          <div>
            <div className="label">Scenes tracked</div>
            <div className="value">{scenesTracked}</div>
          </div>
        </div>
        <div className="hr-stat">
          <span className="icn">
            <EyeIcon />
          </span>
          <div>
            <div className="label">Watching</div>
            <div className="value">{state.watches.length}</div>
          </div>
        </div>
        <div className="hr-stat">
          <span className="icn">
            <RepeatIcon />
          </span>
          <div>
            <div className="label">Repeated set</div>
            <div className="value">{repeatedCount}</div>
          </div>
        </div>
      </div>

      <p className="desc mb-12">Tick two or more runs to compare them.</p>

      {/* ── Filter bar: search / scene / date-range, client-side over
            state.history ─────────────────────────────────────────────── */}
      {count > 0 && <FilterBar filters={filters} scenes={scenes} onChange={setFilters} />}

      {/* ── Runs table ─────────────────────────────────────────────────── */}
      {count === 0 ? (
        <EmptyNote>No runs recorded yet — run a benchmark to populate History.</EmptyNote>
      ) : (
        <RunsTable
          history={history}
          rows={filteredHistory}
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

      {/* ── Detail panel: one run's graph, opened via "Graph" — kept next to
            the table rather than folded into the analysis switcher below,
            since it's tied to whichever run row opened it, not a standing
            analysis view ──────────────────────────────────────────────── */}
      <div ref={detailRef}>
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
          onExportCsv={exportDetailCsv}
          onExportJson={exportDetailJson}
          onClose={() => setDetailId(null)}
          sparkMode={sparkMode}
        />
      )}
      </div>

      {sharing && detail !== null && (
        <ReportModal
          title={`${detail.record.scene_name} — shareable report`}
          baseName={detail.record.scene_name}
          onClose={() => setSharing(false)}
        >
          <ReportCard record={detail.record} samples={detail.samples} runnerDisplayName={runnerName(detail.record)} />
        </ReportModal>
      )}

      {/* ── Analysis panel: Repeated runs / Repeatability / Regression watch /
            Compare builds, switched by a mode toggle so only one renders at a
            time and the runs table above stays in view ──────────────────── */}
      <AnalysisPanel
        history={history}
        onCompareScene={compareScene}
        watches={state.watches}
        watchesUnreadable={state.watches_unreadable}
        drift={state.drift}
        busy={busy}
        runnerName={runnerName}
        onDeleteBaseline={id => {
          // Deleting a watch is recoverable (the runs stay untouched, and
          // re-pinning is one click), but it silently drops the drift
          // baseline — confirm like every other delete in the app.
          requestConfirm(
            'Remove this watch? The runs stay untouched — you can re-pin a baseline any time.',
            () => void run(() => api.deleteBaseline(id)),
            'Remove',
          );
        }}
        checked={checked}
        mode={analysisMode}
        onModeChange={setAnalysisMode}
        compareAnchorRef={compareRef}
      />

      {/* What to do with the ticked runs, in reach wherever the list is. */}
      {checked.length > 0 && (
        <div className="save-pill sticky" role="status">
          <span className="change-count">
            {checked.length === 1 ? 'Tick one more to compare' : `${checked.length} runs ticked`}
          </span>
          <button type="button" className="btn ghost" onClick={() => setSelected(new Set())}>
            Clear
          </button>
          {checked.length > 1 && (
            <button type="button" className="btn primary" onClick={showComparison}>
              Compare {checked.length} runs
            </button>
          )}
        </div>
      )}

      {confirmDialog}
    </>
  );
}