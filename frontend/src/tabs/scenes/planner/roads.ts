/**
 * The map's roads and the way along them. `tools/map-roads/roads.py` traces
 * them; `vicehook-plugin/route.h` finds the same way for the map in the game,
 * step for step, and `vicehook-plugin/test/routes.txt` holds the two to each
 * other. Square roots only, no hypot or angles: those can differ in the last
 * digit from one language to the next.
 *
 * In pixels of the map picture, like everything in `geo.ts`.
 */
import ROADS from '../../../../../src-tauri/hud-assets/roads.txt?raw';
import type { Spot } from './geo';

interface Road {
  points: Spot[];
  length: number;
  /** Only from its start to its end. */
  oneWay: boolean;
  /** The junctions it starts and ends at. */
  from: number;
  to: number;
  /** Which way it goes, as unit vectors: leaving and arriving, forwards. */
  leaves: Spot;
  arrives: Spot;
}

interface Network {
  roads: Road[];
  /** For each junction the roads that can be taken from it: twice the road's
   * number, plus one for taking it backwards. */
  exits: number[][];
}

/** A place on a road. */
interface Place {
  road: number;
  /** The piece of it, from `points[piece]` to the next. */
  piece: number;
  at: Spot;
  /** How far along the road. */
  along: number;
  /** How far from where it was asked for. */
  off: number;
}

const distance = (a: Spot, b: Spot) => Math.sqrt((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y));

function heading(a: Spot, b: Spot): Spot {
  const long = distance(a, b);
  return long === 0 ? { x: 0, y: 0 } : { x: (b.x - a.x) / long, y: (b.y - a.y) / long };
}

/** Which way a road sets off: measured a few pixels in, because its first
 * point can be a step to the side. */
const RUN_IN = 6;

function setsOff(points: Spot[]): Spot {
  let passed = 0;
  for (let i = 1; i < points.length; i++) {
    passed += distance(points[i - 1], points[i]);
    if (passed >= RUN_IN || i === points.length - 1) return heading(points[0], points[i]);
  }
  return { x: 0, y: 0 };
}

let network: Network | null = null;

function theNetwork(): Network {
  if (network !== null) return network;
  const roads: Road[] = [];
  const exits: number[][] = [];
  const junctions = new Map<string, number>();
  const junction = (p: Spot) => {
    const key = `${p.x},${p.y}`;
    let n = junctions.get(key);
    if (n === undefined) {
      n = exits.length;
      junctions.set(key, n);
      exits.push([]);
    }
    return n;
  };
  for (const row of ROADS.split('\n')) {
    const text = row.trim();
    if (text === '') continue;
    const oneWay = text.startsWith('>');
    const numbers = (oneWay ? text.slice(1) : text).split(' ').map(n => parseInt(n, 36));
    const points: Spot[] = [];
    let x = 0;
    let y = 0;
    for (let i = 0; i + 1 < numbers.length; i += 2) {
      x += numbers[i];
      y += numbers[i + 1];
      points.push({ x: x / 4, y: y / 4 });
    }
    let length = 0;
    for (let i = 1; i < points.length; i++) length += distance(points[i - 1], points[i]);
    const back = setsOff([...points].reverse());
    const n = roads.length;
    const from = junction(points[0]);
    const to = junction(points[points.length - 1]);
    roads.push({ points, length, oneWay, from, to, leaves: setsOff(points), arrives: { x: -back.x, y: -back.y } });
    exits[from].push(2 * n);
    exits[to].push(2 * n + 1);
  }
  network = { roads, exits };
  return network;
}

