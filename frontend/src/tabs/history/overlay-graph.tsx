/**
 * The "Overlay graph" Compare view: 2-4 historical runs' frame-time series
 * plotted on one chart, each in its own color, so you can see curve shape —
 * not just the summary numbers `compare-card.tsx`'s table already shows.
 *
 * Sibling to `FrameGraph` rather than a generalization of it: FrameGraph is
 * built (and memoized) around ONE live/streaming series with a crosshair and
 * crisp bar/dot/flow spark styles; an overlay of several historical runs only
 * ever needs a single plain line per series, so it borrows FrameGraph's
 * geometry constants and `downsample` (frame-graph.ts) rather than its
 * rendering machinery, matching how `low-pct-chart.tsx` already does a
 * plain-SVG multi-line chart alongside FrameGraph.
 *
 * X-axis alignment: elapsed time from each run's own start (`Snapshot.t_ms`),
 * not % of run duration. Runs being compared are normally the same scene
 * replayed with the same fixed-length recording, so two runs of equal length
 * should line up tick-for-tick; normalizing to % would instead stretch a run
 * that happened to end a few samples early to the same width as the rest,
 * smearing exactly the per-instant comparison this view exists for. A run
 * that's genuinely shorter just stops earlier on the shared axis — which is
 * itself useful information (a crash, an early abort) that %-normalizing
 * would erase.
 */
import type { ReactElement } from 'react';
import type { Snapshot } from '../../lib/api';
import { EmptyNote, CompareIcon } from '../../components/EmptyNote';
import { downsample, type GraphPoint } from '../../lib/frame-graph';

const W = 1120;
const H = 200;
const PAD = 10;
const PAD_L = 34;
const MAX_POINTS = 500;

/** One run's series for the overlay — `samples: null` while still loading,
 *  `[]` when the run has none saved (contaminated import, old recording). */
export interface OverlaySeries {
  id: string;
  label: string;
  color: string;
  samples: Snapshot[] | null;
}

function gridValues(lo: number, hi: number, step: number): number[] {
  const out: number[] = [];
  for (let v = lo + step; v < hi; v += step) out.push(v);
  return out;
}

/** `12.4s` under a minute, `m:ss` past it — same shape as low-pct-chart's
 *  `formatT`, kept local since it's a 6-line pure function, not shared state. */
function formatT(ms: number): string {
  const totalS = Math.round(ms / 1000);
  if (totalS < 60) return `${totalS}s`;
  const m = Math.floor(totalS / 60);
  const s = totalS % 60;
  return `${m}:${String(s).padStart(2, '0')}`;
}

export function OverlayGraph({ series }: { series: OverlaySeries[] }): ReactElement {
  const ready = series.filter((s): s is OverlaySeries & { samples: Snapshot[] } => s.samples !== null && s.samples.length > 0);

  if (series.every(s => s.samples !== null) && ready.length === 0) {
    return (
      <EmptyNote icon={<CompareIcon />}>
        None of the selected runs have per-frame samples saved to overlay.
      </EmptyNote>
    );
  }

  // Per-series downsampled points, keeping each point's ORIGINAL sample index
  // so elapsed time comes from that run's own `t_ms`, not a shared cadence —
  // runs can be captured at slightly different sample rates.
  const plotted = ready.map(s => {
    const vals = s.samples.map(x => x.frame_ms);
    const { pts } = downsample(vals, MAX_POINTS);
    return { ...s, pts, tOf: (idx: number) => s.samples[idx].t_ms };
  });

  let minV = Infinity;
  let maxV = -Infinity;
  let maxT = 0;
  for (const s of plotted) {
    for (const p of s.pts) {
      if (p.v < minV) minV = p.v;
      if (p.v > maxV) maxV = p.v;
    }
    const lastT = s.tOf(s.pts[s.pts.length - 1]?.idx ?? 0);
    if (lastT > maxT) maxT = lastT;
  }
  if (!Number.isFinite(minV)) {
    minV = 0;
    maxV = 1;
  }
  const lo = Math.floor((minV * 0.9) / 2) * 2;
  const hi = Math.ceil((maxV * 1.1) / 2) * 2;
  const step = hi - lo > 12 ? 4 : 2;
  const gridV = gridValues(lo, hi, step);

  const xOf = (tMs: number) => PAD_L + (tMs / (maxT || 1)) * (W - PAD_L - PAD);
  const yOf = (v: number) => H - PAD - ((v - lo) / (hi - lo || 1)) * (H - 2 * PAD);

  const lineOf = (pts: GraphPoint[], tOf: (idx: number) => number) =>
    pts.map((p, i) => `${i ? 'L' : 'M'}${xOf(tOf(p.idx)).toFixed(1)},${yOf(p.v).toFixed(1)}`).join(' ');

  const xTicks = [0, 1 / 3, 2 / 3, 1].map(fr => ({
    left: fr * 100,
    label: formatT(fr * maxT),
  }));

  return (
    <>
      <div className="chart-wrap">
        <svg width="100%" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" style={{ height: H, display: 'block' }}>
          {gridV.map(v => (
            <line key={v} x1={PAD_L} y1={yOf(v)} x2={W - PAD} y2={yOf(v)} stroke="rgba(255,255,255,.05)" strokeWidth="1" />
          ))}
          <line x1={PAD_L} y1={H - PAD} x2={W - PAD} y2={H - PAD} stroke="rgba(255,255,255,.14)" strokeWidth="1" />
          {plotted.map(s => (
            <path
              key={s.id}
              d={lineOf(s.pts, s.tOf)}
              fill="none"
              style={{ stroke: s.color }}
              strokeWidth="2"
              strokeLinejoin="round"
              strokeLinecap="round"
            />
          ))}
        </svg>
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
      <div className="legend">
        {series.map(s => (
          <span key={s.id}>
            <span className="sw" style={{ background: s.color }} />
            {s.label}
            {s.samples === null && ' (loading…)'}
            {s.samples !== null && s.samples.length === 0 && ' (no samples)'}
          </span>
        ))}
      </div>
    </>
  );
}
