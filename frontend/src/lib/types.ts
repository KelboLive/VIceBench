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
  /**
   * The `source_id` of the location-catalog row this scene's (x, y) was
   * stamped from, when authored by picking a catalog location rather than a
   * live Capture Position; `null` for a captured (or never-set) position.
   * Never read by the apply path — carried only so a run's outcome can
   * promote the catalog location's own status (see `location_confirmations`).
   * Cleared whenever the position is re-captured by hand.
   */
  location_catalog_id: string | null;
  /** x and y were clicked on the map: there's no height, and the game finds
   * the road or the ground there. */
  from_map?: boolean;
  /** A weather type id from the game's own weather list; empty leaves it alone. */
  weather: string;
  weather_frozen: boolean;
  clear_wanted_level: boolean;
  /**
   * A specific captured wanted level (0-5 stars), or `null` when this scene
   * only carries the older `clear_wanted_level` on/off toggle — every scene
   * saved before this field existed, and any scene that never captured a
   * specific level. `apply_scene_state` falls back to that toggle whenever
   * this is `null`, so old scenes apply exactly as they always have.
   */
  captured_wanted_level: number | null;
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

/** Which compatibility layer to benchmark. Mirrors `runner::LayerId` — an
 * open id, not a closed set: the backend looks it up against a runtime
 * layer registry rather than matching a fixed enum, so a layer the
 * frontend doesn't know about is still a valid `Runner` (it just won't get
 * any layer-specific display name, icon, etc. until the frontend adds one).
 * The three layers this frontend does know about — `"vodka"`,
 * `"larpmorebetter"`, `"larpcity"` — are the backend's `LayerId`'s own wire
 * tokens (its serde impl serializes the bare id string, matching the old
 * closed enum's `#[serde(rename_all = "lowercase")]` wire shape exactly). */
export type Runner = string;

/** Toast severity. Mirrors `app::MessageKind` (PascalCase serde). */
export type MessageKind = 'Info' | 'Warn' | 'Error';
