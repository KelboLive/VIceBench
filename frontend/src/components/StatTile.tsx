import { memo, useLayoutEffect, useRef, useState, type ReactElement, type ReactNode } from 'react';
import type { SparkMode } from '../state';
import { Sparkline } from './Sparkline';
import { Tooltip } from './Tooltip';

/**
 * One stat tile — the React port of the mockup's `renderStatCards()`:
 * label + delta chip on top, value (+ unit) below it, and the sparkline
 * stacked at the bottom at the tile's own content width.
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

/** Sparkline width fallback when measurement isn't available (jsdom / SSR). */
const SPARK_W = 132;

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
  badge,
  valueTone = 'normal',
}: {
  label: string;
  value: string;
  unit?: string;
  delta?: number | null;
  deltaGoodWhenNegative?: boolean;
  data?: number[];
  mode?: SparkMode;
  title?: string;
  /** An optional small indicator rendered beside the label — e.g. the
   *  bottleneck verdict badge next to the GPU tile. */
  badge?: ReactNode;
  /** Colors just the value text — the same approaching-a-limit convention
   *  `HitchTimeline`'s severity coloring uses (`--warn`/`--bad`), for a
   *  reading that's fine right up until it isn't (e.g. VRAM nearing its
   *  budget). Leaves the value at its default color when `'normal'`. */
  valueTone?: 'normal' | 'warn' | 'bad';
}): ReactElement {
  const showDelta = delta !== undefined && delta !== null;
  const flat = delta === 0;
  const good = deltaGoodWhenNegative ? (delta ?? 0) < 0 : (delta ?? 0) >= 0;

  // The sparkline sits below the value at the tile's content width instead of
  // beside it: values change width on every live batch ("87.0" → "105.2"), so
  // a sparkline sharing the value's row would squeeze and stretch with them
  // and jitter on every tick. Measuring the wrapper ties the sparkline's width
  // to the tile's width (window resize only), never to the data.
  const sparkWrap = useRef<HTMLDivElement>(null);
  const [sparkW, setSparkW] = useState(SPARK_W);
  useLayoutEffect(() => {
    const el = sparkWrap.current;
    if (!el) return;
    const measure = () => {
      const w = el.clientWidth;
      if (w > 0) setSparkW(w);
    };
    measure();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
    // Mount-once: this only tracks the wrapper's own size (window resize),
    // never the data — a `[data]` dependency would tear down and recreate the
    // observer on every live telemetry batch (new array reference ~10x/sec)
    // for no benefit, since ResizeObserver already reacts to size changes on
    // its own.
  }, []);

  const tile = (
    <div className="tile">
      <div className="row" style={{ justifyContent: 'space-between' }}>
        <div className="row" style={{ gap: 6 }}>
          <div className="label">{label}</div>
          {badge}
        </div>
        {showDelta ? (
          <span className={`delta ${flat ? 'flat' : good ? 'up' : 'down'}`}>{fmtDelta(delta ?? 0)}</span>
        ) : null}
      </div>
      <div
        className="value"
        style={{
          margin: 0,
          marginTop: 6,
          color: valueTone === 'normal' ? undefined : `var(--${valueTone})`,
        }}
      >
        {value}
        {unit ? <small>{unit}</small> : null}
      </div>
      {data ? (
        <div ref={sparkWrap} className="mt-8">
          <Sparkline data={data} mode={mode} width={sparkW} />
        </div>
      ) : null}
    </div>
  );

  return title ? <Tooltip content={title}>{tile}</Tooltip> : tile;
});