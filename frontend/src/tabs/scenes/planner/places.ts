/** What to call a spot on the map, and a route between two of them. */
import { metresBetween, type Kind, type Spot } from './geo';

export type Place = Spot & { name: string; region: string | null };

/** Closer than this and a point is at the place itself. */
const NEAR = 350;

function closest(p: Spot, places: Place[]): Place | null {
  let best: Place | null = null;
  let distance = Infinity;
  for (const place of places) {
    const d = metresBetween(p, place);
    if (d < distance) {
      distance = d;
      best = place;
    }
  }
  return best;
}

export function placeAt(p: Spot, places: Place[]): { label: string; region: string } {
  const best = closest(p, places);
  if (best === null) return { label: 'On the map', region: '' };
  const region = best.region ?? '';
  if (metresBetween(p, best) < NEAR) return { label: `Near ${best.name}`, region };
  return { label: region === '' ? 'Out in the open' : region, region };
}

const WORDS: Record<Kind, string> = { Drive: 'drive', Walk: 'walk', Fly: 'flight' };

/** A name nothing else has: "Vice City to Ocean Beach drive", then "… drive 2". */
export function nameFor(kind: Kind, points: Spot[], places: Place[], taken: string[]): string {
  const from = points.length === 0 ? '' : placeAt(points[0], places).region;
  const to = points.length === 0 ? '' : placeAt(points[points.length - 1], places).region;
  const where = from === '' || to === '' || from === to ? from || to || 'Map' : `${from} to ${to}`;
  const name = `${where} ${WORDS[kind]}`;
  // Scene files can't differ by capitals alone.
  const used = new Set(taken.map(t => t.toLowerCase()));
  if (!used.has(name.toLowerCase())) return name;
  for (let n = 2; ; n++) if (!used.has(`${name} ${n}`.toLowerCase())) return `${name} ${n}`;
}
