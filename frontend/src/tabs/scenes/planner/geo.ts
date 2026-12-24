/**
 * The map's geometry: where a click is in the game, which way the roads go,
 * and the line a planned scene follows. No React and no drawing, so all of it
 * can be tested by itself.
 *
 * Everything here is in pixels of the map picture until `toGame`. One pixel
 * is 6 metres.
 */
import { ROADS } from './roads';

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

const CELL = 4;
const GRID_WIDTH = 613;
const GRID_HEIGHT = 787;
/** The furthest from a road the game's driver still accepts a place. */
export const ROAD_REACH = 120;

let grid: Uint8Array | null = null;

function roadGrid(): Uint8Array {
  if (grid !== null) return grid;
  const digits = '0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ-_';
  const value = new Map([...digits].map((c, i) => [c, i]));
  const at = (i: number) => value.get(ROADS[i]) ?? 0;
  const cells = new Uint8Array(GRID_WIDTH * GRID_HEIGHT);
  let cell = 0;
  let road = false;
  for (let i = 0; i < ROADS.length; i++) {
    let run = at(i);
    if (run === 63) {
      run = (at(i + 1) << 12) | (at(i + 2) << 6) | at(i + 3);
      i += 3;
    }
    if (road) cells.fill(1, cell, cell + run);
    cell += run;
    road = !road;
  }
  grid = cells;
  return cells;
}

/** The nearest road to `p`, or null when there's none within reach. */
export function nearestRoad(p: Spot): Spot | null {
  const cells = roadGrid();
  const gx = Math.floor(p.x / CELL);
  const gy = Math.floor(p.y / CELL);
  const reach = ROAD_REACH / METRES / CELL;
  let best: Spot | null = null;
  let closest = reach * reach + 0.01;
  for (let dy = -5; dy <= 5; dy++) {
    for (let dx = -5; dx <= 5; dx++) {
      const x = gx + dx;
      const y = gy + dy;
      const d = dx * dx + dy * dy;
      if (x < 0 || y < 0 || x >= GRID_WIDTH || y >= GRID_HEIGHT || d >= closest) continue;
      if (cells[y * GRID_WIDTH + x] === 0) continue;
      closest = d;
      best = { x: x * CELL + CELL / 2, y: y * CELL + CELL / 2 };
    }
  }
  return best;
}

/** A smallest-first queue of [cost, cell]. */
class Queue {
  private heap: [number, number][] = [];
  get size() {
    return this.heap.length;
  }
  put(cost: number, cell: number) {
    const h = this.heap;
    let i = h.push([cost, cell]) - 1;
    while (i > 0) {
      const up = (i - 1) >> 1;
      if (h[up][0] <= h[i][0]) break;
      [h[up], h[i]] = [h[i], h[up]];
      i = up;
    }
  }
  take(): number {
    const h = this.heap;
    const top = h[0];
    const last = h.pop()!;
    if (h.length > 0) {
      h[0] = last;
      let i = 0;
      for (;;) {
        let down = 2 * i + 1;
        if (down >= h.length) break;
        if (down + 1 < h.length && h[down + 1][0] < h[down][0]) down++;
        if (h[i][0] <= h[down][0]) break;
        [h[i], h[down]] = [h[down], h[i]];
        i = down;
      }
    }
    return top[1];
  }
}

const OFF_ROAD_COST = 14;
const legs = new Map<string, Spot[]>();

/** The shortest way from `a` to `b` along the roads in the picture, crossing
 * open ground only where there's no other way. */
