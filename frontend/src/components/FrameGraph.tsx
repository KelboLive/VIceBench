/**
 * The big frame-time graph on the dashboard — the React port of the mockup's
 * `frameGraph()` (mockups/vicebench-tauri.html). One render path for all three
 * spark styles (flow / bars / dots), a snapped y-scale so the chart doesn't
 * rescale on every tick, HTML axis labels (never SVG <text>, so they don't
 * stretch with the viewBox), and a crosshair + tip on hover.
 *
 * Geometry mirrors the mockup exactly: a fixed 1120×200 viewBox stretched to
 * the card width (`preserveAspectRatio="none"`), `padL = 34` for the y-axis
 * gutter and `pad = 10` on the other three sides. Samples arrive at 10 Hz, so
 * the x window spans `(n - 1) * 0.1` seconds and the x-axis reads as real time.
 */
import { memo, useId, useRef, useState, type MouseEvent, type ReactElement } from 'react';
import type { Snapshot } from '../lib/api';
import type { SparkMode } from '../state';
import { CompareIcon, EmptyNote } from './EmptyNote';

/** Fixed drawing surface — stretched to the container width, never clipped. */
const W = 1120;
const H = 200;
const PAD = 10;
const PAD_L = 34;
/** `--accent` as a literal so SVG fills/strokes render without var() quirks. */
const ACCENT = '#4FE8D3';

/** Rounded-top bar path (mockup `barPath`), in viewBox units. */
function barPath(x: number, y: number, bw: number, bh: number): string {
  const r = Math.min(bw / 2, 3, bh);
  const f = (n: number) => n.toFixed(1);
  return (
    `M${f(x)},${f(y + bh)} L${f(x)},${f(y + r)} Q${f(x)},${f(y)} ${f(x + r)},${f(y)} ` +
    `L${f(x + bw - r)},${f(y)} Q${f(x + bw)},${f(y)} ${f(x + bw)},${f(y + r)} ` +
    `L${f(x + bw)},${f(y + bh)} Z`
  );
}

