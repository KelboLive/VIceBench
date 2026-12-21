/**
 * The deep-link target vocabulary for App settings.
 *
 * WHY this is its own module: the `react-refresh/only-export-components` lint
 * rule wants component files to export components only, and these ids are
 * shared by the SettingsLink component AND by call sites that invoke
 * `focusAppSettings` directly (Toasts, App, Scenes, GameSettings). Keeping the
 * ids here means a typo is a tsc error rather than a silent no-op scroll.
 *
 * App settings renders them as `data-focus-card` / `data-focus-row` attributes;
 * the ids are string-literal unions, so both sides can't drift.
 */
import type { Runner } from './api';

/** Cards in App settings that can be deep-linked to. */
export const FOCUS_CARDS = {
  paths: 'paths',
  runner: 'runner',
  plugins: 'plugins',
  errorlog: 'errorlog',
} as const;

/** Rows inside the Paths card that can be deep-linked to. */
export const FOCUS_ROWS = {
  vodka: 'vodka',
  larpMoreBetter: 'larp-more-better',
  larpCity: 'larp',
  natives: 'natives',
  kerosene: 'kerosene',
} as const;

/** Rows inside the Companion plugins card that can be deep-linked to. */
export const FOCUS_PLUGIN_ROWS = {
  kerosene: 'kerosene',
} as const;

export type FocusCard = (typeof FOCUS_CARDS)[keyof typeof FOCUS_CARDS];
export type FocusRow = (typeof FOCUS_ROWS)[keyof typeof FOCUS_ROWS];

/**
 * The Paths row a layer's folder lives in. Multi-layer safe: each known
 * layer has its own row, so a link always points at the folder the context
 * actually needs (the scene's layer, the active layer, …) rather than a
 * fixed one. `Runner` is an open id (the backend's layer set isn't a closed
 * enum), so a layer with no dedicated row yet returns `null` — the link
 * still opens the Paths card, just without focusing a specific row.
 */
export function layerRow(runner: Runner): FocusRow | null {
  switch (runner) {
    case 'vodka':
      return FOCUS_ROWS.vodka;
    case 'larpmorebetter':
      return FOCUS_ROWS.larpMoreBetter;
    case 'larpcity':
      return FOCUS_ROWS.larpCity;
    default:
      return null;
  }
}