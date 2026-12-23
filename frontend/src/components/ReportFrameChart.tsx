import { useId, useMemo, useState, type MouseEvent, type ReactElement } from 'react';
import type { SparkMode } from '../state';
import { PAD, minMax, toPoints, linePath, areaPath, barPath, type Point } from '../lib/sparkline-geometry';

const MODES: { id: SparkMode; label: string }[] = [
  { id: 'flow', label: 'Flow' },
  { id: 'bars', label: 'Bars' },
  { id: 'dots', label: 'Dots' },
];

/**
 * The frame-time chart on `ReportCard` — unlike the dashboard's `Sparkline`
 * (aria-hidden, one fixed mode, no pointer handling), this one carries its
 * own Flow/Bars/Dots toggle (styled like `SparkToggle`) and a hover tooltip,
 * and renders all three view modes at once (inactive ones `display:none`)
 * rather than swapping DOM on toggle.
 *
 * That "always rendered" shape, plus the embedded `<script
 * type="application/json">` block of the raw values + the exact scale
 * (`pad`/`lo`/`hi`) used to place them, is what lets `report-export.ts`'s
 * injected vanilla-JS snippet keep the toggle and hover working in a
 * standalone exported HTML file with no React runtime: it toggles
 * `display` on the pre-rendered `<svg>`s instead of re-rendering one, and
 * inverts a mouse position into a sample index with the identical
 * `pad`/`lo`/`hi` formula `toPoints` used to draw them, so it can never
 * read a different point than what's on screen. If that script doesn't run
 * (JS disabled, or it throws), the Flow view's static SVG is still exactly
 * what's frozen into the page — readable, just not interactive.
 */
export function ReportFrameChart({
  data,
  width = 372,
  height = 64,
}: {
  data: number[];
  width?: number;
  height?: number;
}): ReactElement {
  const uid = useId().replace(/[^a-zA-Z0-9]/g, '');
  const [mode, setMode] = useState<SparkMode>('flow');
  const [hover, setHover] = useState<number | null>(null);

  const n = data.length;
  const [lo, hi] = useMemo(() => (n > 0 ? minMax(data) : [0, 1]), [data, n]);
  const pts = useMemo(() => (n > 0 ? toPoints(data, width, height) : []), [data, n, width, height]);
  const sx = (width - 2 * PAD) / Math.max(1, n - 1);

  const chartData = useMemo(
    () => JSON.stringify({ values: data, width, height, pad: PAD, lo, hi }),
    [data, width, height, lo, hi],
  );

  if (n === 0) {
    return <svg width={width} height={height} aria-hidden />;
  }

  const onMove = (e: MouseEvent<SVGSVGElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    const xv = ((e.clientX - r.left) / r.width) * width;
    const i = Math.max(0, Math.min(n - 1, Math.round((xv - PAD) / sx)));
    setHover(i);
  };

  const hoverPt = hover === null ? null : pts[hover];

  return (
    <div className="chart-wrap report-frame-chart" data-report-chart="1">
      <div className="sparktoggle rfc-toggle">
        {MODES.map(m => (
          <button
            key={m.id}
            type="button"
            className={mode === m.id ? 'on' : ''}
            aria-pressed={mode === m.id}
            data-rfc-mode={m.id}
            onClick={() => setMode(m.id)}
          >
            {m.label}
          </button>
        ))}
      </div>
      {MODES.map(m => (
        <svg
          key={m.id}
          width={width}
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          style={{ display: mode === m.id ? 'block' : 'none' }}
          data-rfc-svg={m.id}
          onMouseMove={onMove}
          onMouseLeave={() => setHover(null)}
        >
          {renderMode(m.id, pts, data, lo, hi, width, height, uid)}
          <g
            className="rfc-cursor"
            data-rfc-cursor={m.id}
            style={{ display: mode === m.id && hoverPt ? 'block' : 'none' }}
          >
            <line
              data-rfc-cursor-line
              x1={hoverPt?.x ?? 0}
              y1={0}
              x2={hoverPt?.x ?? 0}
              y2={height}
              style={{ stroke: 'var(--accent)' }}
              strokeWidth={1}
              strokeDasharray="3 3"
              opacity={0.6}
            />
            <circle
              data-rfc-cursor-dot
              cx={hoverPt?.x ?? 0}
              cy={hoverPt?.y ?? 0}
              r={3.2}
              style={{ fill: 'var(--accent)', stroke: 'var(--bg)' }}
              strokeWidth={1.5}
            />
          </g>
        </svg>
      ))}
      <div
        className="chart-tip rfc-tip"
        style={{ display: hoverPt ? 'block' : 'none', left: (hoverPt?.x ?? 0) + 8, top: 2 }}
      >
        {hover !== null ? `#${hover} \u00b7 ${data[hover].toFixed(2)} ms` : ''}
      </div>
      <script type="application/json" className="rfc-data" dangerouslySetInnerHTML={{ __html: chartData }} />
    </div>
  );
}

