/**
 * The Tauri command surface + wire types — the barrel call sites import from.
 *
 * The wire types and command wrappers are GENERATED (frontend/src/lib/
 * api.generated.ts, by tools/gen-api.mjs) and re-exported wholesale below,
 * so they can't drift from the Rust command surface. The one hand-written
 * payload is Telemetry: it's event-only (it never appears in a command
 * signature), so the generator can't scrape it.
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
  suite: SuiteStatus;
}
