/**
 * The "Repeatability" card: run-to-run noise for every scene run two or more
 * times, read from the backend's `repeatability_report` command (wraps
 * `src-tauri/src/repeatability.rs`'s `assess_repeatability` — the same noise
 * floor the A/B verdict's noise band is built from, see
 * `crate::ab_test`). Fetched on demand like the A/B verdict (`AbTest.tsx`'s
 * `abVerdict`), not part of every `AppState` snapshot, and refetched whenever
 * the history's run count changes so a newly saved run updates it.
 *
 * Deliberately no pass/fail threshold — the backend module's own doc comment
 * is explicit that calibrating one is future work. The cut points below only
 * pick a quiet/warn tone for the table; they are not a verified noise-floor
 * standard.
 */
import { useEffect, useMemo, useState, type ReactElement } from 'react';
import { api, type RepeatabilityReport, type SceneRepeatability } from '../../lib/api';
import { Pill } from '../../components/Pill';
import { Tooltip } from '../../components/Tooltip';
import { GaugeIcon } from './icons';

/** Tone cut points for a metric's coefficient of variation (CV = std_dev /
 *  mean). ILLUSTRATIVE ONLY, not a verified repeatability threshold — the
 *  backend module intentionally hardcodes no pass/fail call (calibrating one
 *  needs real paired game runs this harness is still collecting). Below 3%
 *  reads as quiet/"good"; 8% and above reads as "warn"; the band between is
 *  the default (unremarkable) tone. */
const CV_GOOD_BELOW = 0.03;
const CV_WARN_AT_OR_ABOVE = 0.08;

function cvTone(cv: number): 'good' | 'warn' | 'default' {
  if (cv >= CV_WARN_AT_OR_ABOVE) return 'warn';
  if (cv < CV_GOOD_BELOW) return 'good';
  return 'default';
}

function fmtPct(cv: number): string {
  return `${(cv * 100).toFixed(1)}%`;
}

type SortKey = 'scene_name' | 'run_count' | 'avg_fps_cv' | 'low_1pct_cv' | 'hitch_cv';

/** One clickable, sort-indicating column header. Declared at module scope
 *  (not inline in the table render) so it isn't recreated as a new component
 *  type every render — recreating it would reset its DOM identity and blow
 *  away the row-level state React would otherwise preserve. */
function SortHeader({
  label,
  sortKey: key,
  activeKey,
  desc,
  onToggle,
}: {
  label: string;
  sortKey: SortKey;
  activeKey: SortKey;
  desc: boolean;
  onToggle: (key: SortKey) => void;
}): ReactElement {
  const active = activeKey === key;
  return (
    <th
      role="button"
      tabIndex={0}
      style={{ cursor: 'pointer', userSelect: 'none' }}
      aria-sort={active ? (desc ? 'descending' : 'ascending') : 'none'}
      onClick={() => onToggle(key)}
      onKeyDown={e => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          onToggle(key);
        }
      }}
    >
      {label}
      {active && <span className="muted ml-6">{desc ? '▼' : '▲'}</span>}
    </th>
  );
}

function sortValue(g: SceneRepeatability, key: SortKey): number | string {
  switch (key) {
    case 'scene_name':
      return g.scene_name.toLowerCase();
    case 'run_count':
      return g.run_count;
    case 'avg_fps_cv':
      return g.avg_fps.cv;
    case 'low_1pct_cv':
      return g.low_1pct_fps.cv;
    case 'hitch_cv':
      return g.hitch_count.cv;
  }
}

