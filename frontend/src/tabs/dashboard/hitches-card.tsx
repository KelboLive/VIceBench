/**
 * The hitches card: the flagged-count pills, the worst-hitch fine print, the
 * timeline, and the severity legend with the flag threshold line. Split out
 * of `Dashboard.tsx`; the tab file owns the severity split (it must match
 * HitchTimeline's thresholds), the card owns the layout. Pure presentational.
 */
import type { ReactElement } from 'react';
import type { Hitch } from '../../lib/api';
import { Pill } from '../../components/Pill';
import { HitchTimeline } from '../../components/HitchTimeline';

export function HitchesCard({
  hitches,
  median,
  mult,
  minorCount,
  severeCount,
  worstMs,
}: {
  hitches: Hitch[];
  /** Median frame time — the hitch severity baseline (0 when no samples). */
  median: number;
  /** The configured hitch multiplier. */
  mult: number;
  minorCount: number;
  severeCount: number;
  worstMs: number;
}): ReactElement {
  return (
    <div className="card">
      <div className="row">
        <h3 style={{ margin: 0 }}>Hitches</h3>
        <Pill tone={hitches.length === 0 ? 'good' : 'default'}>{hitches.length} Flagged This Run</Pill>
        {minorCount > 0 && <Pill tone="warn">{minorCount} Minor</Pill>}
        {severeCount > 0 && <Pill tone="bad">{severeCount} Severe</Pill>}
        <span className="spacer" />
        {hitches.length > 0 && <span className="meta-fine">worst {worstMs.toFixed(1)} ms</span>}
      </div>
      <div style={{ marginTop: 10 }}>
        <HitchTimeline hitches={hitches} medianMs={median} multiplier={mult} />
      </div>
      <div className="row" style={{ marginTop: 6 }}>
        <div className="legend" style={{ marginTop: 0 }}>
          <span>
            <span className="sw" style={{ background: 'var(--warn)' }} />
            Minor · &gt;{mult}× Median
          </span>
          <span>
            <span className="sw" style={{ background: 'var(--bad)' }} />
            Severe · &gt;{(mult * 1.5).toFixed(1)}× Median
          </span>
        </div>
        <span className="spacer" />
        <span className="meta-fine">
          {median > 0
            ? `Flag above ${(median * mult).toFixed(1)} ms · ${mult}× Median ${median.toFixed(1)} ms`
            : ''}
        </span>
      </div>
    </div>
  );
}