// Memoized: the dashboard re-renders on every live batch, but the graph
// only redraws when its samples or mode actually change.
export const FrameGraph = memo(function FrameGraph(props: {
  samples: Snapshot[];
  mode: SparkMode;
}): ReactElement {
  const { samples, mode } = props;
  const svgRef = useRef<SVGSVGElement>(null);
  const [hover, setHover] = useState<number | null>(null);
  const [tipLeft, setTipLeft] = useState(0);
  // Unique gradient ids so two <FrameGraph>s on one page never collide.
  const gid = `fg${useId().replace(/[^a-zA-Z0-9]/g, '')}`;

  if (samples.length === 0) {
    return (
      <EmptyNote icon={<CompareIcon />}>
        No frame samples yet — start a benchmark to draw the frame-time graph.
      </EmptyNote>
    );
  }

  const vals = samples.map(s => s.frame_ms);
  const n = vals.length;
  // `hover` indexes the current buffer, but the buffer can shrink under the
  // pointer (a run restart clears it, then refills it smaller) while the pointer
  // rests over the chart — `hover` would then point past the end and
  // `vals[hover]` would be `undefined`, throwing inside render. Derive a safe
  // index so the crosshair/tip always read a defined sample.
  const h = hover === null ? null : Math.min(hover, n - 1);
  // Snap the y-range to 2 ms steps so the chart doesn't rescale (and jump) on
  // every tick; gridlines then sit on round ms values. Reduce with a loop rather
  // than `Math.min(...vals)`/`Math.max(...vals)`: History renders the ENTIRE run
  // here (potentially tens of thousands of samples), and spreading that many
  // elements as call arguments blows the argument-count limit / stack.
  let minV = vals[0];
  let maxV = vals[0];
  for (let i = 1; i < n; i++) {
    const v = vals[i];
    if (v < minV) minV = v;
    if (v > maxV) maxV = v;
  }
  const lo = Math.floor((minV * 0.9) / 2) * 2;
  const hi = Math.ceil((maxV * 1.1) / 2) * 2;
  const slot = (W - PAD_L - PAD) / n;
  const sy = (H - 2 * PAD) / (hi - lo || 1);
  const yOf = (v: number) => H - PAD - (v - lo) * sy;
  const xOf = (i: number) => PAD_L + i * slot + slot / 2;
  const step = hi - lo > 12 ? 4 : 2;

  // Horizontal gridlines + y tick labels (HTML overlay, positioned by %).
  const grid: { y: number; v: number }[] = [];
  for (let v = lo + step; v < hi; v += step) grid.push({ y: yOf(v), v });

  // X-axis time labels at 0, 1/3, 2/3, 1 of the span; "now" at the right end.
  const span = (n - 1) * 0.1;
  const useSecs = span < 10;
  const xTicks =
    n >= 2
      ? [0, 1 / 3, 2 / 3, 1].map(fr => {
          const idx = Math.round(fr * (n - 1));
          const back = span * (1 - fr);
          const label = fr === 1 || back < 0.05 ? 'now' : useSecs ? `-${back.toFixed(1)}s` : `-${Math.round(back)}s`;
          return { left: (xOf(idx) / W) * 100, label };
        })
      : [];

  // The frame-time series in the chosen style.
  let defs: ReactElement | null = null;
  let series: ReactElement;
  if (mode === 'dots') {
    const line = vals.map((v, i) => `${i ? 'L' : 'M'}${xOf(i)},${yOf(v)}`).join(' ');
    series = (
      <>
        <path d={line} fill="none" stroke={ACCENT} strokeWidth="1" opacity=".20" />
        {vals.map((v, i) => {
          const t = (v - lo) / (hi - lo || 1);
          return (
            <circle
              key={i}
              cx={xOf(i)}
              cy={yOf(v)}
              r={1.2 + t * 2.4}
              fill={ACCENT}
              opacity={0.3 + 0.65 * t}
            />
          );
        })}
      </>
    );
  } else if (mode === 'flow') {
    const line = vals.map((v, i) => `${i ? 'L' : 'M'}${xOf(i)},${yOf(v)}`).join(' ');
    const area = `${line} L${xOf(n - 1)},${H - PAD} L${xOf(0)},${H - PAD} Z`;
    defs = (
      <linearGradient id={`${gid}area`} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stopColor={ACCENT} stopOpacity=".30" />
        <stop offset="1" stopColor={ACCENT} stopOpacity="0" />
      </linearGradient>
    );
    series = (
      <>
        <path d={area} fill={`url(#${gid}area)`} />
        <path d={line} fill="none" stroke={ACCENT} strokeWidth="2" strokeLinejoin="round" strokeLinecap="round" />
      </>
    );
  } else {
    const bw = Math.max(1.5, slot - 0.8);
    defs = (
      <linearGradient id={gid} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stopColor="#9FF8EC" />
        <stop offset=".55" stopColor={ACCENT} />
        <stop offset="1" stopColor={ACCENT} stopOpacity=".28" />
      </linearGradient>
    );
    series = (
      <>
        {vals.map((v, i) => {
          const y = yOf(v);
          const bh = Math.max(2, H - PAD - y);
          // The newest bar pops in so streaming reads as motion without the
          // whole chart re-animating; earlier bars render statically.
          const cls = i === n - 1 ? 'sp-bar pop' : 'sp-bar live';
          return <path key={i} className={cls} d={barPath(xOf(i) - bw / 2, y, bw, bh)} fill={`url(#${gid})`} />;
        })}
      </>
    );
  }

  // Latest-point marker, shared by every style.
  const lx = xOf(n - 1);
  const ly = yOf(vals[n - 1]) - 2;

  const onMove = (e: MouseEvent<SVGSVGElement>) => {
    const svg = svgRef.current;
    if (!svg) return;
    const r = svg.getBoundingClientRect();
    // Map the pointer into viewBox space (accounts for padL + the horizontal
    // stretch from `preserveAspectRatio="none"`), then snap to the nearest slot.
    const xv = ((e.clientX - r.left) / r.width) * W;
    const i = Math.max(0, Math.min(n - 1, Math.round((xv - PAD_L - slot / 2) / slot)));
    setHover(i);
    // Keep the tip inside the card even at narrow widths.
    setTipLeft(Math.max(0, Math.min((xOf(i) / W) * r.width + 10, r.width - 150)));
  };

  return (
    <div className="chart-wrap">
      <svg
        ref={svgRef}
        width="100%"
        viewBox={`0 0 ${W} ${H}`}
        preserveAspectRatio="none"
        style={{ height: H, display: 'block' }}
        onMouseMove={onMove}
        onMouseLeave={() => setHover(null)}
      >
        <defs>{defs}</defs>
        {grid.map(g => (
          <line key={g.v} x1={PAD_L} y1={g.y} x2={W - PAD} y2={g.y} stroke="rgba(255,255,255,.05)" strokeWidth="1" />
        ))}
        <line x1={PAD_L} y1={H - PAD} x2={W - PAD} y2={H - PAD} stroke="rgba(255,255,255,.14)" strokeWidth="1" />
        {series}
        <circle cx={lx} cy={ly} r="6" fill={ACCENT} opacity=".2" />
        <circle cx={lx} cy={ly} r="2.6" fill={ACCENT} />
        {h !== null && (
          <g>
            <line
              x1={xOf(h)}
              y1={PAD}
              x2={xOf(h)}
              y2={H - PAD}
              stroke={ACCENT}
              strokeWidth="1"
              strokeDasharray="3 3"
              opacity=".6"
            />
            <circle cx={xOf(h)} cy={yOf(vals[h])} r="4" fill={ACCENT} stroke="#0A0712" strokeWidth="2" />
          </g>
        )}
      </svg>
      <div
        className="chart-tip"
        style={{ display: h === null ? 'none' : 'block', left: tipLeft, top: 6 }}
      >
        {h === null ? '' : `t ${(h * 0.1).toFixed(1)}s · ${vals[h].toFixed(2)} ms`}
      </div>
      <div className="axis-y" style={{ height: H }}>
        {grid.map(g => (
          <span key={g.v} style={{ top: `${((g.y / H) * 100).toFixed(2)}%` }}>
            {g.v}
          </span>
        ))}
      </div>
      <div className="axis-x">
        {xTicks.map((t, i) => (
          <span key={i} style={{ left: `${t.left.toFixed(2)}%` }}>
            {t.label}
          </span>
        ))}
      </div>
    </div>
  );
});