export function RepeatabilityCard({ historyCount }: { historyCount: number }): ReactElement | null {
  const [report, setReport] = useState<RepeatabilityReport | null>(null);
  const [sortKey, setSortKey] = useState<SortKey>('scene_name');
  const [sortDesc, setSortDesc] = useState(false);

  // Refetched whenever the run count changes (a new save, a delete, an
  // import) — the report is computed fresh from `App::history` on the
  // backend, so there's nothing to invalidate beyond asking again.
  useEffect(() => {
    let cancelled = false;
    api
      .repeatabilityReport()
      .then(r => {
        if (!cancelled) setReport(r);
      })
      .catch(err => {
        console.error('repeatability_report failed', err);
      });
    return () => {
      cancelled = true;
    };
  }, [historyCount]);

  const sorted = useMemo(() => {
    if (report === null) return [];
    const rows = [...report.groups];
    rows.sort((a, b) => {
      const av = sortValue(a, sortKey);
      const bv = sortValue(b, sortKey);
      const cmp = typeof av === 'string' && typeof bv === 'string' ? av.localeCompare(bv) : (av as number) - (bv as number);
      return sortDesc ? -cmp : cmp;
    });
    return rows;
  }, [report, sortKey, sortDesc]);

  if (report === null || report.groups.length === 0) return null;

  const toggleSort = (key: SortKey) => {
    if (sortKey === key) {
      setSortDesc(prev => !prev);
    } else {
      setSortKey(key);
      setSortDesc(false);
    }
  };

  return (
    <div className="card">
      <h3 className="icon-h">
        <GaugeIcon />
        Repeatability
      </h3>
      <p className="desc mt-0">
        How much the headline metrics move run to run for scenes replayed 2+ times — the
        same noise floor the A/B verdict's noise band and the Watch drift call are built
        from. A low coefficient of variation (CV) means the methodology is repeatable; a
        high one means a delta between builds or settings can't be trusted yet. This is a
        measurement, not a verdict — there's no pass/fail call here.
      </p>
      {report.avg_fps_cv_median !== null && (
        <div className="mb-8">
          <span className="muted">Median avg-FPS CV across every scene</span>{' '}
          <Pill tone={cvTone(report.avg_fps_cv_median)}>{fmtPct(report.avg_fps_cv_median)}</Pill>
        </div>
      )}
      <div className="table-scroll">
        <table>
          <thead>
            <tr>
              <SortHeader label="Scene" sortKey="scene_name" activeKey={sortKey} desc={sortDesc} onToggle={toggleSort} />
              <SortHeader label="Runs" sortKey="run_count" activeKey={sortKey} desc={sortDesc} onToggle={toggleSort} />
              <SortHeader label="Avg-FPS CV" sortKey="avg_fps_cv" activeKey={sortKey} desc={sortDesc} onToggle={toggleSort} />
              <SortHeader label="1%-low CV" sortKey="low_1pct_cv" activeKey={sortKey} desc={sortDesc} onToggle={toggleSort} />
              <SortHeader label="Stutter CV" sortKey="hitch_cv" activeKey={sortKey} desc={sortDesc} onToggle={toggleSort} />
              <th>Hardware</th>
            </tr>
          </thead>
          <tbody>
            {sorted.map(g => (
              <tr key={`${g.scene_name}\u0000${g.scene_macro_hash}`}>
                <td>
                  <b>{g.scene_name}</b>
                  {g.excluded_contaminated > 0 && (
                    <div className="meta-fine">
                      <span className="muted">
                        {g.excluded_contaminated} contaminated run(s) excluded
                      </span>
                    </div>
                  )}
                </td>
                <td className="num">{g.run_count}</td>
                <td className="num">
                  <Pill tone={cvTone(g.avg_fps.cv)}>{fmtPct(g.avg_fps.cv)}</Pill>
                </td>
                <td className="num">
                  <Pill tone={cvTone(g.low_1pct_fps.cv)}>{fmtPct(g.low_1pct_fps.cv)}</Pill>
                </td>
                <td className="num">
                  <Pill tone={cvTone(g.hitch_count.cv)}>{fmtPct(g.hitch_count.cv)}</Pill>
                </td>
                <td>
                  {g.mixed_hardware ? (
                    <Tooltip content="This scene's clean runs span more than one CPU/GPU — the variance above mixes a hardware change with run-to-run noise">
                      <Pill tone="warn">Mixed HW</Pill>
                    </Tooltip>
                  ) : (
                    <span className="muted">—</span>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {report.single_run_scenes > 0 && (
        <p className="meta-fine mt-8">
          {report.single_run_scenes} scene(s) run only once aren't shown — no noise floor is
          measurable from a single run.
        </p>
      )}
    </div>
  );
}
