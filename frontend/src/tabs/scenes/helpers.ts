/**
 * Pure display helpers for the Scenes tab, split out of `Scenes.tsx` so the
 * sibling card/row components can import them without a circular dependency
 * back into the tab file. `Scenes.tsx` re-exports `densBars` and
 * `vehicleKeyHex` so the existing unit tests keep importing them from there.
 */
import type { SceneState } from '../../lib/api';

/** Number of placeholder density bars per scene row. */
const DENS_BARS = 26;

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

/**
 * Deterministic placeholder density strip. `SceneRow` carries no per-event
 * timestamps, so the bars are derived from a hash of the scene name — stable
 * across renders, different per scene. Heights are percentages of the 22px
 * `.dens` container.
 */
export function densBars(seed: string): number[] {
  let h = 2166136261;
  for (let i = 0; i < seed.length; i++) {
    h = Math.imul(h ^ seed.charCodeAt(i), 16777619);
  }
  const bars: number[] = [];
  for (let i = 0; i < DENS_BARS; i++) {
    h = Math.imul(h ^ (h >>> 15), 2246822507);
    h ^= h >>> 13;
    bars.push(16 + (Math.abs(h) % 85));
  }
  return bars;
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