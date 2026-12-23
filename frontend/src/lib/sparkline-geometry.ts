/**
 * Geometry shared by `Sparkline` (the live dashboard tiles) and
 * `ReportFrameChart` (the interactive frame-time chart embedded in exported
 * reports — see `report-export.ts`). Pulled out of `Sparkline.tsx` so both
 * consumers compute the exact same point positions from the exact same
 * formulas: the report chart's injected export-time JS re-implements
 * `toPoints`'s math in plain JS to invert a hover's mouse position back into
 * a sample index, and it must never drift from what React actually drew.
 */

/** Inner padding used by every mode (mockup: `pad = 3`). */
export const PAD = 3;

export interface Point {
  x: number;
  y: number;
}

/** Min/max of `data` via a loop — never `Math.min(...data)`/`Math.max(...data)`:
 * spreading a large array as call arguments can blow the engine's
 * argument-count limit / stack (same hazard `FrameGraph` avoids). */
export function minMax(data: number[]): [number, number] {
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
export function toPoints(data: number[], width: number, height: number): Point[] {
  const [lo, hi] = minMax(data);
  const sx = (width - 2 * PAD) / Math.max(1, data.length - 1);
  const sy = (height - 2 * PAD) / (hi - lo || 1);
  return data.map((v, i) => ({
    x: PAD + i * sx,
    y: height - PAD - (v - lo) * sy,
  }));
}

/** Mockup `linePath()`: M/L polyline through the points. */
export function linePath(pts: Point[]): string {
  return pts
    .map((p, i) => `${i === 0 ? 'M' : 'L'}${p.x.toFixed(1)},${p.y.toFixed(1)}`)
    .join(' ');
}

/** Mockup `areaPath()`: the line closed down to the baseline. */
export function areaPath(pts: Point[], width: number, height: number): string {
  return `${linePath(pts)} L${(width - PAD).toFixed(1)},${height - PAD} L${PAD},${height - PAD} Z`;
}

/** Mockup `barPath()`: rounded-top, square-bottom bar. */
export function barPath(x: number, y: number, bw: number, bh: number): string {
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
