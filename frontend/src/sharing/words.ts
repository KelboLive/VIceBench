/** What a shared scene is, in words and as a line on the map. */
import type { SharedScene } from '../lib/api';
import { WEATHERS } from '../lib/weather';
import { DRIVE_STYLES } from '../tabs/scenes/helpers';
import { curve, legsOf, lengthOf, toMap, type Spot } from '../tabs/scenes/planner/geo';

/** Finding the way between more places than this takes longer than a look at
 * the picture. They're close enough together by then. */
const MOST_STOPS = 150;

/** The way it goes, in pixels of the map. A route planned on the map only has
 * some of the places it passes, so it's drawn along the roads again. */
export function lineOf(scene: SharedScene): Spot[] {
  const points = scene.path.map(toMap);
  if (points.length < 2) return points;
  if (scene.kind === 'Flight') return scene.smooth ? curve(points, false) : points;
  if (scene.kind === 'Drive' && scene.from_map && points.length <= MOST_STOPS) {
    return legsOf({ kind: 'Drive', points, streets: true, roundTrip: false }).flat();
  }
  return points;
}

export function howFar(line: Spot[]): string | null {
  const metres = lengthOf(line);
  if (metres < 20) return null;
  return metres < 1000 ? `${Math.round(metres / 10) * 10} m` : `${(metres / 1000).toFixed(1)} km`;
}

export const WHAT: Record<SharedScene['kind'], string> = {
  Recording: 'Replays what somebody recorded',
  Drive: 'The game drives it',
  Walk: 'The game walks it',
  Flight: 'The camera flies it',
};

export const weatherOf = (scene: SharedScene): string | null =>
  WEATHERS.find(w => w.id === scene.weather)?.label ?? (scene.weather === '' ? null : scene.weather);

export const styleOf = (scene: SharedScene): string | null =>
  scene.kind === 'Drive' ? (DRIVE_STYLES.find(s => s.value === scene.style)?.label ?? null) : null;

export function sizeOf(bytes: number): string {
  return bytes < 1_000_000 ? `${Math.max(1, Math.round(bytes / 1000))} KB` : `${(bytes / 1_000_000).toFixed(1)} MB`;
}

/** "5.9 km, Sultan, rain." */
export function inShort(scene: SharedScene, far: string | null): string {
  const parts = [
    far,
    scene.kind === 'Drive' || scene.kind === 'Recording' ? scene.vehicle : null,
    scene.kind === 'Walk' ? 'on foot' : null,
    scene.kind === 'Flight' ? 'camera flight' : null,
    weatherOf(scene)?.toLowerCase() ?? null,
  ].filter((part): part is string => part !== null);
  if (parts.length === 0) return '';
  const text = parts.join(', ');
  return `${text[0].toUpperCase()}${text.slice(1)}.`;
}
