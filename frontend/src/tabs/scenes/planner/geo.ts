/**
 * The map's geometry: where a click is in the game, which way the roads go,
 * and the line a planned scene follows. No React and no drawing, so all of it
 * can be tested by itself.
 *
 * Everything here is in pixels of the map picture until `toGame`. One pixel
 * is 6 metres. `vicehook-plugin/route.h` is the same for the map in the game, and
 * `vicehook-plugin/test/routes.txt` holds the two to each other.
 */
import { onRoad, wayAlong, type Way } from './roads';

export interface Spot {
  x: number;
  y: number;
}

export const MAP_WIDTH = 2453;
export const MAP_HEIGHT = 3150;
export const METRES = 6;

export const toGame = (p: Spot): Spot => ({ x: p.x * METRES - 10800, y: 9900 - p.y * METRES });
export const toMap = (p: Spot): Spot => ({ x: (p.x + 10800) / METRES, y: (9900 - p.y) / METRES });

export const metresBetween = (a: Spot, b: Spot) => Math.hypot(a.x - b.x, a.y - b.y) * METRES;

export function lengthOf(line: Spot[]): number {
  let sum = 0;
  for (let i = 1; i < line.length; i++) sum += metresBetween(line[i - 1], line[i]);
  return sum;
}

// ── Roads ───────────────────────────────────────────────────────────────

/** The furthest from a road the game's driver still accepts a place. */
export const ROAD_REACH = 120;

/** The nearest place on a road to `p`, or null when there's none within
 * reach. */
export const nearestRoad = (p: Spot): Spot | null => onRoad(p, ROAD_REACH / METRES);

const ways = new Map<string, Way>();

function wayOf(a: Spot, b: Spot, coming: Spot | null): Way {
  const key = JSON.stringify([a.x, a.y, b.x, b.y, coming?.x, coming?.y]);
  let way = ways.get(key);
  if (way === undefined) {
    way = wayAlong(a, b, coming);
    // Dragging a point asks for a lot of them.
    if (ways.size > 200) ways.clear();
    ways.set(key, way);
  }
  return way;
}

/** The way from `a` to `b` along the roads. */
export const alongRoads = (a: Spot, b: Spot): Spot[] => wayOf(a, b, null).line;

/** Which way a line is going when it ends. */
function ending(line: Spot[]): Spot | null {
  const to = line[line.length - 1];
  for (let i = line.length - 2; i >= 0; i--) {
    const long = Math.sqrt((to.x - line[i].x) * (to.x - line[i].x) + (to.y - line[i].y) * (to.y - line[i].y));
    if (long >= 1) return { x: (to.x - line[i].x) / long, y: (to.y - line[i].y) / long };
  }
  return null;
}

/** By road through every stop: each leg carries on the way the last one was
 * going, rather than turning round on the spot. */
function throughRoads(stops: Spot[]): Way[] {
  const out: Way[] = [];
  let coming: Spot | null = null;
  for (let i = 1; i < stops.length; i++) {
    const way = wayOf(stops[i - 1], stops[i], coming);
    coming = ending(way.line);
    out.push(way);
  }
  return out;
}

// ── Lines ───────────────────────────────────────────────────────────────

/** A smooth curve through every point (centripetal Catmull-Rom, which never
 * loops back on itself). */
export function curve(points: Spot[], closed: boolean): Spot[] {
  if (points.length < 3) return closed && points.length === 2 ? [...points, points[0]] : [...points];
  const n = points.length;
  const at = (i: number): Spot => {
    if (closed) return points[(i + n) % n];
    if (i < 0) return { x: 2 * points[0].x - points[1].x, y: 2 * points[0].y - points[1].y };
    if (i >= n) {
      return { x: 2 * points[n - 1].x - points[n - 2].x, y: 2 * points[n - 1].y - points[n - 2].y };
    }
    return points[i];
  };
  const mix = (a: Spot, b: Spot, ta: number, tb: number, t: number): Spot => {
    const k = tb === ta ? 0 : (t - ta) / (tb - ta);
    return { x: a.x + (b.x - a.x) * k, y: a.y + (b.y - a.y) * k };
  };
  const out: Spot[] = [points[0]];
  for (let i = 0; i < (closed ? n : n - 1); i++) {
    const p = [at(i - 1), at(i), at(i + 1), at(i + 2)];
    const t = [0, 0, 0, 0];
    for (let k = 1; k < 4; k++) {
      t[k] = t[k - 1] + Math.max(1e-3, Math.sqrt(Math.hypot(p[k].x - p[k - 1].x, p[k].y - p[k - 1].y)));
    }
    const steps = Math.max(2, Math.ceil(metresBetween(p[1], p[2]) / 20));
    for (let s = 1; s <= steps; s++) {
      const now = t[1] + ((t[2] - t[1]) * s) / steps;
      const a = [0, 1, 2].map(k => mix(p[k], p[k + 1], t[k], t[k + 1], now));
      const b1 = mix(a[0], a[1], t[0], t[2], now);
      const b2 = mix(a[1], a[2], t[1], t[3], now);
      out.push(s === steps ? p[2] : mix(b1, b2, t[1], t[2], now));
    }
  }
  return out;
}

/** Points along `line` at even steps no longer than `step` metres, with both
 * ends kept. */