/** The static markup for one view mode — ports `Sparkline`'s three render
 *  branches, minus the live-streaming "pop the newest bar in" animation
 *  (there's no live data here: a report chart renders one finished run). */
function renderMode(
  modeId: SparkMode,
  pts: Point[],
  data: number[],
  lo: number,
  hi: number,
  width: number,
  height: number,
  uid: string,
): ReactElement {
  const n = data.length;

  if (modeId === 'bars') {
    const slot = (width - 2 * PAD) / n;
    const bw = Math.max(2.2, slot - 1.1);
    const baseline = height - PAD;
    const barTop = (y: number) => Math.min(y, baseline - 2);
    const gid = `rfcbar${uid}`;
    return (
      <>
        <defs>
          <linearGradient id={gid} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" style={{ stopColor: 'var(--accent-hi)' }} />
            <stop offset="0.55" style={{ stopColor: 'var(--accent)' }} />
            <stop offset="1" style={{ stopColor: 'var(--accent)' }} stopOpacity={0.3} />
          </linearGradient>
        </defs>
        <line x1={PAD} y1={baseline} x2={width - PAD} y2={baseline} stroke="rgba(255,255,255,0.14)" strokeWidth={1} />
        {pts.map((p, i) => {
          const top = barTop(p.y);
          const d = barPath(PAD + i * slot + slot / 2 - bw / 2, top, bw, baseline - top);
          return <path key={i} className="sp-bar" style={{ animationDelay: `${i * 10}ms` }} d={d} fill={`url(#${gid})`} />;
        })}
      </>
    );
  }

  if (modeId === 'dots') {
    const range = hi - lo || 1;
    return (
      <>
        <path d={linePath(pts)} fill="none" style={{ stroke: 'var(--accent)' }} strokeWidth={1} opacity={0.22} />
        {pts.map((p, i) => {
          const t = (data[i] - lo) / range;
          return <circle key={i} cx={p.x} cy={p.y} r={1.1 + t * 2.3} style={{ fill: 'var(--accent)' }} opacity={0.3 + 0.7 * t} />;
        })}
      </>
    );
  }

  // flow
  const head = pts[n - 1];
  const gid = `rfcflow${uid}`;
  return (
    <>
      <defs>
        <linearGradient id={gid} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" style={{ stopColor: 'var(--accent)' }} stopOpacity={0.35} />
          <stop offset="1" style={{ stopColor: 'var(--accent)' }} stopOpacity={0} />
        </linearGradient>
      </defs>
      <path d={areaPath(pts, width, height)} fill={`url(#${gid})`} />
      <path d={linePath(pts)} fill="none" style={{ stroke: 'var(--accent)' }} strokeWidth={1.5} opacity={0.35} strokeLinejoin="round" />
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
    </>
  );
}
