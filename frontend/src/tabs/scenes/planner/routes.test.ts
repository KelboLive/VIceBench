import { describe, expect, it } from 'vitest';
import { cutOff, legsOf, lengthOf, metresBetween, nearestRoad, pathOf, type Kind, type Shape, type Spot } from './geo';

/**
 * The map in the game (`vicehook-plugin/route.h`) finds its own way along the
 * roads. This file holds it to the same routes: the plugin's tests read it
 * too. After changing either, run it with `npx vitest run routes -u`.
 */
const FILE = '../../../../../vicehook-plugin/test/routes.txt';

const SPOTS: Record<string, [number, number]> = {
  beach: [2068, 1590],
  north: [2010, 1180],
  causeway: [1980, 1415],
  downtown: [1690, 1590],
  grid: [1740, 1650],
  airport: [1200, 1620],
  country: [1100, 1000],
  keys: [1400, 2600],
  island: [2107, 1811],
};
const at = (name: string): Spot => {
  const [x, y] = SPOTS[name];
  return nearestRoad({ x, y }) ?? { x, y };
};
const shape = (kind: Kind, streets: boolean, roundTrip: boolean, ...names: string[]): Shape => ({
  kind,
  streets,
  roundTrip,
  points: names.map(at),
});
const SHAPES = [
  shape('Drive', true, false, 'beach', 'north'),
  shape('Drive', true, true, 'downtown', 'grid', 'beach'),
  shape('Drive', true, false, 'downtown', 'causeway', 'north'),
  shape('Drive', true, false, 'airport', 'country', 'keys'),
  shape('Drive', true, false, 'keys', 'airport'),
  shape('Drive', true, false, 'beach', 'island'),
  shape('Walk', true, false, 'downtown', 'grid'),
  shape('Walk', false, true, 'downtown', 'grid', 'causeway'),
  shape('Fly', true, false, 'downtown', 'grid', 'beach'),
  shape('Fly', false, true, 'downtown', 'grid', 'beach'),
  shape('Fly', false, false, 'airport', 'country'),
];
const text = (p: Spot) => `${p.x.toFixed(2)},${p.y.toFixed(2)}`;
const row = (s: Shape) =>
  [
    `${s.kind} ${s.streets ? 1 : 0} ${s.roundTrip ? 1 : 0} ${cutOff(s)}`,
    // In full: a rounded start could be nearer another road.
    s.points.map(p => `${p.x},${p.y}`).join(' '),
    pathOf(s).map(text).join(' '),
  ].join('|');

describe('the way along the roads', () => {
  it('is the one the plugin finds', async () => {
    await expect(SHAPES.map(row).join('\n') + '\n').toMatchFileSnapshot(FILE);
  });

  it('goes over a causeway rather than round the bay', () => {
    const [line] = legsOf(shape('Drive', true, false, 'downtown', 'causeway'));
    expect(lengthOf(line)).toBeLessThan(metresBetween(at('downtown'), at('causeway')) * 1.6);
  });

  it('says which point no road leads to', () => {
    expect(cutOff(shape('Drive', true, false, 'downtown', 'beach', 'island'))).toBe(2);
    expect(cutOff(shape('Fly', false, false, 'downtown', 'island'))).toBe(-1);
  });

  it('never sends the driver to a junction, or to two places in one spot', () => {
    const drive = shape('Drive', true, false, 'airport', 'downtown', 'beach');
    const path = pathOf(drive);
    for (let i = 1; i < path.length; i++) {
      const apart = Math.hypot(path[i].x - path[i - 1].x, path[i].y - path[i - 1].y);
      expect(apart).toBeGreaterThan(40);
      expect(apart).toBeLessThan(500);
    }
  });

  it('carries on through a stop instead of turning round on it', () => {
    // A stop in the middle of a street, with somewhere behind it to go next.
    const there = at('grid');
    const ways = legsOf({ kind: 'Drive', streets: true, roundTrip: false, points: [at('beach'), there, at('beach')] });
    const arriving = ways[0][ways[0].length - 2];
    const leaving = ways[1][1];
    const into = { x: there.x - arriving.x, y: there.y - arriving.y };
    const out = { x: leaving.x - there.x, y: leaving.y - there.y };
    expect(into.x * out.x + into.y * out.y).toBeGreaterThan(0);
  });
});
