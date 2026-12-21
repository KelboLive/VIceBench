/**
 * The static label/blurbs tables for the App settings cards. Split out of
 * `AppSettings.tsx` alongside the row primitives so the tab file owns state and
 * the cards own layout; these are pure data (no store, no api, no JSX).
 */
import type { HudTileId, Runner } from '../../lib/api';

/** The HUD's stat tiles: labels + blurbs for the settings card. The HUD
 * itself renders the same labels (see hud.tsx). */
export const HUD_TILE_META: Record<HudTileId, { label: string; about: string }> = {
  Fps: { label: 'FPS', about: 'The big FPS headline above the frametime graph.' },
  Frame: { label: 'Frame time', about: 'Average frame time in milliseconds.' },
  Cpu: { label: 'CPU', about: "CPU use of 'coming soon'." },
  Vram: { label: 'VRAM', about: 'Video memory used by the selected GPU.' },
  Ram: { label: 'RAM', about: "Memory used by 'coming soon'." },
  Hitches: { label: 'Hitches', about: 'Hitches detected so far in the run.' },
};

/** The two companion plugins, in install order. */
export const PLUGIN_ROWS: { id: 'natives' | 'control'; name: string; blurb: string }[] = [
  {
    id: 'natives',
    name: 'ViceBenchNatives',
    blurb: 'Lets scenes auto-apply their starting position, weather and wanted level.',
  },
  {
    id: 'control',
    name: 'ViceBenchControl',
    blurb: 'Captures and respawns a Kerosene-spawned vehicle. Needs Kerosene.asi next to it.',
  },
];

/** Layer id → display name, mirroring the built-in layers'
 * `LayerDescriptor::display_name` for the contract-check card's headline —
 * the wire carries the id only. The card prefers the runtime `runner.options`
 * display name first; this table is only the built-in fallback when options
 * aren't available, and an unknown id falls back to its raw id at the call
 * site rather than showing `undefined`. */
export const RUNNER_NAMES: Partial<Record<Runner, string>> = {
  vodka: 'VODKA',
  larpmorebetter: 'larp-more-better',
  larpcity: 'LARPCity',
};