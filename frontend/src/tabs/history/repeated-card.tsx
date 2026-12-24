/**
 * The "Repeated runs" card: groups of 2+ runs that replayed the same
 * recording (scene name + macro hash), showing the median and min–max spread
 * of avg FPS, 1% low and hitches — plus a per-scene **Compare** shortcut that
 * checks the scene's last two runs and anchors to the Compare panel. Split
 * out of `History.tsx`; promoted into its own small bordered card with an
 * icon header, one mini-row per repeated scene instead of a plain table —
 * same data, the row-card visual language used across the tab.
 */
import type { ReactElement } from 'react';
import type { RunRecord } from '../../lib/api';
import { median } from '../../lib/verdict';
import { RepeatIcon, ChartLineIcon } from './icons';
import { groupRepeatedRuns } from './helpers';
import { Tooltip } from '../../components/Tooltip';

export function RepeatedCard({
  history,
  onCompare,
}: {
  history: RunRecord[];
  /** Check this scene's runs for the Compare panel (History owns the state). */
  onCompare: (group: RunRecord[]) => void;
}): ReactElement | null {
  const aggregated = groupRepeatedRuns(history);
  if (aggregated.length === 0) return null;

  return (
    <div className="card">
      <h3 className="icon-h">
        <RepeatIcon />
        Repeated runs
      </h3>
      <p className="desc mt-0">
        Median and spread across every run that replayed the same recording.
      </p>
      <div className="hr-mini-rows">
        {aggregated.map(group => {
          const avg = group.map(r => r.stats.avg_fps);
          const low = group.map(r => r.stats.low_1pct_fps);
          const hitches = group.map(r => r.stats.hitch_count);
          const fmtCount = (v: number) => (Number.isInteger(v) ? String(v) : v.toFixed(1));
          return (
            <div
              className="hr-mini-row"
              key={`${group[0].scene_name}\u0000${group[0].scene_macro_hash}`}
            >
              <div className="hr-mini-row-scene">
                <b>{group[0].scene_name}</b>
                <span className="muted ml-6">{group.length} runs</span>
              </div>
              <div className="hr-mini-row-stats">
                <div>
                  <span>Avg FPS</span>
                  <b>
                    {median(avg).toFixed(1)}
                    <span className="muted ml-6">
                      {Math.min(...avg).toFixed(1)}–{Math.max(...avg).toFixed(1)}
                    </span>
                  </b>
                </div>
                <div>
                  <span>1% Low</span>
                  <b>
                    {median(low).toFixed(1)}
                    <span className="muted ml-6">
                      {Math.min(...low).toFixed(1)}–{Math.max(...low).toFixed(1)}
                    </span>
                  </b>
                </div>
                <div>
                  <span>Stutters</span>
                  <b>
                    {fmtCount(median(hitches))}
                    <span className="muted ml-6">
                      {Math.min(...hitches)}–{Math.max(...hitches)}
                    </span>
                  </b>
                </div>
              </div>
              {/* One-click compare: the scene's last two runs (history is
                  newest-first), checked and anchored to the Compare panel —
                  no hunting for checkboxes, no scrolling past the cards
                  above. */}
              <Tooltip content={`Compare ${group[0].scene_name}'s last 2 runs side by side`}>
                <button
                  type="button"
                  className="hr-icon-btn"
                  aria-label={`Compare the last 2 runs of ${group[0].scene_name}`}
                  onClick={() => onCompare(group)}
                >
                  <ChartLineIcon />
                </button>
              </Tooltip>
            </div>
          );
        })}
      </div>
    </div>
  );
}
