import { describe, expect, it } from 'vitest';
import {
  along,
  alongRoads,
  curve,
  evenly,
  legsOf,
  lengthOf,
  metresBetween,
  nearestRoad,
  pathOf,
  toGame,
  toMap,
  type Spot,
} from './geo';

const spots = (...xy: number[][]): Spot[] => xy.map(([x, y]) => ({ x, y }));
/** Two places on roads, some 2.5 km apart. */
const A = nearestRoad({ x: 2068, y: 1590 })!;
const B = nearestRoad({ x: 2010, y: 1180 })!;

describe('the map', () => {
  it('turns a click into a place in the game and back', () => {
    expect(toGame({ x: 1800, y: 1650 })).toEqual({ x: 0, y: 0 });
    const back = toMap(toGame({ x: 123, y: 456 }));
    expect(back.x).toBeCloseTo(123);
    expect(back.y).toBeCloseTo(456);
  });

  it('finds the road beside a click, and none out at sea', () => {
    expect(A).not.toBeNull();
    expect(metresBetween(A, { x: 2068, y: 1590 })).toBeLessThanOrEqual(130);
    expect(nearestRoad({ x: 5, y: 5 })).toBeNull();
  });
});

describe('lines', () => {
  it('follows roads from one place to the other', () => {
    const line = alongRoads(A, B);
    expect(line[0]).toEqual(A);
    expect(line[line.length - 1]).toEqual(B);
    expect(lengthOf(line)).toBeGreaterThan(metresBetween(A, B));
    expect(lengthOf(line)).toBeLessThan(metresBetween(A, B) * 3);
    const onRoad = line.filter(p => nearestRoad(p) !== null).length;
    expect(onRoad / line.length).toBeGreaterThan(0.95);
  });

  it('survives two points in one place', () => {
    expect(lengthOf(alongRoads(A, A))).toBe(0);
    expect(evenly([A, A], 100)).toEqual([A]);
  });

  it('curves through every point and closes a round trip', () => {
    const points = spots([0, 0], [100, 0], [100, 100]);
    for (const closed of [false, true]) {
      const line = curve(points, closed);
      for (const p of points) expect(line).toContainEqual(p);
      expect(line[line.length - 1]).toEqual(closed ? points[0] : points[2]);
      expect(line.every(p => Number.isFinite(p.x) && Number.isFinite(p.y))).toBe(true);
    }
  });

  it('spaces places evenly', () => {
    const out = evenly(spots([0, 0], [50, 0], [50, 50]), 100);
    expect(out).toHaveLength(7); // 600 m
    for (let i = 1; i < out.length; i++) expect(metresBetween(out[i - 1], out[i])).toBeLessThanOrEqual(100.001);
    expect(out[out.length - 1]).toEqual({ x: 50, y: 50 });
  });

  it('knows where a preview is and which way it faces', () => {
    const line = spots([0, 0], [10, 0], [10, 10]);
    expect(along(line, 0.25)).toMatchObject({ x: 5, y: 0, turn: 90 });
    expect(along(line, 1)).toMatchObject({ x: 10, y: 10, turn: 180 });
  });
});

describe('what gets saved', () => {
  it('has nothing for a single point', () => {
    expect(pathOf({ kind: 'Drive', points: [A], streets: true, roundTrip: true })).toEqual([]);
  });

  it('starts and ends where the drive does, with places on the way', () => {
    const path = pathOf({ kind: 'Drive', points: [A, B], streets: true, roundTrip: false });
    expect(path[0]).toEqual(toGame(A));
    expect(path[path.length - 1]).toEqual(toGame(B));
    expect(path.length).toBeGreaterThan(5);
  });

  it('brings a round trip home', () => {
    const shape = { kind: 'Drive' as const, points: [A, B], streets: true, roundTrip: true };
    expect(legsOf(shape)).toHaveLength(2);
    const path = pathOf(shape);
    expect(path[path.length - 1]).toEqual(path[0]);
  });

  it('leaves the way between two places to the game when walking off the streets', () => {
    expect(pathOf({ kind: 'Walk', points: [A, B], streets: false, roundTrip: false })).toHaveLength(2);
    expect(pathOf({ kind: 'Walk', points: [A, B], streets: true, roundTrip: false }).length).toBeGreaterThan(40);
  });

  it('never asks for more flight stops than can be measured', () => {
    const across = spots([0, 0], [2400, 0], [2400, 3100]);
    const path = pathOf({ kind: 'Fly', points: across, streets: false, roundTrip: false });
    expect(path.length).toBeLessThanOrEqual(121);
    const loop = pathOf({ kind: 'Fly', points: across, streets: false, roundTrip: true });
    expect(loop[loop.length - 1]).not.toEqual(loop[0]);
  });
});
