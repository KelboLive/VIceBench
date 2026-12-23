/**
 * The Tauri command surface + wire types — the barrel call sites import from.
 *
 * The wire types and command wrappers are GENERATED (frontend/src/lib/
 * api.generated.ts, by tools/gen-api.mjs) and re-exported wholesale below,
 * so they can't drift from the Rust command surface. The hand-written
 * payloads are Telemetry and GraphicsConfig: both are event-only (they never
 * appear in a command signature), so the generator can't scrape them.
 *
 * Edit the Rust side (or the override maps at the top of tools/gen-api.mjs),
 * then run `node tools/gen-api.mjs` — never edit api.generated.ts by hand.
 * CI runs `node tools/gen-api.mjs --check` and fails on drift.
 */
import type {
  AutoApply,
  CreatorRunPhase,
  Hitch,
  OnboardingState,
  PendingSummary,
  RecordingStatus,
  RunStatus,
  Snapshot,
  SuiteStatus,
  Toast,
} from './api.generated';

export * from './api.generated';

/** One batch of everything the frontend needs to redraw. */
export interface Telemetry {
  attached: boolean;
  run: RunStatus | null;
  /** The most recent sample ever polled this session — sticky. */
  latest: Snapshot | null;
  /** Samples produced since the previous batch (empty when idle). */
  new_samples: Snapshot[];
  /** Hitches detected since the previous batch (empty when idle). */
  new_hitches: Hitch[];
  recording: RecordingStatus;
  /** Whether a scene-preview playback is currently running. */
  playing: boolean;
  pending: PendingSummary | null;
  /** A one-shot toast, only when the app's message slot changed. */
  toast: Toast | null;
  onboarding: OnboardingState | null;
  /** Set once when a benchmark run was saved, so History refreshes once. */
  finished_run_id: string | null;
  checkpoint_pending: boolean;
  auto_apply: AutoApply | null;
  /** Seconds left in a verified checkpoint's settle window (auto-confirm
   * countdown), or null when no settle is pending. */
  checkpoint_settle_remaining_s: number | null;
  /** Where a creator-settings relaunch is in its lifecycle, while one is in
   * flight — the Dashboard's relaunch banner keeps up across the gap. Null
   * when no relaunch is pending. */
  creator_relaunch: CreatorRunPhase | null;
  /** True while `creator_relaunch` is pending and nothing was attached when
   * it was armed (a cold boot, not a relaunch into an already-warm engine) —
   * picks the Dashboard banner's cold-start-aware copy. */
  creator_relaunch_cold_launch: boolean;
  suite: SuiteStatus;
  /** The graphics settings the game launches with, projected from the cached
   * settings.ini overrides. `null` means the key isn't in settings.ini — the
   * game's own default. The HUD renders these as two pills; this is the
   * configured state, not runtime-verified. */
  graphics: GraphicsConfig;
  /** How many entries the backend error log has recorded this process run.
   * Compare against the last-seen value (from the previous batch, or
   * `AppState.error_log_count` on mount) to toast newly-logged entries that
   * never went through the `toast` field above. */
  error_log_count: number;
}

/** The four graphics keys the HUD's pills read — raw registry choice tokens
 * (`off`/`dlss`/`fsr`/`xess`, `native`/`quality`/…, `off`/`2x`/`3x`/`4x`,
 * `dlss`/`fsr`/`xess`). The display mapping lives in hud.tsx. */
export interface GraphicsConfig {
  upscaler: string | null;
  upscaler_mode: string | null;
  frame_generation: string | null;
  frame_generator: string | null;
}
