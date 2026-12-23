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
 *
 * Long runs (History renders the ENTIRE run — tens of thousands of samples)
 * are downsampled to ≤ MAX_POINTS via min/max bucketing, so spikes and valleys
 * both survive while the DOM stays bounded. The series subtree is memoized on
 * `[pts, mode, geometry]`, so a hover only re-renders the crosshair + tip —
 * never the thousands of sample nodes.
 */
import { memo, useId, useMemo, useRef, useState, type MouseEvent, type ReactElement } from 'react';
import type { Snapshot } from '../lib/api';
import type { SparkMode } from '../state';
import { CompareIcon, EmptyNote } from './EmptyNote';
import { downsample, type GraphPoint } from '../lib/frame-graph';

/** Fixed drawing surface — stretched to the container width, never clipped. */
const W = 1120;
const H = 200;
const PAD = 10;
const PAD_L = 34;
/** Cap on rendered points. The drawing surface is ~1,076 units wide, so past
 * ~1,000 points the extra detail is invisible — and every one of them is a DOM
 * node that hovers and live batches would have to touch. */
const MAX_POINTS = 1000;

/** Round-ms gridline values between the snapped y-range bounds. */
function gridValues(lo: number, hi: number, step: number): number[] {
  const out: number[] = [];
  for (let v = (Math.floor(lo / step) + 1) * step; v < hi; v += step) out.push(v);
  return out;
}

/** Gridline spacing that keeps the axis to about six labels at any range. */
function gridStep(range: number): number {
  return [2, 5, 10, 20, 50, 100, 200, 500].find(s => range / s <= 6) ?? 1000;
}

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

/**
 * The memoized series subtree: gradient defs, gridlines, the sample series in
 * the chosen style, and the latest-point marker. Everything here depends only
 * on the data + geometry — never on hover — so a pointer move across the chart
 * bails out of this subtree entirely instead of re-rendering thousands of
 * nodes at ~60 Hz.
 */
