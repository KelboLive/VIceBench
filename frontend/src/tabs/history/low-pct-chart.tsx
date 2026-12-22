/**
 * The "Lows over time" view for a run's detail panel: 1%/0.1% low FPS per
 * bucket (`RunRecord.low_pct_history`, persisted by the backend's
 * `low_pct_over_time()` — each bucket's own low, not a cumulative-so-far
 * figure, so a rough patch shows up where it happened instead of being
 * diluted by the rest of the run), as two simple SVG line series inside
 * `.chart-wrap` with the mockup's legend underneath. Split out of
 * `History.tsx`, matching `FrameHistogram`'s plain-SVG, no-new-CSS approach
 * rather than `FrameGraph`'s full crosshair/downsampling machinery — a run's
 * bucket count is already small (one point per `LOW_PCT_BUCKET_MS`, so a
 * multi-minute run is at most a few dozen points), so none of that is needed.
 */
import type { ReactElement } from 'react';
import type { LowPctPoint } from '../../lib/api';
import { EmptyNote } from '../../components/EmptyNote';

const W = 1120;
const H = 200;
const PAD = 10;
const PAD_L = 34;

/** Round-step gridline values between the padded y-range bounds. */
function gridValues(lo: number, hi: number, step: number): number[] {
  const out: number[] = [];
  for (let v = Math.ceil(lo / step) * step; v < hi; v += step) out.push(v);
  return out;
}

/** `12.4s` under a minute, `1:02:30` past an hour, else `m:ss`. */
function formatT(ms: number): string {
  const totalS = Math.round(ms / 1000);
  if (totalS < 60) return `${totalS}s`;
  const h = Math.floor(totalS / 3600);
  const m = Math.floor((totalS % 3600) / 60);
  const s = totalS % 60;
  const mm = h > 0 ? String(m).padStart(2, '0') : String(m);
  const ss = String(s).padStart(2, '0');
  return h > 0 ? `${h}:${mm}:${ss}` : `${mm}:${ss}`;
}

export function LowPctHistoryChart({ history }: { history: LowPctPoint[] }): ReactElement {
  if (history.length === 0) {
    return (
      <EmptyNote>
        No low-percentile history for this run — it was recorded before this chart existed.
      </EmptyNote>
    );
  }

  let minV = Infinity;
  let maxV = -Infinity;
  for (const p of history) {
    if (p.low_0_1pct_fps < minV) minV = p.low_0_1pct_fps;
    if (p.low_1pct_fps < minV) minV = p.low_1pct_fps;
    if (p.low_1pct_fps > maxV) maxV = p.low_1pct_fps;
    if (p.low_0_1pct_fps > maxV) maxV = p.low_0_1pct_fps;
  }
  // Pad and snap to 5-fps steps so gridlines sit on round values, same spirit
  // as FrameGraph's 2ms snapping.
  const lo = Math.max(0, Math.floor((minV * 0.9) / 5) * 5);
  const hi = Math.max(lo + 5, Math.ceil((maxV * 1.1) / 5) * 5);
  const step = hi - lo > 40 ? 20 : hi - lo > 15 ? 10 : 5;
  const gridV = gridValues(lo, hi, step);

  const n = history.length;
  const lastT = history[n - 1].t_ms;
  const xOf = (i: number) => (n === 1 ? (W - PAD_L - PAD) / 2 + PAD_L : PAD_L + (i / (n - 1)) * (W - PAD_L - PAD));
  const yOf = (v: number) => H - PAD - ((v - lo) / (hi - lo || 1)) * (H - 2 * PAD);

  const lineOf = (pick: (p: LowPctPoint) => number) =>
    history.map((p, i) => `${i ? 'L' : 'M'}${xOf(i).toFixed(1)},${yOf(pick(p)).toFixed(1)}`).join(' ');

  const xTicks =
    n >= 2
      ? [0, 1 / 3, 2 / 3, 1].map(fr => {
          const idx = Math.round(fr * (n - 1));
          return { left: (xOf(idx) / W) * 100, label: formatT(history[idx].t_ms) };
        })
      : [{ left: 50, label: formatT(lastT) }];

  return (
    <>
      <div className="chart-wrap">
        <svg width="100%" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" style={{ height: H, display: 'block' }}>
          {gridV.map(v => (
            <line key={v} x1={PAD_L} y1={yOf(v)} x2={W - PAD} y2={yOf(v)} stroke="rgba(255,255,255,.05)" strokeWidth="1" />
          ))}
          <line x1={PAD_L} y1={H - PAD} x2={W - PAD} y2={H - PAD} stroke="rgba(255,255,255,.14)" strokeWidth="1" />
          <path d={lineOf(p => p.low_1pct_fps)} fill="none" style={{ stroke: 'var(--accent)' }} strokeWidth="2" strokeLinejoin="round" strokeLinecap="round" />
          <path d={lineOf(p => p.low_0_1pct_fps)} fill="none" style={{ stroke: 'var(--accent2)' }} strokeWidth="2" strokeLinejoin="round" strokeLinecap="round" />
          {history.map((p, i) => (
            <g key={i}>
              <circle cx={xOf(i)} cy={yOf(p.low_1pct_fps)} r="2.4" style={{ fill: 'var(--accent)' }}>
                <title>{`${formatT(p.t_ms)} · 1% low ${p.low_1pct_fps.toFixed(1)} fps`}</title>
              </circle>
              <circle cx={xOf(i)} cy={yOf(p.low_0_1pct_fps)} r="2.4" style={{ fill: 'var(--accent2)' }}>
                <title>{`${formatT(p.t_ms)} · 0.1% low ${p.low_0_1pct_fps.toFixed(1)} fps`}</title>
              </circle>
            </g>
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
        <span>
          <span className="sw" style={{ background: 'var(--accent)' }} />
          1% low
        </span>
        <span>
          <span className="sw" style={{ background: 'var(--accent2)' }} />
          0.1% low
        </span>
        <span>per {(history.length > 1 ? history[1].t_ms - history[0].t_ms : 5000) / 1000}s bucket · each bucket's own low, not cumulative</span>
      </div>
    </>
  );
}
