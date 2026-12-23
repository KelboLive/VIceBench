/**
 * The live CPU/GPU-bound badge, shown next to the GPU stat tile — see
 * `lib/bottleneck.ts` for the classification + spike-resistant hysteresis
 * this just renders the result of.
 */
import type { ReactElement } from 'react';
import type { TickClass } from '../lib/bottleneck';

const LABELS: Record<TickClass, string> = {
  GpuBound: 'GPU-bound',
  CpuBound: 'CPU-bound',
  Balanced: 'Balanced',
  Unknown: '—',
};

/** Pill color per verdict — reusing the shared `.pill` variants rather than
 *  inventing new colors for this one badge. */
const PILL_CLASS: Record<TickClass, string> = {
  GpuBound: 'pill accent',
  CpuBound: 'pill warn',
  Balanced: 'pill good',
  Unknown: 'pill',
};

export function BottleneckBadge({ verdict }: { verdict: TickClass }): ReactElement {
  return (
    <span
      className={PILL_CLASS[verdict]}
      title="Which side of the hardware this run is leaning on, judged over the last few seconds of GPU utilization and process CPU usage. Needs real NVIDIA GPU telemetry — shows '—' without it."
    >
      {LABELS[verdict]}
    </span>
  );
}