const SeriesLayer = memo(function SeriesLayer(props: {
  pts: GraphPoint[];
  mode: SparkMode;
  gid: string;
  /** Original sample count — the x window and slot width derive from it. */
  n: number;
  slot: number;
  lo: number;
  hi: number;
  /** Samples per bucket (1 when no downsampling). */
  bucketSize: number;
  /** The true newest sample's value — the latest-point marker anchors there. */
  lastV: number;
}): ReactElement {
  const { pts, mode, gid, n, slot, lo, hi, bucketSize, lastV } = props;
  const sy = (H - 2 * PAD) / (hi - lo || 1);
  const yOf = (v: number) => H - PAD - (v - lo) * sy;
  const xOf = (idx: number) => PAD_L + idx * slot + slot / 2;
  const step = gridStep(hi - lo);
  const gridV = gridValues(lo, hi, step);

  // The frame-time series in the chosen style.
  let defs: ReactElement | null = null;
  let series: ReactElement;
  if (mode === 'dots') {
    const line = pts.map((p, i) => `${i ? 'L' : 'M'}${xOf(p.idx)},${yOf(p.v)}`).join(' ');
    series = (
      <>
        <path d={line} fill="none" style={{ stroke: 'var(--accent)' }} strokeWidth="1" opacity=".20" />
        {pts.map((p, i) => {
          const t = (p.v - lo) / (hi - lo || 1);
          return (
            <circle
              key={i}
              cx={xOf(p.idx)}
              cy={yOf(p.v)}
              r={1.2 + t * 2.4}
              style={{ fill: 'var(--accent)' }}
              opacity={0.3 + 0.65 * t}
            />
          );
        })}
      </>
    );
  } else if (mode === 'flow') {
    const line = pts.map((p, i) => `${i ? 'L' : 'M'}${xOf(p.idx)},${yOf(p.v)}`).join(' ');
    const area = `${line} L${xOf(pts[pts.length - 1].idx)},${H - PAD} L${xOf(pts[0].idx)},${H - PAD} Z`;
    defs = (
      <linearGradient id={`${gid}area`} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" style={{ stopColor: 'var(--accent)' }} stopOpacity=".30" />
        <stop offset="1" style={{ stopColor: 'var(--accent)' }} stopOpacity="0" />
      </linearGradient>
    );
    series = (
      <>
        <path d={area} fill={`url(#${gid}area)`} />
        <path d={line} fill="none" style={{ stroke: 'var(--accent)' }} strokeWidth="2" strokeLinejoin="round" strokeLinecap="round" />
      </>
    );
  } else {
    // A bar covers the samples its point represents: bucketSize = 1 without
    // downsampling (the original per-sample bar), wider when buckets span
    // several samples so the downsampled chart doesn't read as sparse stubs.
    const bw = Math.max(1.5, slot * bucketSize - 0.8);
    defs = (
      <linearGradient id={gid} x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" style={{ stopColor: 'var(--accent-hi)' }} />
        <stop offset=".55" style={{ stopColor: 'var(--accent)' }} />
        <stop offset="1" style={{ stopColor: 'var(--accent)' }} stopOpacity=".28" />
      </linearGradient>
    );
    series = (
      <>
        {pts.map((p, i) => {
          const y = yOf(p.v);
          const bh = Math.max(2, H - PAD - y);
          // The newest bar pops in so streaming reads as motion without the
          // whole chart re-animating; earlier bars render statically.
          const cls = i === pts.length - 1 ? 'sp-bar pop' : 'sp-bar live';
          return <path key={i} className={cls} d={barPath(xOf(p.idx) - bw / 2, y, bw, bh)} fill={`url(#${gid})`} />;
        })}
      </>
    );
  }

  // Latest-point marker at the true newest sample, shared by every style.
  const lx = xOf(n - 1);
  const ly = yOf(lastV) - 2;

  return (
    <>
      <defs>{defs}</defs>
      {gridV.map(v => (
        <line key={v} x1={PAD_L} y1={yOf(v)} x2={W - PAD} y2={yOf(v)} stroke="rgba(255,255,255,.05)" strokeWidth="1" />
      ))}
      <line x1={PAD_L} y1={H - PAD} x2={W - PAD} y2={H - PAD} stroke="rgba(255,255,255,.14)" strokeWidth="1" />
      {series}
      <circle cx={lx} cy={ly} r="6" style={{ fill: 'var(--accent)' }} opacity=".2" />
      <circle cx={lx} cy={ly} r="2.6" style={{ fill: 'var(--accent)' }} />
    </>
  );
});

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

  // Memoized so the point list keeps its identity across hover re-renders —
  // that's what lets the memoized SeriesLayer bail out when only the pointer
  // moved. `vals` feeds the hover tip and the latest marker, which read the
  // TRUE sample at the pointer, not the bucketed render point.
  const vals = useMemo(() => samples.map(s => s.frame_ms), [samples]);
  const { pts, bucketSize } = useMemo(() => downsample(vals, MAX_POINTS), [vals]);

  if (samples.length === 0) {
    return (
      <EmptyNote icon={<CompareIcon />}>
        No frame samples yet — start a benchmark to draw the frame-time graph.
      </EmptyNote>
    );
  }

  const n = vals.length;
  // `hover` indexes the current buffer, but the buffer can shrink under the
  // pointer (a run restart clears it, then refills it smaller) while the pointer
  // rests over the chart — `hover` would then point past the end and
  // `vals[hover]` would be `undefined`, throwing inside render. Derive a safe
  // index so the crosshair/tip always read a defined sample.
  const h = hover === null ? null : Math.min(hover, n - 1);
  // Snap the y-range to 2 ms steps so the chart doesn't rescale (and jump) on
  // every tick; gridlines then sit on round ms values. Min/max over the render
  // points equals the true extremes (bucketing preserves both), and the loop
  // stays bounded by MAX_POINTS — never `Math.min(...vals)`/`Math.max(...vals)`,
  // which would blow the argument-count limit on a long run.
  let minV = pts[0].v;
  let maxV = pts[0].v;
  for (let i = 1; i < pts.length; i++) {
    const v = pts[i].v;
    if (v < minV) minV = v;
    if (v > maxV) maxV = v;
  }
  const lo = Math.floor((minV * 0.9) / 2) * 2;
  const hi = Math.ceil((maxV * 1.1) / 2) * 2;
  const slot = (W - PAD_L - PAD) / n;
  const sy = (H - 2 * PAD) / (hi - lo || 1);
  const yOf = (v: number) => H - PAD - (v - lo) * sy;
  const xOf = (idx: number) => PAD_L + idx * slot + slot / 2;
  const step = gridStep(hi - lo);

  // Y tick labels (HTML overlay, positioned by %) — the SVG gridlines render
  // inside the memoized SeriesLayer from the same snapped bounds.
  const gridV = gridValues(lo, hi, step);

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
        <SeriesLayer
          pts={pts}
          mode={mode}
          gid={gid}
          n={n}
          slot={slot}
          lo={lo}
          hi={hi}
          bucketSize={bucketSize}
          lastV={vals[n - 1]}
        />
        {h !== null && (
          <g>
            <line
              x1={xOf(h)}
              y1={PAD}
              x2={xOf(h)}
              y2={H - PAD}
              style={{ stroke: 'var(--accent)' }}
              strokeWidth="1"
              strokeDasharray="3 3"
              opacity=".6"
            />
            <circle cx={xOf(h)} cy={yOf(vals[h])} r="4" style={{ fill: 'var(--accent)', stroke: 'var(--bg)' }} strokeWidth="2" />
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
        {gridV.map(v => (
          <span key={v} style={{ top: `${((yOf(v) / H) * 100).toFixed(2)}%` }}>
            {v}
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