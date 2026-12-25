/**
 * Pure display helpers for the Scenes tab, split out of `Scenes.tsx` so the
 * sibling card/row components can import them without a circular dependency
 * back into the tab file. `Scenes.tsx` re-exports `vehicleKeyHex` so the existing unit tests keep importing them from there.
 */
import type { SceneRow, SceneState } from '../../lib/api';
import { fmtClock } from '../../lib/format';

/**
 * Format a captured vehicle model key (decimal string) as hex for display.
 * A malformed key (not a valid integer string) falls back to the raw value
 * instead of throwing during render — the backend validates the key on load,
 * but a hand-edited scene file could still carry garbage, and a throw inside
 * render would take the whole tab down with the ErrorBoundary.
 */
export function vehicleKeyHex(key: string): string {
  try {
    return `0x${BigInt(key).toString(16)}`;
  } catch {
    return key;
  }
}

/** GTA's own cap: five stars, never six. */
const MAX_WANTED_STARS = 5;

/**
 * Format a captured wanted level (0-5) as stars for display — filled stars
 * for the captured level, hollow for the rest, same "always show the full
 * scale" convention a wanted-level HUD uses. Clamped so a hand-edited scene
 * file with an out-of-range value can't render a garbled string.
 */
export function wantedLevelStars(level: number): string {
  const filled = Math.max(0, Math.min(MAX_WANTED_STARS, Math.round(level)));
  return '★'.repeat(filled) + '☆'.repeat(MAX_WANTED_STARS - filled);
}

/** Roughly, for something that hasn't been measured. */
export function aboutLong(seconds: number): string {
  if (seconds < 90) return `about ${Math.max(1, Math.round(seconds))} seconds`;
  return `about ${Math.round(seconds / 60)} minutes`;
}

/** The ways the game can drive a route. */
export const DRIVE_STYLES = [
  { value: 'Calm', label: 'Calm, obeys the lights' },
  { value: 'Fast', label: 'Fast, around traffic' },
  { value: 'Getaway', label: 'Getaway, no rules' },
];

/** What a benchmark of this scene does, and how long that takes. */
export function sceneLine(
  scene: Pick<SceneRow, 'event_count' | 'cam_waypoint_count' | 'waypoint_count' | 'on_foot' | 'duration_s'>,
): string {
  const what =
    scene.event_count > 0
      ? 'Replays what you recorded'
      : scene.cam_waypoint_count > 0
        ? `Camera flight, ${scene.cam_waypoint_count} stops`
        : scene.waypoint_count > 0
          ? scene.on_foot
            ? 'The game walks a route'
            : 'The game drives a route'
          : 'Stands still';
  return scene.duration_s > 0 ? `${what}, ${fmtClock(scene.duration_s)}` : what;
}

/**
 * Whether a captured scene state carries a vehicle at all — a captured model
 * key or a non-blank authored name. Mirrors the `has_vehicle` half of the
 * backend's `checkpoint::vehicle_needs_kerosene` exactly (same two fields,
 * same blank-name handling); kept in sync by `vehicle_needs_kerosene`'s own
 * Rust test cases, which this file's tests re-run against this function.
 */
export function sceneHasVehicle(state: SceneState): boolean {
  return (
    state.vehicle_model_key !== null ||
    (state.vehicle_name !== null && state.vehicle_name.trim() !== '')
  );
}

/**
 * Whether a pending scene's captured state needs the Kerosene addon to spawn
 * its vehicle — a vehicle is captured ([`sceneHasVehicle`]) and no addon
 * folder is configured (`hasKerosene`, the same `kerosene_addon_dir !== null`
 * check `Scenes.tsx` already derives for capture-gating). The pending card has
 * no persisted `SceneRow` yet to carry the backend's own
 * `vehicle_needs_kerosene` flag, so this recomputes the same fact from the
 * two pieces the card already has, live as the author edits — see
 * `checkpoint::vehicle_needs_kerosene`'s doc comment for why it's the real
 * dependency, not a declared string.
 */
export function pendingSceneNeedsKerosene(
  state: SceneState | null,
  hasKerosene: boolean,
): boolean {
  return state !== null && sceneHasVehicle(state) && !hasKerosene;
}

/**
 * Whether a comma-separated `Requires` draft already names `term`
 * (case-insensitive, trimmed per entry) — so the Kerosene suggestion doesn't
 * nag once the author has already typed it in any casing or alongside other
 * entries.
 */
export function requiresMentions(requires: string, term: string): boolean {
  const needle = term.trim().toLowerCase();
  return requires
    .split(',')
    .map(s => s.trim().toLowerCase())
    .includes(needle);
}

/**
 * Appends `term` to a comma-separated `Requires` draft, joining on the
 * existing list instead of overwriting it. Blank drafts (including
 * whitespace-only ones left by a prior comma) become just `term`.
 */
export function appendRequires(requires: string, term: string): string {
  const trimmed = requires.trim();
  return trimmed === '' ? term : `${trimmed}, ${term}`;
}
/** Whether any of these has `search` in it. */
export function matches(search: string, texts: (string | null)[]): boolean {
  const wanted = search.trim().toLowerCase();
  return wanted === '' || texts.some(text => text !== null && text.toLowerCase().includes(wanted));
}

/** How many rows each group has, by name. */
export function countBy<T>(rows: T[], groupOf: (row: T) => string, label = (group: string) => group): [string, number][] {
  const counts = new Map<string, number>();
  for (const row of rows) counts.set(groupOf(row), (counts.get(groupOf(row)) ?? 0) + 1);
  return [...counts].sort((a, b) => label(a[0]).localeCompare(label(b[0])));
}
