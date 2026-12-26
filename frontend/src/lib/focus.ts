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
  setup: 'setup',
} as const;

/** Rows inside the Paths card that can be deep-linked to. */
export const FOCUS_ROWS = {
  vodka: 'vodka',
  larpMoreBetter: 'larp-more-better',
  larpCity: 'larp',
  natives: 'natives',
  kerosene: 'kerosene',
} as const;

/** Asks the setup card for the check itself. */
export const RUN_THE_CHECK = 'run';

/** Rows inside the Companion plugins card that can be deep-linked to. */
export const FOCUS_PLUGIN_ROWS = {
  natives: 'plugin-natives',
  control: 'plugin-control',
  kerosene: 'plugin-kerosene',
  presentmon: 'presentmon',
} as const;

export type FocusCard = (typeof FOCUS_CARDS)[keyof typeof FOCUS_CARDS];
export type FocusRow =
  | (typeof FOCUS_ROWS)[keyof typeof FOCUS_ROWS]
  | (typeof FOCUS_PLUGIN_ROWS)[keyof typeof FOCUS_PLUGIN_ROWS]
  /** Dynamic folder row for a runtime-registered layer (`layerRow`). */
  | `layer:${string}`;

/**
 * The Paths row a layer's folder lives in. Multi-layer safe: each built-in
 * layer has its dedicated row and every runtime layer gets a stable
 * `layer:<id>` row (`PathsCard` renders it from `runner.options`), so a link
 * always points at the folder the context actually needs (the scene's layer,
 * the active layer, …) rather than a fixed one — including for layers loaded
 * from `layers.json`.
 */
export function layerRow(runner: Runner): FocusRow {
  switch (runner) {
    case 'vodka':
      return FOCUS_ROWS.vodka;
    case 'larpmorebetter':
      return FOCUS_ROWS.larpMoreBetter;
    case 'larpcity':
      return FOCUS_ROWS.larpCity;
    default:
      return `layer:${runner}`;
  }
}