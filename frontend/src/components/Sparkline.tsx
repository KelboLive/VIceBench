import { memo, useEffect, useId, useRef, useState } from 'react';
import type { CSSProperties, ReactElement } from 'react';
import type { SparkMode } from '../state';

/**
 * SVG sparkline for frame times / fps — the React port of the mockup's
 * `sparkSVG()`. Three modes:
 * - flow: gradient-filled area, accent polyline, a traveling dash pulse
 *   (`.sp-travel`) and a pulsing head dot (`.sp-head`).
 * - bars: one rounded-top bar per sample (`.sp-bar` rise animation) over a
 *   baseline, with a glowing marker on the newest sample. After the first
 *   paint, each new data batch pops the newest bar into place
 *   (`.sp-bar.pop` / `.sp-head-pop`) so the chart reads as live; the marker
 *   rides the bar's animated top (`.sp-head-ride-*`) so it never detaches.
 * - dots: a faint connector line plus one circle per sample, sized and
 *   brightened by where the value sits in the min–max range.
 *
 * Geometry mirrors the mockup: 3px padding, min/max normalization, 132×40
 * default box. Empty/short data renders an empty (or degenerate-but-valid)
 * SVG instead of throwing.
 */

/** Inner padding used by every mode (mockup: `pad = 3`). */
const PAD = 3;

interface Point {
  x: number;
  y: number;
}

/** Min/max of `data` via a loop — never `Math.min(...data)`/`Math.max(...data)`:
 * spreading a large array as call arguments can blow the engine's
 * argument-count limit / stack (same hazard `FrameGraph` avoids). */
function minMax(data: number[]): [number, number] {
  let lo = data[0];
  let hi = data[0];
  for (let i = 1; i < data.length; i++) {
    const v = data[i];
    if (v < lo) lo = v;
    if (v > hi) hi = v;
  }
  return [lo, hi];
}

/** Min/max-normalize `data` into padded box coordinates (mockup `pt()`). */
function toPoints(data: number[], width: number, height: number): Point[] {
  const [lo, hi] = minMax(data);
  const sx = (width - 2 * PAD) / Math.max(1, data.length - 1);
  const sy = (height - 2 * PAD) / (hi - lo || 1);
  return data.map((v, i) => ({
    x: PAD + i * sx,
    y: height - PAD - (v - lo) * sy,
  }));
}

/** Mockup `linePath()`: M/L polyline through the points. */
function linePath(pts: Point[]): string {
  return pts
    .map((p, i) => `${i === 0 ? 'M' : 'L'}${p.x.toFixed(1)},${p.y.toFixed(1)}`)
    .join(' ');
}

/** Mockup `areaPath()`: the line closed down to the baseline. */
function areaPath(pts: Point[], width: number, height: number): string {
  return `${linePath(pts)} L${(width - PAD).toFixed(1)},${height - PAD} L${PAD},${height - PAD} Z`;
}

/** Mockup `barPath()`: rounded-top, square-bottom bar. */
function barPath(x: number, y: number, bw: number, bh: number): string {
  const r = Math.min(bw / 2, 3, bh);
  const f = (n: number) => n.toFixed(1);
  return [
    `M${f(x)},${f(y + bh)}`,
    `L${f(x)},${f(y + r)}`,
    `Q${f(x)},${f(y)} ${f(x + r)},${f(y)}`,
    `L${f(x + bw - r)},${f(y)}`,
    `Q${f(x + bw)},${f(y)} ${f(x + bw)},${f(y + r)}`,
    `L${f(x + bw)},${f(y + bh)}`,
    'Z',
  ].join(' ');
}

