/**
 * The "Repeated runs" card: groups of 2+ runs that replayed the same
 * recording (scene name + macro hash), showing the median and min–max spread
 * of avg FPS, 1% low and hitches — plus a per-scene **Compare** shortcut that
 * checks the scene's last two runs and anchors to the Compare panel (the
 * grouping data for that shortcut already lives here). Split out of
 * `History.tsx`; the grouping is pure derivation over the loaded history, so
 * the card does it itself and renders nothing when there are no repeated
 * scenes.
 */
import type { ReactElement } from 'react';
import type { RunRecord } from '../../lib/api';
import { median } from '../../lib/verdict';

export function RepeatedCard({
  history,
  onCompare,
}: {
  history: RunRecord[];
  /** Check this scene's runs for the Compare panel (History owns the state). */
  onCompare: (group: RunRecord[]) => void;
}): ReactElement | null {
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
  if (aggregated.length === 0) return null;

  return (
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
              <th></th>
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
                  <td>
                    {/* One-click compare: the scene's last two runs (history is
                        newest-first), checked and anchored to the Compare panel
                        — no hunting for checkboxes, no scrolling past the cards
                        above. */}
                    <button
                      type="button"
                      className="btn small ghost"
                      aria-label={`Compare the last 2 runs of ${group[0].scene_name}`}
                      title={`Compare ${group[0].scene_name}'s last 2 runs side by side`}
                      onClick={() => onCompare(group)}
                    >
                      Compare
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </div>
  );
}