/**
 * The distribution view for a run's detail panel: a ~40-bin histogram of the
 * run's frame times as simple inline-styled vertical bars inside `.chart-wrap`
 * (no new CSS classes), with the mockup's legend underneath. Split out of
 * `History.tsx`.
 */
import type { ReactElement } from 'react';
import type { RunDetail } from '../../lib/api';
import { Tooltip } from '../../components/Tooltip';

/** Histogram bins for the distribution view (mockup uses 28; spec asks ~40). */
const HIST_BINS = 40;

export function FrameHistogram({ samples }: { samples: RunDetail['samples'] }): ReactElement {
  let min = Infinity;
  let max = -Infinity;
  for (const s of samples) {
    if (s.frame_ms < min) min = s.frame_ms;
    if (s.frame_ms > max) max = s.frame_ms;
  }
  const span = Math.max(0.5, max - min);
  const counts = new Array<number>(HIST_BINS).fill(0);
  for (const s of samples) {
    const idx = Math.min(HIST_BINS - 1, Math.floor(((s.frame_ms - min) / span) * HIST_BINS));
    counts[idx] += 1;
  }
  const maxCount = Math.max(...counts);

  return (
    <>
      <div className="chart-wrap">
        <div
          style={{
            display: 'flex',
            alignItems: 'flex-end',
            gap: 2,
            height: 160,
            padding: '0 2px',
            borderBottom: '1px solid rgba(255, 255, 255, 0.14)',
          }}
        >
          {counts.map((c, i) => {
            const lo = min + (i * span) / HIST_BINS;
            const hi = min + ((i + 1) * span) / HIST_BINS;
            return (
              <Tooltip key={i} content={`${lo.toFixed(1)}–${hi.toFixed(1)} ms · ${c} frames`}>
                <div
                  style={{
                    flex: 1,
                    minWidth: 2,
                    height: `${Math.max(2, (c / maxCount) * 100)}%`,
                    background:
                      'linear-gradient(180deg, var(--accent-hi) 0%, var(--accent) 55%, color-mix(in srgb, var(--accent) 28%, transparent) 100%)',
                    borderRadius: '3px 3px 0 0',
                  }}
                />
              </Tooltip>
            );
          })}
        </div>
      </div>
      <div className="legend">
        <span>
          <span className="sw" style={{ background: 'var(--accent)' }} />
          Frame time distribution ({HIST_BINS} bins)
        </span>
        <span>tight hump = smooth · long tail = stutter</span>
      </div>
    </>
  );
}