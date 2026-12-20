/**
 * Pure display helpers for the Scenes tab, split out of `Scenes.tsx` so the
 * sibling card/row components can import them without a circular dependency
 * back into the tab file. `Scenes.tsx` re-exports `densBars` and
 * `vehicleKeyHex` so the existing unit tests keep importing them from there.
 */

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