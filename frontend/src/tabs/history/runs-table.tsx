/**
 * The runs list: one row-card per recorded run — the compare checkbox, the
 * scene/build/runner pills (plus a warning pill on contaminated runs), an
 * inline sparkline of the scene's avg-FPS trend, the avg-FPS / 1%-low /
 * hitches mini-stats, and the Graph / Watch / Delete icon actions. Split out
 * of `History.tsx`; pure presentational, every action arrives as a callback
 * prop.
 *
 * Rows are memoized: history grows without bound (every run ever saved), and
 * the list re-renders whenever the parent's state changes — a memoized row
 * bails out unless its own record, trend or selection actually changed.
 */
import { memo, useMemo, type ReactElement } from 'react';
import type { RunRecord } from '../../lib/api';
import { fmtRunDate } from '../../lib/format';
import { Pill } from '../../components/Pill';
import { Sparkline } from '../../components/Sparkline';
import { ChartLineIcon, EyeIcon, TrashIcon } from './icons';
import { buildLabel } from './helpers';

/** How many points the row sparkline shows — the scene's most recent runs. */
const TREND_POINTS = 12;

/** Each run's own avg-FPS trend: the same scene's runs (scene name + macro
 *  hash), oldest → newest, up to and including this run, capped to the most
 *  recent `TREND_POINTS`. `history` arrives newest-first, so walking it in
 *  reverse builds every run's trend in chronological order in one pass —
 *  no per-row re-scan of the whole history. A run with no repeats still gets
 *  a one-point trend (today's avg FPS); `Sparkline` renders that as a single
 *  bar rather than throwing. */
function buildSceneTrends(history: RunRecord[]): Map<string, number[]> {
  const running = new Map<string, number[]>();
  const trends = new Map<string, number[]>();
  for (let i = history.length - 1; i >= 0; i--) {
    const r = history[i];
    const key = `${r.scene_name}\u0000${r.scene_macro_hash}`;
    const arr = running.get(key) ?? [];
    arr.push(r.stats.avg_fps);
    running.set(key, arr);
    trends.set(r.id, arr.slice(-TREND_POINTS));
  }
  return trends;
}

/** One history row-card. Memoized on its own props so a re-render of the
 *  list (e.g. a compare-selection toggle) only re-renders the rows it
 *  touches. */
const Row = memo(function Row({
  record,
  trend,
  selected,
  busy,
  detailId,
  runnerName,
  onToggleSelect,
  onToggleGraph,
  onPinBaseline,
  onDeleteRun,
}: {
  record: RunRecord;
  trend: number[];
  selected: boolean;
  busy: boolean;
  detailId: string | null;
  runnerName: (record: RunRecord) => string;
  onToggleSelect: (id: string) => void;
  onToggleGraph: (id: string) => void;
  onPinBaseline: (record: RunRecord) => void;
  onDeleteRun: (id: string) => void;
}): ReactElement {
  const s = record.stats;
  return (
    <div className="hr-row">
      <input
        type="checkbox"
        checked={selected}
        onChange={() => onToggleSelect(record.id)}
        aria-label={`Compare ${record.scene_name}`}
      />
      <div className="hr-row-scene">
        <div className="hr-row-scene-top">
          <b>{record.scene_name}</b>
          <Pill tone="accent">{buildLabel(record)}</Pill>
          <Pill tone="accent" title="Compatibility layer this run used">
            {runnerName(record)}
          </Pill>
          {record.contaminated && (
            <Pill
              tone="warn"
              title="Measured while background load competed for resources — excluded from A/B, drift, and repeatability comparisons"
            >
              Contaminated
            </Pill>
          )}
        </div>
        <div className="meta-fine mt-4">
          {fmtRunDate(record.started_at)} · Driver {record.driver_version ?? '—'}
        </div>
      </div>
      <div className="hr-row-spark" title="This scene's avg-FPS trend, oldest to newest">
        <Sparkline data={trend} mode="bars" width={92} height={28} />
      </div>
      <div className="hr-row-stats">
        <div>
          <span>Avg</span>
          <b>{s.avg_fps.toFixed(1)}</b>
        </div>
        <div>
          <span>1% low</span>
          <b>{s.low_1pct_fps.toFixed(1)}</b>
        </div>
        <div>
          <span>Hitches</span>
          <Pill tone={s.hitch_count > 0 ? 'warn' : 'good'}>{s.hitch_count}</Pill>
        </div>
      </div>
      <div className="hr-row-actions">
        <button
          type="button"
          className="hr-icon-btn"
          disabled={busy}
          aria-pressed={detailId === record.id}
          aria-label="Graph"
          title="Graph this run's frame-time series or distribution"
          onClick={() => onToggleGraph(record.id)}
        >
          <ChartLineIcon />
        </button>
        <button
          type="button"
          className="hr-icon-btn"
          disabled={busy}
          aria-label="Watch"
          title="Pin this run as its scene's regression-watch baseline"
          onClick={() => onPinBaseline(record)}
        >
          <EyeIcon />
        </button>
        <button
          type="button"
          className="hr-icon-btn danger"
          disabled={busy}
          aria-label="Delete"
          title="Delete this run"
          onClick={() => onDeleteRun(record.id)}
        >
          <TrashIcon />
        </button>
      </div>
    </div>
  );
});

export function RunsTable({
  history,
  selected,
  busy,
  detailId,
  runnerName,
  onToggleSelect,
  onToggleGraph,
  onPinBaseline,
  onDeleteRun,
}: {
  history: RunRecord[];
  /** Run ids checked for the Compare panel. */
  selected: Set<string>;
  busy: boolean;
  /** The run whose detail panel is open, or null. */
  detailId: string | null;
  /** Resolve a record's runner to its display name. */
  runnerName: (record: RunRecord) => string;
  onToggleSelect: (id: string) => void;
  onToggleGraph: (id: string) => void;
  onPinBaseline: (record: RunRecord) => void;
  onDeleteRun: (id: string) => void;
}): ReactElement {
  const trends = useMemo(() => buildSceneTrends(history), [history]);
  return (
    <div className="hr-rows">
      {history.map(record => (
        <Row
          key={record.id}
          record={record}
          trend={trends.get(record.id) ?? [record.stats.avg_fps]}
          selected={selected.has(record.id)}
          busy={busy}
          detailId={detailId}
          runnerName={runnerName}
          onToggleSelect={onToggleSelect}
          onToggleGraph={onToggleGraph}
          onPinBaseline={onPinBaseline}
          onDeleteRun={onDeleteRun}
        />
      ))}
    </div>
  );
}