function nearest(p: Spot): Place {
  const { roads } = theNetwork();
  let best: Place = { road: 0, piece: 0, at: roads[0].points[0], along: 0, off: 0 };
  let closest = Infinity;
  for (let n = 0; n < roads.length; n++) {
    const { points } = roads[n];
    let along = 0;
    for (let i = 0; i + 1 < points.length; i++) {
      const a = points[i];
      const b = points[i + 1];
      const dx = b.x - a.x;
      const dy = b.y - a.y;
      const square = dx * dx + dy * dy;
      const k = square === 0 ? 0 : Math.min(1, Math.max(0, ((p.x - a.x) * dx + (p.y - a.y) * dy) / square));
      const at = { x: a.x + dx * k, y: a.y + dy * k };
      const d = (at.x - p.x) * (at.x - p.x) + (at.y - p.y) * (at.y - p.y);
      const long = Math.sqrt(square);
      if (d < closest) {
        closest = d;
        best = { road: n, piece: i, at, along: along + long * k, off: 0 };
      }
      along += long;
    }
  }
  best.off = Math.sqrt(closest);
  return best;
}

/** The nearest place on a road, or null when none is within `reach`. */
export function onRoad(p: Spot, reach: number): Spot | null {
  const place = nearest(p);
  return place.off <= reach ? place.at : null;
}

