/**
 * The stat tiles: CPU (proc / sys), VRAM, RAM and GPU (the hero above has the
 * frame rate) — each with its sparkline series and hover tip. Split out of
 * `Dashboard.tsx`; the tab file owns the series derivations, the card owns
 * the grid layout. Pure presentational.
 */
import type { ReactElement } from 'react';
import type { Snapshot } from '../../lib/api';
import type { SparkMode } from '../../state';
import type { TickClass } from '../../lib/bottleneck';
import { StatTile } from '../../components/StatTile';
import { BottleneckBadge } from '../../components/BottleneckBadge';
import { mbToGb } from '../../lib/format';
import {
  CPU_TIP,
  VRAM_TIP,
  VRAM_UNAVAILABLE_TIP,
  RAM_TIP,
  GPU_TIP,
  GPU_UNAVAILABLE_TIP,
} from './meta';

/** 90% of budget: the point a VRAM tile should start calling out "getting
 *  close" rather than staying silent until it's already over. */
const VRAM_WARN_FRACTION = 0.9;
/** 98%: effectively at budget — the same severity split `HitchTimeline`'s
 *  warn/bad thresholds use (a lower and a higher multiplier of a baseline),
 *  applied here to usage-over-budget instead of frame-time-over-median. */
const VRAM_BAD_FRACTION = 0.98;

export function StatTiles({
  latest,
  cpuSeries,
  vramSeries,
  ramSeries,
  gpuUtilSeries,
  sparkMode,
  bottleneckVerdict = 'Unknown',
}: {
  /** The latest live snapshot, or null before the first batch. */
  latest: Snapshot | null;
  cpuSeries: number[];
  vramSeries: number[];
  ramSeries: number[];
  /** NVIDIA-only; `null` readings already filtered out (see Dashboard.tsx). */
  gpuUtilSeries: number[];
  sparkMode: SparkMode;
  /** The live, spike-resistant bottleneck verdict (see `lib/bottleneck.ts`),
   *  shown as a small badge next to the GPU tile. */
  bottleneckVerdict?: TickClass;
}): ReactElement {
  return (
    <div className="statgrid">
      <StatTile
        label="CPU (game / whole PC)"
        value={
          latest === null
            ? '—'
            : `${latest.cpu_process_percent.toFixed(0)}% / ${latest.cpu_system_percent.toFixed(0)}%`
        }
        data={cpuSeries}
        mode={sparkMode}
        title={CPU_TIP}
      />
      <StatTile
        label="VRAM"
        value={
          latest === null
            ? '—'
            : latest.vram_valid
              ? `${mbToGb(latest.vram_used_mb).toFixed(1)} / ${mbToGb(latest.vram_budget_mb).toFixed(1)}`
              : 'n/a'
        }
        unit={latest !== null && latest.vram_valid ? 'GB' : undefined}
        data={vramSeries}
        mode={sparkMode}
        title={latest !== null && !latest.vram_valid ? VRAM_UNAVAILABLE_TIP : VRAM_TIP}
        valueTone={
          latest !== null && latest.vram_valid && latest.vram_budget_mb > 0
            ? latest.vram_used_mb / latest.vram_budget_mb >= VRAM_BAD_FRACTION
              ? 'bad'
              : latest.vram_used_mb / latest.vram_budget_mb >= VRAM_WARN_FRACTION
                ? 'warn'
                : 'normal'
            : 'normal'
        }
      />
      <StatTile
        label="RAM"
        value={latest === null ? '—' : mbToGb(latest.ram_system_used_mb).toFixed(1)}
        unit="GB"
        data={ramSeries}
        mode={sparkMode}
        title={RAM_TIP}
      />
      <StatTile
        label="GPU"
        badge={<BottleneckBadge verdict={bottleneckVerdict} />}
        value={
          latest === null
            ? '—'
            : latest.gpu.util_percent === null
              ? 'n/a'
              : Math.round(latest.gpu.util_percent).toString()
        }
        unit={latest !== null && latest.gpu.util_percent !== null ? '%' : undefined}
        data={gpuUtilSeries.length > 0 ? gpuUtilSeries : undefined}
        mode={sparkMode}
        title={latest !== null && latest.gpu.util_percent === null ? GPU_UNAVAILABLE_TIP : GPU_TIP}
      />
    </div>
  );
}