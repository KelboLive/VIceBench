import { memo, type ReactElement } from 'react';
import type { SparkMode } from '../state';
import { Sparkline } from './Sparkline';

/**
 * One stat tile — the React port of the mockup's `renderStatCards()`:
 * label + delta chip on top, value (+ unit) and a sparkline on the bottom.
 *
 * Delta semantics: the arrow/sign follows the delta's own sign, while the
 * `.up`/`.down` tone follows whether the change is *good* — flipped by
 * `deltaGoodWhenNegative` for stats where a drop is an improvement (frame
 * time, 1% lows). Labels arrive in normal case; the stylesheet uppercases
 * them. Units render lowercase via `.tile .value small`.
 */

/** Signed delta as "▲ +13.1" / "▼ −1.2" (mockup glyphs; integers stay bare).
 *  A zero change renders "±0" — no improvement arrow for "no change". */
function fmtDelta(delta: number): string {
  const abs = Math.abs(delta);
  const text = Number.isInteger(abs) ? String(abs) : abs.toFixed(1);
  if (delta === 0) return `±${text}`;
  return `${delta < 0 ? '▼ −' : '▲ +'}${text}`;
}

// Memoized: the dashboard re-renders on every live batch, but a tile only
// redraws when its own label/value/delta/data actually change.
export const StatTile = memo(function StatTile({
  label,
  value,
  unit,
  delta,
  deltaGoodWhenNegative = false,
  data,
  mode = 'bars',
  title,
}: {
  label: string;
  value: string;
  unit?: string;
  delta?: number | null;
  deltaGoodWhenNegative?: boolean;
  data?: number[];
  mode?: SparkMode;
  title?: string;
}): ReactElement {
  const showDelta = delta !== undefined && delta !== null;
  const flat = delta === 0;
  const good = deltaGoodWhenNegative ? (delta ?? 0) < 0 : (delta ?? 0) >= 0;

  return (
    <div className="tile" title={title}>
      <div className="row" style={{ justifyContent: 'space-between' }}>
        <div className="label">{label}</div>
        {showDelta ? (
          <span className={`delta ${flat ? 'flat' : good ? 'up' : 'down'}`}>{fmtDelta(delta ?? 0)}</span>
        ) : null}
      </div>
      <div
        className="row"
        style={{ justifyContent: 'space-between', marginTop: 6, alignItems: 'flex-end' }}
      >
        <div className="value" style={{ margin: 0 }}>
          {value}
          {unit ? <small>{unit}</small> : null}
        </div>
        {data ? <Sparkline data={data} mode={mode} /> : null}
      </div>
    </div>
  );
});