/** A smallest-first queue of [cost, step]. */
class Queue {
  private heap: [number, number][] = [];
  get size() {
    return this.heap.length;
  }
  put(cost: number, step: number) {
    const h = this.heap;
    let i = h.push([cost, step]) - 1;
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

/** What a pixel of the wrong side of a highway counts as. */
const WRONG_WAY = 8;
/** Pixels of detour worth it to not turn round, or to not turn back sharply. */
const TURN_ROUND = 50;
const TURN_SHARP = 25;
/** A square corner costs this many pixels: the fewer the better. */
const TURN = 6;

function turning(a: Spot, b: Spot): number {
  const straight = a.x * b.x + a.y * b.y;
  return straight < -0.5 ? TURN_SHARP : (1 - straight) * TURN;
}

export interface Way {
  line: Spot[];
  /** Places on the way that leave no doubt which road is meant: in the middle
   * of a stretch, never at a junction. */
  middles: Spot[];
  /** False when no road joins the two. */
  joined: boolean;
}

/** One stretch of a way: a road between two places on it. */
function stretch(points: Spot[], from: { at: Spot; piece: number }, to: { at: Spot; piece: number }): Spot[] {
  return [from.at, ...points.slice(from.piece + 1, to.piece + 1), to.at];
}

const backwards = (road: Road, p: Place): Place => ({
  ...p,
  piece: road.points.length - 2 - p.piece,
  along: road.length - p.along,
});

/** The best way from `a` to `b` by road: short, on the right side of a
 * highway, and without pointless turns. `coming` is which way it's already
 * going at `a`. */
export function wayAlong(a: Spot, b: Spot, coming: Spot | null): Way {
  const { roads, exits } = theNetwork();
  const start = nearest(a);
  const end = nearest(b);
  const straight = distance(a, b);
  if (straight === 0 || straight <= start.off + end.off) return { line: [a, b], middles: [], joined: true };

  const steps = roads.length * 2;
  const cost = new Float64Array(steps + 2).fill(Infinity);
  const back = new Int32Array(steps + 2).fill(-1);
  const done = new Uint8Array(steps + 2);
  const queue = new Queue();
  const price = (step: number, length: number) =>
    roads[step >> 1].oneWay && (step & 1) === 1 ? length * WRONG_WAY : length;
  const leaves = (step: number): Spot => {
    const road = roads[step >> 1];
    return (step & 1) === 0 ? road.leaves : { x: -road.arrives.x, y: -road.arrives.y };
  };
  const arrives = (step: number): Spot => {
    const road = roads[step >> 1];
    return (step & 1) === 0 ? road.arrives : { x: -road.leaves.x, y: -road.leaves.y };
  };
  const reach = (step: number, total: number, from: number, left: number) => {
    if (total >= cost[step]) return;
    cost[step] = total;
    back[step] = from;
    queue.put(total + left, step);
  };
  /** Steps `steps` and `steps + 1` are arriving, going forwards or back. */
  const arrive = (step: number, total: number, from: number) => {
    if (step >> 1 !== end.road) return;
    const along = (step & 1) === 0 ? end.along : roads[end.road].length - end.along;
    reach(steps + (step & 1), total + price(step, along), from, 0);
  };

  for (const way of [0, 1]) {
    const step = 2 * start.road + way;
    const road = roads[start.road];
    const at = way === 0 ? start : backwards(road, start);
    const points = way === 0 ? road.points : [...road.points].reverse();
    const facing = heading(points[at.piece], points[at.piece + 1]);
    const first = coming !== null && facing.x * coming.x + facing.y * coming.y < -0.3 ? TURN_ROUND : 0;
    if (start.road === end.road) {
      const goal = way === 0 ? end : backwards(road, end);
      if (goal.along >= at.along) reach(steps + way, first + price(step, goal.along - at.along), -1, 0);
    }
    const last = points[points.length - 1];
    reach(step, first + price(step, road.length - at.along), -1, distance(last, b));
  }

  let found = -1;
  while (queue.size > 0) {
    const n = queue.take();
    if (done[n]) continue;
    done[n] = 1;
    if (n >= steps) {
      found = n;
      break;
    }
    const road = roads[n >> 1];
    const here = (n & 1) === 0 ? road.to : road.from;
    const facing = arrives(n);
    for (const next of exits[here]) {
      const round = next === (n ^ 1);
      if (round && exits[here].length > 1) continue;
      const total = cost[n] + (round ? TURN_ROUND : turning(facing, leaves(next)));
      arrive(next, total, n);
      const on = roads[next >> 1];
      const points = on.points;
      reach(next, total + price(next, on.length), n, distance((next & 1) === 0 ? points[points.length - 1] : points[0], b));
    }
  }
  // Two parts of the map no road joins.
  if (found < 0) return { line: [a, b], middles: [], joined: false };

  const taken = [end.road * 2 + (found - steps)];
  for (let n = back[found]; n >= 0; n = back[n]) taken.push(n);
  taken.reverse();
  const line: Spot[] = [a];
  const middles: Spot[] = [];
  taken.forEach((step, i) => {
    const road = roads[step >> 1];
    const forward = (step & 1) === 0;
    const points = forward ? road.points : [...road.points].reverse();
    const first = i === 0 ? (forward ? start : backwards(road, start)) : { at: points[0], piece: 0 };
    const last =
      i === taken.length - 1
        ? forward
          ? end
          : backwards(road, end)
        : { at: points[points.length - 1], piece: points.length - 2 };
    const part = stretch(points, first, last);
    for (const p of part) if (distance(line[line.length - 1], p) > 0.01) line.push(p);
    middles.push(...middlesOf(part));
  });
  if (distance(line[line.length - 1], b) > 0.01) line.push(b);
  else line[line.length - 1] = b;
  if (line.length === 1) line.push(b);
  return { line, middles, joined: true };
}

/** A stretch shorter than this (48 m) could be taken for the junction. */
const SHORTEST = 8;
/** And one longer than this (300 m) gets more than one. */
const LONGEST = 50;

function middlesOf(line: Spot[]): Spot[] {
  let total = 0;
  for (let i = 1; i < line.length; i++) total += distance(line[i - 1], line[i]);
  if (total < SHORTEST) return [];
  const n = Math.ceil(total / LONGEST);
  const out: Spot[] = [];
  let passed = 0;
  for (let i = 1; i < line.length; i++) {
    const long = distance(line[i - 1], line[i]);
    while (out.length < n && long > 0 && passed + long >= (total * (out.length + 0.5)) / n) {
      const k = ((total * (out.length + 0.5)) / n - passed) / long;
      out.push({
        x: line[i - 1].x + (line[i].x - line[i - 1].x) * k,
        y: line[i - 1].y + (line[i].y - line[i - 1].y) * k,
      });
    }
    passed += long;
  }
  return out;
}
