import { useLayoutEffect, useRef, useState } from 'react';
import type { ReactElement } from 'react';
import type { Hitch } from '../lib/api';
import { fmtClock } from '../lib/format';
import { EmptyNote } from './EmptyNote';

/**
 * The hitch timeline: one marker per detected stutter, positioned by `t_ms`
 * across the run's time span, toned by severity against the run's median
 * frame time (>1.5×mult×median → severe, >mult×median → minor), with the
 * single worst hitch emphasized. Mirrors `drawHitches()` from the mockup, but
 * the minor/severe split comes from real `frame_ms` vs `medianMs`, with the
 * severity bands driven by the configured `multiplier` (not hardcoded 2×/3×).
 *
 * Two edge-awareness additions over the mockup: a tag near the right edge
 * flips leftward (the last hitch always sits at 100% of the span), and when
 * hitches cluster tightly their always-visible labels are hidden so they never
 * overlap — the worst hitch's label always stays, and every hitch still shows
 * full detail on hover.
 */
/**
 * A stable identity for one hitch, used for the React `key` and for tracking
 * which hitch is hovered — NOT the array index. The rolling hitch buffer
 * (`lib/runBuffer.ts`) trims from the front once it hits its cap, which
 * shifts every later hitch's index down; an index-keyed `hovered` would then
 * silently point at a different hitch after a trim. `t_ms` alone isn't
 * guaranteed unique (two samples can in principle land in the same
 * millisecond), so pair it with `frame_ms` — together they identify a real
 * hitch for all practical purposes without depending on array position.
 */
function hitchKey(h: Hitch): string {
  return `${h.t_ms}:${h.frame_ms}`;
}