export function alongRoads(a: Spot, b: Spot): Spot[] {
  const key = [a.x, a.y, b.x, b.y].map(Math.round).join();
  const known = legs.get(key);
  if (known !== undefined) return known;
  const cells = roadGrid();
  const clamp = (v: number, max: number) => Math.min(max - 1, Math.max(0, Math.floor(v / CELL)));
  const cellOf = (p: Spot) => clamp(p.y, GRID_HEIGHT) * GRID_WIDTH + clamp(p.x, GRID_WIDTH);
  const from = cellOf(a);
  const to = cellOf(b);
  const tx = to % GRID_WIDTH;
  const ty = Math.floor(to / GRID_WIDTH);
  const cost = new Float32Array(cells.length).fill(Infinity);
  const back = new Int32Array(cells.length).fill(-1);
  const done = new Uint8Array(cells.length);
  const queue = new Queue();
  cost[from] = 0;
  queue.put(0, from);
  while (queue.size > 0) {
    const n = queue.take();
    if (done[n]) continue;
    done[n] = 1;
    if (n === to) break;
    const x = n % GRID_WIDTH;
    const y = Math.floor(n / GRID_WIDTH);
    for (let dy = -1; dy <= 1; dy++) {
      for (let dx = -1; dx <= 1; dx++) {
        const nx = x + dx;
        const ny = y + dy;
        if ((dx === 0 && dy === 0) || nx < 0 || ny < 0 || nx >= GRID_WIDTH || ny >= GRID_HEIGHT) continue;
        const m = ny * GRID_WIDTH + nx;
        const c = cost[n] + (dx !== 0 && dy !== 0 ? Math.SQRT2 : 1) * (cells[m] ? 1 : OFF_ROAD_COST);
        if (c >= cost[m]) continue;
        cost[m] = c;
        back[m] = n;
        queue.put(c + Math.hypot(tx - nx, ty - ny), m);
      }
    }
  }
  const raw: Spot[] = [];
  for (let n = to; n >= 0; n = back[n]) {
    raw.push({ x: (n % GRID_WIDTH) * CELL + CELL / 2, y: Math.floor(n / GRID_WIDTH) * CELL + CELL / 2 });
  }
  raw.reverse();
  // Cells make a staircase: average each with its neighbours.
  const line = raw.map((_, i) => {
    const near = raw.slice(Math.max(0, i - 2), i + 3);
    return {
      x: near.reduce((s, p) => s + p.x, 0) / near.length,
      y: near.reduce((s, p) => s + p.y, 0) / near.length,
    };
  });
  line[0] = a;
  if (line.length > 1) line[line.length - 1] = b;
  else line.push(b);
  // Dragging a point asks for a lot of them.
  if (legs.size > 200) legs.clear();
  legs.set(key, line);
  return line;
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

/** How far apart the places a drive is sent to are. The game finds its own way
 * between them, so this keeps it on the drawn one. */
const DRIVE_STEP = 300;
const WALK_STEP = 40;
/** Every one of a flight's is a visit when its heights are measured. */
const FLY_STEP = 100;
const FLY_MOST = 120;

/** What's drawn: one line for each leg, in order. */
export function legsOf({ kind, points, streets, roundTrip }: Shape): Spot[][] {
  if (points.length < 2) return [];
  if (kind === 'Fly' && !streets) return [curve(points, roundTrip)];
  const stops = roundTrip ? [...points, points[0]] : points;
  const follow = kind === 'Drive' || streets;
  return stops.slice(1).map((to, i) => (follow ? alongRoads(stops[i], to) : [stops[i], to]));
}

/** What's saved: the places the game is sent to, in the game's coordinates. */
export function pathOf(shape: Shape): Spot[] {
  const drawn = legsOf(shape);
  if (drawn.length === 0) return [];
  let path: Spot[];
  if (shape.kind === 'Fly') {
    const line = drawn.flat();
    path = evenly(line, Math.max(FLY_STEP, lengthOf(line) / FLY_MOST));
    // A flight that closes goes straight on from its last stop to its first.
    if (shape.roundTrip && path.length > 3) path.pop();
  } else {
    const step = shape.kind === 'Drive' ? DRIVE_STEP : WALK_STEP;
    // On foot and off the streets the game finds its own way: a place half
    // way along a straight line could be inside a building.
    const split = shape.kind === 'Drive' || shape.streets;
    path = drawn.flatMap((leg, i) => (split ? evenly(leg, step) : leg).slice(i === 0 ? 0 : 1));
  }
  return path.map(toGame);
}
