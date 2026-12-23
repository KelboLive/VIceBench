/**
 * The waypoint editor's in-editor path diagram: a small top-down SVG plotting
 * each camera stop's x/y position as a dot, connected by lines in stop order,
 * with the current stop highlighted. Pure frontend computation from the
 * `cam_waypoints` the pending card already has — no backend support needed
 * beyond that data existing on the wire.
 *
 * World coordinates vary wildly by scene (a few hundred units for a tight
 * interior shot, tens of thousands for a city-spanning orbit), so the viewBox
 * auto-scales to whatever range this scene's stops actually span, with a
 * minimum span so 2-3 close-together stops don't blow the view up to show a
 * near-zero bounding box.
 */
import type { ReactElement } from 'react';
import type { CamWaypointRow } from '../../lib/api';

/** Inline-SVG canvas size — small enough to sit inside the pending card. */
const WIDTH = 220;
const HEIGHT = 140;
/** Padding around the plotted points, in SVG units. */
const PAD = 16;
/** The smallest world-space span (either axis) the view ever fits to — a
 * flythrough with 2-3 stops a few units apart would otherwise zoom in so far
 * that floating-point jitter reads as a dramatic path. */
const MIN_SPAN = 20;

interface Point {
  cx: number;
  cy: number;
}

/** Maps every waypoint's (x, y) into SVG coordinates, auto-scaled to fit. */
function layout(waypoints: CamWaypointRow[]): Point[] {
  const xs = waypoints.map(w => w.x);
  const ys = waypoints.map(w => w.y);
  const minX = Math.min(...xs);
  const maxX = Math.max(...xs);
  const minY = Math.min(...ys);
  const maxY = Math.max(...ys);
  const spanX = Math.max(maxX - minX, MIN_SPAN);
  const spanY = Math.max(maxY - minY, MIN_SPAN);
  // Center the (possibly widened) span on the actual midpoint, so a
  // near-zero-size bounding box still lands its dot(s) in the middle of the
  // canvas rather than in a corner.
  const midX = (minX + maxX) / 2;
  const midY = (minY + maxY) / 2;
  const left = midX - spanX / 2;
  const top = midY - spanY / 2;
  const innerW = WIDTH - 2 * PAD;
  const innerH = HEIGHT - 2 * PAD;
  // World Y grows however the game's coordinate system grows; flipped here
  // (innerH - …) purely so "up" in the diagram reads as "up" on-screen for a
  // top-down view, matching how a map is usually drawn.
  return waypoints.map(w => ({
    cx: PAD + ((w.x - left) / spanX) * innerW,
    cy: PAD + innerH - ((w.y - top) / spanY) * innerH,
  }));
}

export function CameraPathDiagram(props: {
  waypoints: CamWaypointRow[];
  /** The stop to highlight — typically the most recently touched row. */
  highlightIndex: number | null;
}): ReactElement | null {
  const { waypoints, highlightIndex } = props;
  if (waypoints.length === 0) return null;

  const points = layout(waypoints);
  const linePath = points.map((p, i) => `${i === 0 ? 'M' : 'L'}${p.cx.toFixed(1)},${p.cy.toFixed(1)}`).join(' ');

  return (
    <svg
      width={WIDTH}
      height={HEIGHT}
      viewBox={`0 0 ${WIDTH} ${HEIGHT}`}
      role="img"
      aria-label={`Top-down path of ${waypoints.length} camera stop${waypoints.length === 1 ? '' : 's'}`}
    >
      {points.length > 1 && (
        <path d={linePath} fill="none" style={{ stroke: 'var(--accent)' }} strokeWidth={1.5} opacity={0.55} />
      )}
      {points.map((p, i) => {
        const isHighlighted = i === highlightIndex;
        return (
          <g key={i}>
            <circle
              cx={p.cx}
              cy={p.cy}
              r={isHighlighted ? 5.5 : 3.5}
              style={{ fill: isHighlighted ? 'var(--accent)' : 'var(--muted)' }}
            />
            <text
              x={p.cx}
              y={p.cy - 8}
              textAnchor="middle"
              style={{ fill: 'var(--muted)', fontSize: 9 }}
            >
              {i + 1}
            </text>
          </g>
        );
      })}
    </svg>
  );
}
