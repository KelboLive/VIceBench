/**
 * The pure downsampling math for the frame-time graph (FrameGraph.tsx). Lives
 * here, not in the component file, so the component file exports only the
 * component (react-refresh/only-export-components) and the math is unit-testable
 * without mounting React.
 */

/** A rendered point: the value plus its ORIGINAL sample index, so downsampling
 * keeps the x-axis in real time and the hover tip reads the true sample. */
export interface GraphPoint {
  v: number;
  idx: number;
}

/** Min/max bucketing downsample: each bucket contributes its min AND max (in
 * time order), so spikes and valleys both survive — a frame-time graph lives on
 * its extremes. Also returns the bucket size (samples per bucket) so the bars
 * mode can widen a bar to cover the samples it represents. */
export function downsample(vals: number[], maxPoints: number): { pts: GraphPoint[]; bucketSize: number } {
  const n = vals.length;
  if (n <= maxPoints) {
    const pts: GraphPoint[] = new Array(n);
    for (let i = 0; i < n; i++) pts[i] = { v: vals[i], idx: i };
    return { pts, bucketSize: 1 };
  }
  // Two points (min + max) per bucket keeps the output at ≤ maxPoints.
  const buckets = maxPoints >> 1;
  const size = n / buckets;
  const pts: GraphPoint[] = [];
  for (let b = 0; b < buckets; b++) {
    const start = Math.floor(b * size);
    // The last bucket must reach the final sample (floating-point floor could
    // otherwise stop one short of n).
    const end = b === buckets - 1 ? n : Math.floor((b + 1) * size);
    let loI = start;
    let hiI = start;
    for (let i = start + 1; i < end; i++) {
      if (vals[i] < vals[loI]) loI = i;
      if (vals[i] > vals[hiI]) hiI = i;
    }
    // Emit in time order so the line keeps its local shape within the bucket.
    if (loI <= hiI) pts.push({ v: vals[loI], idx: loI }, { v: vals[hiI], idx: hiI });
    else pts.push({ v: vals[hiI], idx: hiI }, { v: vals[loI], idx: loI });
  }
  return { pts, bucketSize: size };
}