export function HitchTimeline({
  hitches,
  medianMs,
  multiplier,
}: {
  hitches: Hitch[];
  medianMs: number;
  multiplier: number;
}): ReactElement {
  const [hovered, setHovered] = useState<string | null>(null);
  const trackRef = useRef<HTMLDivElement>(null);
  const [hiddenTags, setHiddenTags] = useState<boolean[]>([]);

  // Run time span = max t_ms (guarded against 0 so positions stay finite).
  let spanMs = 0;
  for (const h of hitches) {
    if (h.t_ms > spanMs) spanMs = h.t_ms;
  }
  const span = spanMs > 0 ? spanMs : 1;
  const pct = (tMs: number) => (tMs / span) * 100;

  // Index of the single worst hitch (largest frame_ms; first wins ties).
  let worstIdx = 0;
  for (let i = 1; i < hitches.length; i++) {
    if (hitches[i].frame_ms > hitches[worstIdx].frame_ms) worstIdx = i;
  }

  // Collision avoidance: measure the track and hide any always-visible label
  // that would overlap the previously placed one. Hitches often cluster near
  // the run's end, where flipped labels collide; the worst hitch always stays.
  useLayoutEffect(() => {
    const el = trackRef.current;
    if (!el || hitches.length === 0) return;
    const trackW = el.clientWidth;
    const order = hitches
      .map((h, i) => ({ i, p: (h.t_ms / span) * 100 }))
      .sort((a, b) => a.p - b.p);
    const hide = hitches.map(() => false);
    let lastLeft = -Infinity;
    let lastRight = -Infinity;
    let lastIdx = -1;
    for (const { i, p } of order) {
      const text = hitches[i].frame_ms.toFixed(1) + 'ms';
      const textW = text.length * 8.5; // ~14px bold char width + margin
      const flip = p > 94;
      const x = (p / 100) * trackW;
      const left = flip ? x - 8 - textW : x + 8;
      const right = flip ? x - 8 : x + 8 + textW;
      const overlaps = left < lastRight && right > lastLeft;
      if (overlaps && i !== worstIdx) {
        hide[i] = true;
      } else {
        // The worst hitch keeps its label, so a neighbour it lands on gives way.
        if (overlaps && lastIdx >= 0) hide[lastIdx] = true;
        lastLeft = left;
        lastRight = right;
        lastIdx = i;
      }
    }
    setHiddenTags((prev) =>
      prev.length === hide.length && prev.every((v, idx) => v === hide[idx]) ? prev : hide,
    );
  }, [hitches, span, worstIdx]);

  if (hitches.length === 0) {
    return <EmptyNote>No hitches detected</EmptyNote>;
  }

  const severity = (h: Hitch): 'bad' | 'warn' | '' => {
    // With no valid median (medianMs <= 0, e.g. a run that hasn't sampled
    // yet), there's no baseline to judge against — comparing frame_ms > 0
    // would flag every hitch severe. Leave them unclassified instead.
    if (medianMs <= 0) return '';
    if (h.frame_ms > medianMs * multiplier * 1.5) return 'bad';
    if (h.frame_ms > medianMs * multiplier) return 'warn';
    return '';
  };

  // Axis ticks — adapt the label format so short runs don't collapse onto
  // duplicate m:ss labels (0:00 0:00 0:01 0:01); short spans get seconds.
  const spanSec = spanMs / 1000;
  const useSecs = spanSec < 10;
  const ticks = [0, 0.25, 0.5, 0.75, 1].map((f, i) => ({
    f,
    label: useSecs ? `${(spanSec * f).toFixed(1)}s` : fmtClock(spanSec * f),
    cls: i === 0 ? 'edge-l' : i === 4 ? 'edge-r' : '',
  }));

  const tip = hovered !== null ? hitches.find(h => hitchKey(h) === hovered) ?? null : null;
  // Keep the tip inside the track near the edges (mockup: 6%/94% thresholds).
  const tipShift = (p: number) =>
    p < 6 ? '0%' : p > 94 ? '-100%' : '-50%';

  return (
    <>
      <div className="hitch-track" ref={trackRef}>
        <div className="blocks" />
        {hitches.map((h, i) => {
          const sev = severity(h);
          const p = pct(h.t_ms);
          const cls = ['hitch', sev, i === worstIdx ? 'worst' : '']
            .filter(Boolean)
            .join(' ');
          const key = hitchKey(h);
          return (
            <div
              key={key}
              className={cls}
              style={{ left: `${p}%` }}
              tabIndex={0}
              role="img"
              aria-label={`Hitch at ${fmtClock(h.t_ms / 1000)}: ${h.frame_ms.toFixed(1)} milliseconds${
                severity(h) === 'bad' ? ', severe' : severity(h) === 'warn' ? ', minor' : ''
              }`}
              onMouseEnter={() => setHovered(key)}
              onMouseLeave={() => setHovered(null)}
              onFocus={() => setHovered(key)}
              onBlur={() => setHovered(null)}
            >
              <div className="stem" />
              <div className="cap" />
              {/* Near the right edge the label would clip off the panel (the
                  last hitch always sits at 100%), so flip it leftward; hide it
                  entirely when it would overlap the previous label. */}
              <div
                className={`tag${p > 94 ? ' flip' : ''}${hiddenTags[i] ? ' hidden' : ''}`}
              >
                {h.frame_ms.toFixed(1)}ms
              </div>
            </div>
          );
        })}
        {tip && (
          <div
            className="hitch-tip"
            style={{
              display: 'block',
              left: `${pct(tip.t_ms)}%`,
              transform: `translateX(${tipShift(pct(tip.t_ms))})`,
            }}
          >
            <b>{fmtClock(tip.t_ms / 1000)}</b> · {tip.frame_ms.toFixed(1)} ms
            {severity(tip) === 'bad' ? ' · Severe' : severity(tip) === 'warn' ? ' · Minor' : ''}
          </div>
        )}
      </div>
      <div className="hitch-axis">
        {ticks.map(t => (
          <span key={t.f} className={t.cls} style={{ left: `${t.f * 100}%` }}>
            {t.label}
          </span>
        ))}
      </div>
    </>
  );
}
