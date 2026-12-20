/**
 * Shared domain types that cross the Tauri boundary but aren't part of the
 * command surface itself. Mirrors the Rust structs one-for-one.
 */

/**
 * What used to be a manual "teleport here, set this weather, clear your
 * stars" checklist, captured once and reapplied automatically by the
 * companion plugin. Mirrors `input_macro::SceneState`.
 */
export interface SceneState {
  x: number;
  y: number;
  z: number;
  heading: number;
  /** A weather type id from the game's own weather list; empty leaves it alone. */
  weather: string;
  weather_frozen: boolean;
  clear_wanted_level: boolean;
  /**
   * 64-bit model key of a vehicle to spawn; `null` spawns nothing. A decimal
   * string, not a number: the key exceeds JavaScript's safe-integer range, so
   * a bare number would lose its low bits and spawn the wrong vehicle. Only
   * set for a *captured* vehicle — a name-authored scene leaves this `null`
   * and carries `vehicle_name` instead (the backend resolves it at apply time).
   */
  vehicle_model_key: string | null;
  /**
   * Human-readable name of the vehicle to spawn, when authored by name;
   * `null` when the vehicle was captured (key-only) or there is none. The
   * backend resolves this through the verified catalog when the scene runs.
   */
  vehicle_name: string | null;
  /** 32-bit hash of a weapon to re-equip; `null` gives nothing. */
  weapon_hash: number | null;
  /**
   * Human-readable name of the weapon to equip, when authored by name;
   * `null` when the weapon was captured (hash-only) or there is none. The
   * backend resolves this through the verified catalog when the scene runs.
   */
  weapon_name: string | null;
  invincible: boolean;
}

/** Where the frame-time numbers are coming from. Mirrors `metrics::FrameSourceKind`. */
export type FrameSourceKind = 'WindowCaption' | 'PresentMon';

/** Which compatibility layer to benchmark. Mirrors `runner::Runner`
 * (`#[serde(rename_all = "lowercase")]` lowercases the whole variant name, so
 * LarpMoreBetter renders as `"larpmorebetter"` and LARPCity as `"larpcity"` —
 * no underscore). */
export type Runner = 'vodka' | 'larpmorebetter' | 'larpcity';

/** Toast severity. Mirrors `app::MessageKind` (PascalCase serde). */
export type MessageKind = 'Info' | 'Warn' | 'Error';
