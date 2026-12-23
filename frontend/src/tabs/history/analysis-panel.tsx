/**
 * The History tab's analysis panel: Repeated runs, Repeatability, Regression
 * watch and Compare builds used to stack unconditionally below the runs
 * table, pushing the table out of view on scroll. They now share one panel,
 * switched between with the same on/off button-row convention as
 * `SparkToggle` / the detail panel's Time series / Distribution toggle — only
 * the active mode's card renders, so the inactive ones take zero vertical
 * space.
 *
 * Pure chrome: each card below keeps its own props, internal state and
 * rendering exactly as before (`RepeatedCard`, `RepeatabilityCard`,
 * `WatchCard`, `CompareCard` are untouched) — this component only owns which
 * one is currently showing. A mode whose card has nothing to show is
 * hidden from the switch entirely (matching the old stacked layout, where
 * an empty card simply didn't render), except Repeatability — it fetches its
 * own report on demand, so whether it has data isn't known until it answers.
 */
import type { ReactElement, RefObject } from 'react';
import type { DriftVerdict, RunRecord, Watch } from '../../lib/api';
import { RepeatedCard } from './repeated-card';
import { RepeatabilityCard } from './repeatability-panel';
import { WatchCard } from './watch-card';
import { CompareCard } from './compare-card';
import { groupRepeatedRuns } from './helpers';

type Mode = 'repeated' | 'repeatability' | 'watch' | 'compare';

export function AnalysisPanel({
  history,
  onCompareScene,
  watches,
  watchesUnreadable,
  drift,
  busy,
  runnerName,
  onDeleteBaseline,
  checked,
  mode,
  onModeChange,
  compareAnchorRef,
}: {
  history: RunRecord[];
  /** Per-scene Compare shortcut from `RepeatedCard`; also switches to Compare. */
  onCompareScene: (group: RunRecord[]) => void;
  watches: Watch[];
  watchesUnreadable: number;
  drift: DriftVerdict[];
  busy: boolean;
  runnerName: (record: RunRecord) => string;
  onDeleteBaseline: (watchId: string) => void;
  /** The checked runs, in history order, for the Compare mode. */
  checked: RunRecord[];
  mode: Mode;
  onModeChange: (mode: Mode) => void;
  /** Anchor for the per-scene Compare shortcut to scroll into view — set on
   *  the panel's own wrapper (not just the Compare card) so it's always
   *  mounted, even while another mode is active when the shortcut fires. */
  compareAnchorRef: RefObject<HTMLDivElement | null>;
}): ReactElement {
  const hasRepeated = groupRepeatedRuns(history).length > 0;
  const hasWatch = watches.length > 0 || watchesUnreadable > 0;

  const tabs: { id: Mode; label: string; shown: boolean }[] = [
    { id: 'repeated', label: 'Repeated runs', shown: hasRepeated },
    { id: 'repeatability', label: 'Repeatability', shown: true },
    { id: 'watch', label: 'Regression watch', shown: hasWatch },
    { id: 'compare', label: 'Compare builds', shown: true },
  ];
  const visible = tabs.filter(t => t.shown);
  const active = visible.some(t => t.id === mode) ? mode : visible[0]?.id ?? 'compare';

  return (
    <div ref={compareAnchorRef}>
      <div className="sparktoggle mb-8">
        {visible.map(t => (
          <button
            key={t.id}
            type="button"
            className={active === t.id ? 'on' : ''}
            aria-pressed={active === t.id}
            onClick={() => onModeChange(t.id)}
          >
            {t.label}
          </button>
        ))}
      </div>

      {active === 'repeated' && <RepeatedCard history={history} onCompare={onCompareScene} />}
      {active === 'repeatability' && <RepeatabilityCard historyCount={history.length} />}
      {active === 'watch' && (
        <WatchCard
          watches={watches}
          watchesUnreadable={watchesUnreadable}
          drift={drift}
          history={history}
          busy={busy}
          runnerName={runnerName}
          onDeleteBaseline={onDeleteBaseline}
        />
      )}
      {active === 'compare' && <CompareCard checked={checked} runnerName={runnerName} />}
    </div>
  );
}

export type { Mode as AnalysisMode };
