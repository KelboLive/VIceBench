/**
 * The shared top-down path diagram behind both the camera-waypoint editor
 * and the drive-route display: a small inline SVG plotting each stop's x/y
 * position as a dot, connected by lines in order, with:
 *  - the current stop highlighted (the camera editor's "which stop am I
 *    touching" cue — unused, i.e. `highlightIndex={null}`, for a read-only
 *    route display);
 *  - a short direction tick per dot, showing which way that stop faces
 *    (camera look direction for a camera waypoint, travel heading for a
 *    route waypoint — both are "a direction at a point", so one tick style
 *    covers both);
 *  - a subtle size/opacity gradient across the dataset's own z (height)
 *    range, a secondary cue kept well under the highlight and direction
 *    cues so the primary x/y path never gets harder to read.
 *
 * Pure frontend computation from whatever positions the caller already has
 * — camera waypoints and route waypoints are structurally different wire
 * rows (`CamWaypointRow` vs `RouteWaypointRow`), so each caller maps its own
 * rows into the minimal `WaypointPoint` shape below before handing them to
 * this component, rather than this component knowing about either wire type.
 *
 * World coordinates vary wildly by scene (a few hundred units for a tight
 * interior shot, tens of thousands for a city-spanning orbit), so the viewBox
 * auto-scales to whatever range this scene's stops actually span, with a
 * minimum span so 2-3 close-together stops don't blow the view up to show a
 * near-zero bounding box.
 */
import type { ReactElement } from 'react';

/** Inline-SVG canvas size — small enough to sit inside a card or list row. */
const WIDTH = 220;
const HEIGHT = 140;
/** Padding around the plotted points, in SVG units. */
const PAD = 16;
/** The smallest world-space span (either axis) the view ever fits to — a
 * flythrough or route with 2-3 points a few units apart would otherwise zoom
 * in so far that floating-point jitter reads as a dramatic path. */
const MIN_SPAN = 20;
/** Length, in SVG units, of the direction tick drawn from each dot. */
const TICK_LENGTH = 8;

export interface WaypointPoint {
  x: number;
  y: number;
  z: number;
  /** Degrees this stop faces — camera yaw for a camera waypoint, travel
   * heading for a route waypoint. `null` omits the direction tick for that
   * point (e.g. a dataset with no meaningful direction of its own). */
  direction: number | null;
}

interface Point {
  cx: number;
  cy: number;
}

/** Maps every point's (x, y) into SVG coordinates, auto-scaled to fit. */
function layout(points: WaypointPoint[]): Point[] {
  const xs = points.map(p => p.x);
  const ys = points.map(p => p.y);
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
  return points.map(p => ({
    cx: PAD + ((p.x - left) / spanX) * innerW,
    cy: PAD + innerH - ((p.y - top) / spanY) * innerH,
  }));
}

/** Each point's z mapped into [0, 1] across the dataset's own z range — the
 * height cue. `0` (the baseline look) for a flat dataset (every point at the
 * same z, or only one point): there's nothing to contrast, so no point
 * should look any different from another. */
function zFactors(points: WaypointPoint[]): number[] {
  const zs = points.map(p => p.z);
  const minZ = Math.min(...zs);
  const maxZ = Math.max(...zs);
  const span = maxZ - minZ;
  if (span < 1e-6) return points.map(() => 0);
  return points.map(p => (p.z - minZ) / span);
}

/** The direction tick's far endpoint, in screen space, for a point already
 * laid out at `center` with a world-space direction in degrees.
 *
 * Assumed convention: 0° faces world +Y, increasing clockwise — the same
 * heading/yaw convention the companion plugin and the closed-loop drive math
 * use elsewhere in this app (see `input_macro::drive`'s turn-and-step test
 * harness). The same y-flip `layout` applies to position (so "up" reads as
 * up on-screen) is applied here too, so a tick visually points the way its
 * own dot's path segment would, not its mirror image. */
function tickEndpoint(center: Point, directionDeg: number): Point {
  const rad = (directionDeg * Math.PI) / 180;
  const dx = Math.sin(rad);
  const dy = Math.cos(rad);
  return { cx: center.cx + dx * TICK_LENGTH, cy: center.cy - dy * TICK_LENGTH };
}

export function WaypointPathDiagram(props: {
  points: WaypointPoint[];
  /** The stop to highlight, or `null` for a read-only dataset (a route
   * display) with nothing in particular to call out. */
  highlightIndex: number | null;
  /** Describes what's plotted, for the SVG's accessible name — e.g. "N
   * camera stops" or "N route waypoints". */
  ariaLabel: string;
}): ReactElement | null {
  const { points, highlightIndex, ariaLabel } = props;
  if (points.length === 0) return null;

  const laidOut = layout(points);
  const zF = zFactors(points);
  const linePath = laidOut
    .map((p, i) => `${i === 0 ? 'M' : 'L'}${p.cx.toFixed(1)},${p.cy.toFixed(1)}`)
    .join(' ');

  return (
    <svg width={WIDTH} height={HEIGHT} viewBox={`0 0 ${WIDTH} ${HEIGHT}`} role="img" aria-label={ariaLabel}>
      {laidOut.length > 1 && (
        <path d={linePath} fill="none" style={{ stroke: 'var(--accent)' }} strokeWidth={1.5} opacity={0.55} />
      )}
      {laidOut.map((p, i) => {
        const isHighlighted = i === highlightIndex;
        const z = zF[i];
        // Height cue: a touch bigger and more opaque the higher the stop —
        // kept to a small range, well under the highlight's own size bump
        // and full opacity, so the two cues never read as the same thing.
        const baseR = 3.5 + z * 1.2;
        const r = isHighlighted ? baseR + 2 : baseR;
        const opacity = isHighlighted ? 1 : 0.55 + z * 0.45;
        const direction = points[i].direction;
        const tick = direction !== null ? tickEndpoint(p, direction) : null;
        return (
          <g key={i}>
            {tick !== null && (
              <line
                x1={p.cx}
                y1={p.cy}
                x2={tick.cx}
                y2={tick.cy}
                style={{ stroke: isHighlighted ? 'var(--accent)' : 'var(--muted)' }}
                strokeWidth={1.5}
                opacity={isHighlighted ? 0.9 : 0.6}
              />
            )}
            <circle
              cx={p.cx}
              cy={p.cy}
              r={r}
              opacity={opacity}
              style={{ fill: isHighlighted ? 'var(--accent)' : 'var(--muted)' }}
            />
            {/* A long route would print its numbers on top of each other, so
                past a dozen stops only every fifth is labelled. */}
            {(points.length <= 12 || i === 0 || (i + 1) % 5 === 0) && (
              <text x={p.cx} y={p.cy - 9} textAnchor="middle" style={{ fill: 'var(--muted)', fontSize: 11 }}>
                {i + 1}
              </text>
            )}
          </g>
        );
      })}
    </svg>
  );
}
