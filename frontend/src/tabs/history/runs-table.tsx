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
import { memo, useMemo, useRef, type ReactElement } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import type { RunRecord } from '../../lib/api';
import { fmtRunDate } from '../../lib/format';
import { Pill } from '../../components/Pill';
import { Sparkline } from '../../components/Sparkline';
import { Tooltip } from '../../components/Tooltip';
import { EmptyNote, SearchIcon } from '../../components/EmptyNote';
import { ChartLineIcon, EyeIcon, TrashIcon } from './icons';
import { inWords, runBefore, type InWords } from '../../lib/in-words';
import { buildLabel } from './helpers';

/** Estimated row-card height (px) for the virtualizer's first layout pass —
 *  it then measures each row's real height (`measureElement`) and corrects
 *  itself, so this only has to be a reasonable guess, not exact. Includes
 *  the `.hr-rows` 7px gap, reproduced per-row below since absolutely
 *  positioned rows can't rely on flex `gap`. */
const ESTIMATED_ROW_HEIGHT = 69;
const ROW_GAP = 7;

/** How many points the row sparkline shows — the scene's most recent runs. */
const TREND_POINTS = 12;

/** Each run's own avg-FPS trend: the same scene's runs (scene name + macro
 *  hash), oldest → newest, up to and including this run, capped to the most
 *  recent `TREND_POINTS`. `history` arrives newest-first, so walking it in
 *  reverse builds every run's trend in chronological order in one pass —
 *  no per-row re-scan of the whole history. A run with no repeats has
 *  a trend of one point, which isn't drawn. */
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

/** One history row-card. Memoized on its own props (`words` by its text) so a re-render of the
 *  list (e.g. a compare-selection toggle) only re-renders the rows it
 *  touches. */
const Row = memo(function Row({
  record,
  trend,
  words,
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
  /** Against the scene's run before, e.g. "4% faster than last time". */
  words: InWords | null;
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
          <Tooltip content="Compatibility layer this run used">
            <Pill tone="accent">{runnerName(record)}</Pill>
          </Tooltip>
          {record.contaminated && (
            <Tooltip content="Measured while background load competed for resources — excluded from A/B, drift, and repeatability comparisons">
              <Pill tone="warn">Contaminated</Pill>
            </Tooltip>
          )}
        </div>
        <div className="meta-fine mt-4">
          {words !== null && <span className={`words ${words.tone}`}>{words.text}. </span>}
          <span className="nowrap">{fmtRunDate(record.started_at)}</span>
        </div>
      </div>
      <Tooltip content="This scene's avg-FPS trend, oldest to newest">
        <div className="hr-row-spark">
          {trend.length > 1 && <Sparkline data={trend} mode="flow" width={92} height={28} />}
        </div>
      </Tooltip>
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
          <span>Stutters</span>
          <Pill tone={s.hitch_count > 0 ? 'warn' : 'good'}>{s.hitch_count}</Pill>
        </div>
      </div>
      <div className="hr-row-actions">
        <Tooltip content="Graph this run's frame-time series or distribution">
          <button
            type="button"
            className="hr-icon-btn labeled"
            disabled={busy}
            aria-pressed={detailId === record.id}
            onClick={() => onToggleGraph(record.id)}
          >
            <ChartLineIcon /> Graph
          </button>
        </Tooltip>
        <Tooltip content="Pin this run as its scene's regression-watch baseline">
          <button
            type="button"
            className="hr-icon-btn labeled"
            disabled={busy}
            onClick={() => onPinBaseline(record)}
          >
            <EyeIcon /> Watch
          </button>
        </Tooltip>
        <Tooltip content="Delete this run">
          <button
            type="button"
            className="hr-icon-btn labeled danger"
            disabled={busy}
            onClick={() => onDeleteRun(record.id)}
          >
            <TrashIcon /> Delete
          </button>
        </Tooltip>
      </div>
    </div>
  );
}, (a, b) =>
  a.words?.text === b.words?.text &&
  (Object.keys(a) as (keyof typeof a)[]).every(key => key === 'words' || a[key] === b[key]));

export function RunsTable({
  history,
  rows,
  selected,
  busy,
  detailId,
  runnerName,
  onToggleSelect,
  onToggleGraph,
  onPinBaseline,
  onDeleteRun,
}: {
  /** The FULL, unfiltered history — only used to build each row's
   *  own-scene trend sparkline, which must reflect every past run of that
   *  scene regardless of the active filter. */
  history: RunRecord[];
  /** The runs to actually render, in display order — `history` itself when
   *  no filter is active, or the filtered subset otherwise. */
  rows: RunRecord[];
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
  const wordsFor = (record: RunRecord) => inWords(record, runBefore(record, history), runnerName);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => ESTIMATED_ROW_HEIGHT,
    overscan: 8,
    // jsdom (and any environment without real layout) reports a 0×0
    // bounding rect before the first ResizeObserver callback, which would
    // otherwise compute an empty visible range — matches the viewport's
    // `max-height` (.hr-rows-viewport) so the initial range is sane both in
    // tests and on first paint.
    initialRect: { width: 0, height: 560 },
  });

  if (rows.length === 0) {
    return (
      <EmptyNote icon={<SearchIcon />}>No runs match the current filters.</EmptyNote>
    );
  }

  return (
    <div className="hr-rows-viewport" ref={scrollRef}>
      <div style={{ position: 'relative', height: virtualizer.getTotalSize(), width: '100%' }}>
        {virtualizer.getVirtualItems().map(item => {
          const record = rows[item.index];
          return (
            <div
              key={record.id}
              ref={virtualizer.measureElement}
              data-index={item.index}
              style={{
                position: 'absolute',
                top: 0,
                left: 0,
                width: '100%',
                paddingBottom: ROW_GAP,
                transform: `translateY(${item.start}px)`,
              }}
            >
              <Row
                record={record}
                trend={trends.get(record.id) ?? [record.stats.avg_fps]}
                words={wordsFor(record)}
                selected={selected.has(record.id)}
                busy={busy}
                detailId={detailId}
                runnerName={runnerName}
                onToggleSelect={onToggleSelect}
                onToggleGraph={onToggleGraph}
                onPinBaseline={onPinBaseline}
                onDeleteRun={onDeleteRun}
              />
            </div>
          );
        })}
      </div>
    </div>
  );
}