// Memoized: the dashboard re-renders on every live batch, but a tile's
// sparkline only redraws when its own props change.
export const Sparkline = memo(function Sparkline({
  data,
  mode,
  width = 132,
  height = 40,
}: {
  data: number[];
  mode: SparkMode;
  width?: number;
  height?: number;
}): ReactElement {
  // Unique gradient ids per instance so several sparklines can coexist.
  const uid = useId().replace(/[^a-zA-Z0-9]/g, '');

  // Bars mode only: after the first paint, every new data batch pops the
  // newest bar (and its ball) into place so the chart reads as live. `tick`
  // counts data updates; the newest bar's key includes it, so React remounts
  // that one element each batch and the CSS pop replays. The very first paint
  // (tick === 0) keeps the staggered intro rise instead.
  const seenData = useRef(false);
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (!seenData.current) {
      seenData.current = true;
      return;
    }
    if (mode === 'bars') setTick(t => t + 1);
  }, [data, mode]);

  const svgProps = {
    width,
    height,
    viewBox: `0 0 ${width} ${height}`,
    'aria-hidden': true,
  };

  if (data.length === 0) {
    return <svg {...svgProps} />;
  }

  const pts = toPoints(data, width, height);
  const n = data.length;

  if (mode === 'bars') {
    const slot = (width - 2 * PAD) / n;
    const bw = Math.max(2.2, slot - 1.1);
    const baseline = height - PAD;
    // The minimum sample maps exactly onto the baseline. Its stub keeps a 2px
    // height, but the top is clamped so the stub sits ON the line: the old
    // `Math.max(2, baseline - p.y)` stub's bottom sank 2px below the baseline,
    // reading as the graph dipping below zero.
    const barTop = (y: number) => Math.min(y, baseline - 2);
    const last = pts[n - 1];
    const headX = PAD + (n - 1) * slot + slot / 2;
    // The newest bar's height feeds the ball's ride keyframes (globals.css):
    // the bar scales up from its bottom, so its rendered top travels by
    // height·(1 − scale); the ball group translates by the same amount with
    // matching timing, keeping the marker welded to the bar instead of
    // hovering above it mid-animation.
    const lastTop = barTop(last.y);
    const barH = baseline - lastTop;
    // The rise variant waits the newest bar's stagger delay so both rise
    // together; the pop variant starts immediately (the bar has no delay).
    const headStyle = {
      '--sp-bar-h': `${barH.toFixed(1)}px`,
      ...(tick === 0 ? { animationDelay: `${(n - 1) * 10}ms` } : {}),
    } as CSSProperties;
    return (
      <svg {...svgProps}>
        <defs>
          <linearGradient id={`bg${uid}`} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" style={{ stopColor: 'var(--accent-hi)' }} />
            <stop offset="0.55" style={{ stopColor: 'var(--accent)' }} />
            <stop offset="1" style={{ stopColor: 'var(--accent)' }} stopOpacity={0.3} />
          </linearGradient>
        </defs>
        <line
          x1={PAD}
          y1={baseline}
          x2={width - PAD}
          y2={baseline}
          stroke="rgba(255,255,255,0.14)"
          strokeWidth={1}
        />
        {pts.map((p, i) => {
          const top = barTop(p.y);
          const d = barPath(PAD + i * slot + slot / 2 - bw / 2, top, bw, baseline - top);
          // The newest bar pops into place on each live batch (key changes with
          // `tick` so it remounts and the animation replays); older bars keep
          // their index key and their one-time intro rise.
          if (i === n - 1 && tick > 0) {
            return <path key={`pop-${tick}`} className="sp-bar pop" d={d} fill={`url(#bg${uid})`} />;
          }
          return (
            <path
              key={i}
              className="sp-bar"
              style={{ animationDelay: `${i * 10}ms` }}
              d={d}
              fill={`url(#bg${uid})`}
            />
          );
        })}
        {/* The ball rides the newest bar's top — clamped like the stub, so a
            minimum newest sample keeps the solid dot above the baseline too.
            The group's ride animation carries it through the pop/rise. */}
        <g
          key={tick > 0 ? `ball-${tick}` : 'ball'}
          className={tick > 0 ? 'sp-head-ride-pop' : 'sp-head-ride-rise'}
          style={headStyle}
        >
          <circle
            className={tick > 0 ? 'sp-head-pop' : undefined}
            cx={headX}
            cy={barTop(last.y) - 1}
            r={5}
            style={{ fill: 'var(--accent)' }}
            opacity={0.2}
          />
          <circle
            className={tick > 0 ? 'sp-head-pop' : undefined}
            cx={headX}
            cy={barTop(last.y) - 1}
            r={2.4}
            style={{ fill: 'var(--accent)' }}
          />
        </g>
      </svg>
    );
  }

  if (mode === 'dots') {
    const [lo, hi] = minMax(data);
    const range = hi - lo || 1;
    return (
      <svg {...svgProps}>
        <path
          d={linePath(pts)}
          fill="none"
          style={{ stroke: 'var(--accent)' }}
          strokeWidth={1}
          opacity={0.22}
        />
        {pts.map((p, i) => {
          const t = (data[i] - lo) / range;
          return (
            <circle
              key={i}
              cx={p.x}
              cy={p.y}
              r={1.1 + t * 2.3}
              style={{ fill: 'var(--accent)' }}
              opacity={0.3 + 0.7 * t}
            />
          );
        })}
      </svg>
    );
  }

  // flow
  const head = pts[n - 1];
  return (
    <svg {...svgProps}>
      <defs>
        <linearGradient id={`sg${uid}`} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" style={{ stopColor: 'var(--accent)' }} stopOpacity={0.35} />
          <stop offset="1" style={{ stopColor: 'var(--accent)' }} stopOpacity={0} />
        </linearGradient>
      </defs>
      <path d={areaPath(pts, width, height)} fill={`url(#sg${uid})`} />
      <path
        d={linePath(pts)}
        fill="none"
        style={{ stroke: 'var(--accent)' }}
        strokeWidth={1.5}
        opacity={0.35}
        strokeLinejoin="round"
      />
      <path
        d={linePath(pts)}
        fill="none"
        style={{ stroke: 'var(--accent)' }}
        strokeWidth={2}
        strokeLinecap="round"
        pathLength={100}
        className="sp-travel"
      />
      <circle cx={head.x} cy={head.y} r={6} style={{ fill: 'var(--accent)' }} opacity={0.18} />
      <circle className="sp-head" cx={head.x} cy={head.y} r={3.4} style={{ fill: 'var(--accent)' }} />
    </svg>
  );
});