export function evenly(line: Spot[], step: number): Spot[] {
  const total = lengthOf(line);
  if (line.length < 2 || total === 0) return line.slice(0, 1);
  const n = Math.max(1, Math.ceil(total / step));
  const out: Spot[] = [line[0]];
  let passed = 0;
  let next = total / n;
  for (let i = 1; i < line.length && out.length < n; i++) {
    const long = metresBetween(line[i - 1], line[i]);
    while (out.length < n && passed + long >= next) {
      const k = (next - passed) / long;
      out.push({
        x: line[i - 1].x + (line[i].x - line[i - 1].x) * k,
        y: line[i - 1].y + (line[i].y - line[i - 1].y) * k,
      });
      next = (total * out.length) / n;
    }
    passed += long;
  }
  out.push(line[line.length - 1]);
  return out;
}

/** Where something is after `share` (0 to 1) of the line, and which way it
 * points on the screen in degrees, 0 being up. */
export function along(line: Spot[], share: number): Spot & { turn: number } {
  const goal = lengthOf(line) * Math.min(1, Math.max(0, share));
  let passed = 0;
  for (let i = 1; i < line.length; i++) {
    const [a, b] = [line[i - 1], line[i]];
    const long = metresBetween(a, b);
    if (long > 0 && (passed + long >= goal || i === line.length - 1)) {
      const k = Math.min(1, (goal - passed) / long);
      return {
        x: a.x + (b.x - a.x) * k,
        y: a.y + (b.y - a.y) * k,
        turn: (Math.atan2(b.x - a.x, a.y - b.y) * 180) / Math.PI,
      };
    }
    passed += long;
  }
  return { ...line[0], turn: 0 };
}

// ── Scenes ──────────────────────────────────────────────────────────────

export type Kind = 'Drive' | 'Walk' | 'Fly';

export interface Shape {
  kind: Kind;
  points: Spot[];
  /** Keep to the streets. A drive always does. */
  streets: boolean;
  /** Finish back at the start. */
  roundTrip: boolean;
}

/** Places of a drive closer together than this (90 m) are one too many. */
const DRIVE_APART = 90;
const WALK_STEP = 40;
/** Every one of a flight's is a visit when its heights are measured. */
const FLY_STEP = 100;
const FLY_MOST = 120;
/** A flight along the streets rounds its corners off over about this much. */
const FLY_ROUND = 30;

const stopsOf = ({ points, roundTrip }: Shape) => (roundTrip ? [...points, points[0]] : points);

/** A line with its corners rounded off, the way a drone takes them. */
function rounded(line: Spot[]): Spot[] {
  let out = evenly(line, FLY_ROUND);
  for (let pass = 0; pass < 6; pass++) {
    out = out.map((p, i) =>
      i === 0 || i === out.length - 1
        ? p
        : {
            x: (out[i - 1].x + 2 * p.x + out[i + 1].x) / 4,
            y: (out[i - 1].y + 2 * p.y + out[i + 1].y) / 4,
          }
    );
  }
  return out;
}

/** What's drawn: one line for each leg, in order. A flight is one line, since
 * it never stops at a point. */
export function legsOf(shape: Shape): Spot[][] {
  const { kind, points, streets, roundTrip } = shape;
  if (points.length < 2) return [];
  if (kind === 'Fly') {
    return [streets ? rounded(throughRoads(stopsOf(shape)).flatMap(way => way.line)) : curve(points, roundTrip)];
  }
  const stops = stopsOf(shape);
  if (kind === 'Drive' || streets) return throughRoads(stops).map(way => way.line);
  return stops.slice(1).map((to, i) => [stops[i], to]);
}

/** The first point of a route by road that no road joins to the one before
 * it, or -1. */
export function cutOff(shape: Shape): number {
  if (shape.points.length < 2 || (shape.kind !== 'Drive' && !shape.streets)) return -1;
  const at = throughRoads(stopsOf(shape)).findIndex(way => !way.joined);
  return at < 0 ? -1 : (at + 1) % shape.points.length;
}

/** Where a drive goes: its stops, and between them the middle of each road it
 * takes, so the game's driver has only one way to go. */
function driveOf(stops: Spot[]): Spot[] {
  const out: Spot[] = [stops[0]];
  throughRoads(stops).forEach((way, i) => {
    for (const p of way.middles) {
      const near = (q: Spot) => metresBetween(p, q) < DRIVE_APART;
      if (!near(out[out.length - 1]) && !near(stops[i + 1])) out.push(p);
    }
    out.push(stops[i + 1]);
  });
  return out;
}

/** What's saved: the places the game is sent to, in the game's coordinates. */
export function pathOf(shape: Shape): Spot[] {
  if (shape.points.length < 2) return [];
  let path: Spot[];
  if (shape.kind === 'Drive') {
    path = driveOf(stopsOf(shape));
  } else if (shape.kind === 'Fly') {
    const line = legsOf(shape).flat();
    path = evenly(line, Math.max(FLY_STEP, lengthOf(line) / FLY_MOST));
    // A flight that closes goes straight on from its last stop to its first.
    if (shape.roundTrip && path.length > 3) path.pop();
  } else {
    // On foot and off the streets the game finds its own way: a place half
    // way along a straight line could be inside a building.
    path = legsOf(shape).flatMap((leg, i) => (shape.streets ? evenly(leg, WALK_STEP) : leg).slice(i === 0 ? 0 : 1));
  }
  return path.map(toGame);
}
