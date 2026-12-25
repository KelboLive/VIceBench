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
  Low1Pct: {
    label: '1% low',
    about: 'The slowest 1% of frames so far this run, averaged — recomputed live, not just at the end.',
  },
  Low01Pct: {
    label: '0.1% low',
    about: 'The slowest 0.1% of frames so far this run — a harsher cut than the 1% low, same live treatment.',
  },
  Frame: { label: 'Frame time', about: 'Average frame time in milliseconds.' },
  Cpu: { label: 'CPU', about: 'CPU use of the game.' },
  Vram: { label: 'VRAM', about: 'Video memory used by the selected GPU.' },
  Gpu: {
    label: 'GPU',
    about:
      'NVIDIA-only GPU utilization and temperature, read through NVML. Shows "n/a" without an NVIDIA GPU or driver, or if a reading failed.',
  },
  Ram: { label: 'RAM', about: 'Memory used by the game.' },
  Hitches: { label: 'Stutters', about: 'Stutters detected so far in the run.' },
  Freecam: {
    label: 'Freecam',
    about:
      'Live freecam-authoring status — waypoint count, last leg duration, and (expanded) the current ease and hotkeys. Only shows anything while a freecam flythrough is being authored.',
  },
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
  vodka: 'VODKA Continued',
  larpmorebetter: 'larp-more-better',
  larpcity: 'LARPCity',
  darner: 'Darner',
};