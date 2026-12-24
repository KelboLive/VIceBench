/**
 * The mutable demo state — the `App`-shaped state object the real backend
 * keeps, plus every mutation the IPC handlers and the telemetry pump drive
 * (checkpoint gate, suite queue, recording, message slot, run finish/save).
 * Imports data/history/sim/constants downward; nothing here imports the IPC
 * or install modules, so the cycles stay broken.
 */

import type {
  AbTest,
  ActiveAb,
  AppState,
  AutoApply,
  GraphicsConfig,
  MessageKind,
  OnboardingState,
  PendingSummary,
  RecordingStatus,
  SuiteStatus,
  Toast,
  Watch,
} from '../lib/api';
import { computeDrift } from '../lib/drift';
import { computeVerdict } from '../lib/verdict';
import { IDLE_GAP_MS, TAIL_LEN } from './constants';
import { CONFIG, HARDWARE, RUNNER_INFO, SCENES, SETTINGS_STATE, TEMPLATES } from './data';
import type { DemoPendingCheck, DemoRegistryOverride } from './data';
import { history, makeRecord } from './history';
import { round2 } from './rng';
import { runStatusOf, sceneOf, sim, startRun, type Sim } from './sim';

/** A run finished by a command (Stop), emitted once as `finished_run_id`. */
let pendingFinishedRunId: string | null = null;

/** Read the pending finished-run id and clear it — it fires exactly once. */
export function takePendingFinishedRunId(): string | null {
  const id = pendingFinishedRunId;
  pendingFinishedRunId = null;
  return id;
}

/**
 * Finish the current run: record it (when `save` and there are samples), then
 * idle before the next scene. Mirrors `App::stop_benchmark`'s save path — the
 * record lands in History and `pendingFinishedRunId` fires once (History refresh).
 */
export function finishRun(s: Sim, save: boolean): void {
  // The scene a run is on can be deleted mid-run (`delete_scene` has no busy
  // guard) — with no scene left to stamp the record's identity from, there's
  // nothing sane to save; fall through to the "not saved" path below instead
  // of crashing on a lookup into a scene that's gone.
  const scene = save && s.samples.length > 0 ? sceneOf(s.sceneIndex) : undefined;
  if (save && s.samples.length > 0 && scene !== undefined) {
    const record = makeRecord(
      scene,
      new Date(),
      { samples: s.samples, hitches: s.hitches },
      CONFIG.runner ?? 'vodka',
      // Mirror `App::stop_benchmark`: the record's driver comes from the
      // current driver label — the same source `create_ab_test` pins, so a
      // session's driver pin matches its runs unless the label changes.
      demo.driverLabel.trim() === '' ? null : demo.driverLabel.trim(),
      null,
      // Mirror `App::start_benchmark`'s provenance: the applied override (if
      // any) is stamped on the record's effective settings.
      demo.registryOverride === null
        ? null
        : { sourceUrl: demo.registryOverride.sourceUrl, fetchedAt: demo.registryOverride.fetchedAt },
    );
    // Mirror `App::stop_benchmark`: stamp the record with the active A/B tag,
    // if one is set. Runs started while a session is active get attributed.
    if (demo.activeAb !== null) {
      record.ab_test_id = demo.activeAb.test_id;
      record.arm_id = demo.activeAb.arm_id;
    }
    history.unshift({ record, samples: s.samples, hitches: s.hitches });
    if (history.length > 8) history.pop();
    notify(`Run saved to ${CONFIG.output_dir}\\${record.id}`, 'Info');
    pendingFinishedRunId = record.id;
  } else {
    // The backend's `stop_benchmark(false)` path (suite cancel) — the run
    // ends without a record and says so.
    notify('Benchmark stopped (not saved — no frame data was captured).', 'Warn');
  }
  s.idleUntil = Date.now() + IDLE_GAP_MS;
}

// ── Mutable demo state ──────────────────────────────────────────────────
// The real backend keeps all of this on `App`; the demo mirrors it so the
// mutation commands below actually change what the UI renders (and what the
// telemetry pump reports), instead of being silent no-ops. `selectedScene` is
// user state — the idle auto-cycle advances the RUN's scene (`sim.sceneIndex`)
// but never clobbers this, so a manual pick survives the cycle.

interface DemoState {
  /** Onboarding banner visibility (the inverse of `config.onboarding_dismissed`). */
  onboardingDismissed: boolean;
  selectedScene: number | null;
  selectedTemplate: number | null;
  /** The "in position?" confirm gate. */
  checkpointPending: boolean;
  autoApply: AutoApply | null;
  /** Wall-clock ms deadline of a verified checkpoint's settle window (0 = none).
   * Mirrors `App::checkpoint_settle_until`: while set and the gate is armed, the
   * run auto-starts once this passes (the auto-confirm path). */
  checkpointSettleUntil: number;
  /** Reference-suite state: the queue of scene indices still to run. */
  suiteActive: boolean;
  suiteQueue: number[];
  suiteTotal: number;
  /** The A/B session the active suite belongs to (mirror of
   * `App::ab_suite_test_id`): "Run N×" queues the session's repetitions of
   * its pinned scene, and the completion line is the session's verdict. */
  abSuiteTestId: string | null;
  /** True when the active suite is a run matrix (mirror of
   * `App::suite_is_matrix`): the completion line reads "Run matrix complete"
   * rather than the reference-suite line. */
  suiteIsMatrix: boolean;
  /** True when the active suite is a user-built run queue (mirror of
   * `App::suite_is_custom`): the completion line reads "Run queue complete"
   * rather than the reference-suite line. */
  suiteIsCustom: boolean;
  /** True when the active suite is a settings sweep (mirror of
   * `App::suite_kind` being `Some(SuiteKind::Sweep(_))`): the completion line
   * reads "Settings sweep complete" rather than the reference-suite line. */
  suiteIsSweep: boolean;
  /** True when the active suite is a weather × settings matrix (mirror of
   * `App::suite_kind` being `Some(SuiteKind::WeatherSettingsMatrix(_))`): the
   * completion line names the setting key rather than the reference-suite
   * line. */
  suiteIsWeatherMatrix: boolean;
  /** The setting key a weather × settings matrix suite is varying — only
   * meaningful while `suiteIsWeatherMatrix` is true; carried through to the
   * completion line the same way `Sweep`'s key is on the real backend. */
  weatherMatrixSettingKey: string;
  /** Recording state (`recordingStartedAt` is wall-clock ms; 0 when idle). */
  recordingActive: boolean;
  recordingStartedAt: number;
  /** The pending (unsaved) recorded scene. */
  pending: PendingSummary | null;
  recordingName: string;
  /** Sticky message slot (the toast source), with its 6 s expiry. */
  message: Toast | null;
  messageExpiresAt: number;
  hudEnabled: boolean;
  pluginOverlayOn: boolean;
  buildLabel: string;
  driverLabel: string;
  playing: boolean;
  /** Every persisted A/B session, newest first (mirror `App::ab_store`). */
  abTests: AbTest[];
  /** The session + arm runs started from now on are tagged with, if any. */
  activeAb: ActiveAb | null;
  /** Every persisted regression watch, newest first (mirror `App::watch_store`). */
  watches: Watch[];
  /** The applied runtime registry override (mirror of the backend's persisted
   * override store); null = the vendored registry is in effect. */
  registryOverride: DemoRegistryOverride | null;
  /** The last checked registry diff awaiting review (mirror of the backend's
   * pending-check cache); null = nothing checked yet. */
  pendingCheck: DemoPendingCheck | null;
}

export const demo: DemoState = {
  onboardingDismissed: false,
  selectedScene: 0,
  selectedTemplate: null,
  checkpointPending: false,
  autoApply: null,
  checkpointSettleUntil: 0,
  suiteActive: false,
  suiteQueue: [],
  suiteTotal: TEMPLATES.length,
  abSuiteTestId: null,
  suiteIsMatrix: false,
  suiteIsCustom: false,
  suiteIsSweep: false,
  suiteIsWeatherMatrix: false,
  weatherMatrixSettingKey: '',
  recordingActive: false,
  recordingStartedAt: 0,
  pending: null,
  recordingName: '',
  message: null,
  messageExpiresAt: 0,
  hudEnabled: true,
  pluginOverlayOn: false,
  buildLabel: 'v0.4.2',
  driverLabel: 'NVIDIA 566.36',
  playing: false,
  abTests: [],
  activeAb: null,
  watches: [],
  registryOverride: null,
  pendingCheck: null,
};

/** `App::notify` — set the sticky message slot; it expires after 6 s. */
export function notify(text: string, kind: MessageKind): void {
  demo.message = { text, kind };
  demo.messageExpiresAt = Date.now() + 6000;
}

/** The live message slot, clearing it once its 6 s window has passed. */
export function liveMessage(): Toast | null {
  if (demo.message !== null && Date.now() >= demo.messageExpiresAt) {
    demo.message = null;
    demo.messageExpiresAt = 0;
  }
  return demo.message;
}

/** The install folder of the layer in effect (for onboarding step 1). */
function activeRoot(): string | null {
  if (CONFIG.runner === null) return null;
  return CONFIG.layer_roots[CONFIG.runner] ?? null;
}

export function suiteStatus(): SuiteStatus {
  return {
    active: demo.suiteActive,
    remaining: demo.suiteQueue.length,
    total: demo.suiteTotal,
    current_scene:
      demo.suiteActive && demo.selectedScene !== null
        ? SCENES[demo.selectedScene]?.name ?? null
        : null,
    suite_kind_label: !demo.suiteActive
      ? null
      : demo.suiteIsCustom
        ? 'Run queue'
        : demo.suiteIsMatrix
          ? 'Run matrix'
          : demo.suiteIsSweep
            ? 'Settings sweep'
            : demo.abSuiteTestId !== null
              ? 'A/B suite'
              : 'Reference suite',
  };
}

export function recordingStatus(): RecordingStatus {
  if (!demo.recordingActive) return { active: false, elapsed_s: 0, event_count: 0 };
  const elapsedS = (Date.now() - demo.recordingStartedAt) / 1000;
  // One captured event per second — enough to see the counter move without
  // pretending to be a real input stream. Stopping within the first second
  // yields zero events, which is the "No input was captured" path.
  return { active: true, elapsed_s: round2(elapsedS), event_count: Math.floor(elapsedS) };
}

/**
 * The graphics keys the HUD's pills read, projected from the demo's settings
 * values exactly like the backend projects them from `settings_values` — so
 * saving a graphics setting in the demo's Game settings tab lights the HUD
 * pills up live, the same as the real overlay.
 */
export function graphicsConfig(): GraphicsConfig {
  const v = SETTINGS_STATE.values;
  return {
    upscaler: v.upscaler ?? null,
    upscaler_mode: v.upscaler_mode ?? null,
    frame_generation: v.frame_generation ?? null,
    frame_generator: v.frame_generator ?? null,
  };
}

/**
 * The HUD-toggle hotkey's display label, derived from CONFIG.hud_hotkey the
 * way the backend derives it from the resolved key: a set key shows its name,
 * an unset or blank one shows no label (the Rust default ships disabled). The
 * demo has no key parser, so a configured name is shown as-is — the App
 * settings input only ever produces a key name the backend would accept.
 */
function hudHotkeyLabel(): string | null {
  const raw = CONFIG.hud_hotkey;
  if (raw === null) return null;
  const trimmed = raw.trim();
  return trimmed === '' ? null : trimmed;
}

function camWaypointHotkeyLabel(): string | null {
  const raw = CONFIG.cam_waypoint_hotkey;
  if (raw === null) return null;
  const trimmed = raw.trim();
  return trimmed === '' ? null : trimmed;
}

function undoCamWaypointHotkeyLabel(): string | null {
  const raw = CONFIG.undo_cam_waypoint_hotkey;
  if (raw === null) return null;
  const trimmed = raw.trim();
  return trimmed === '' ? null : trimmed;
}

function camWaypointLegIncreaseHotkeyLabel(): string | null {
  const raw = CONFIG.cam_waypoint_leg_increase_hotkey;
  if (raw === null) return null;
  const trimmed = raw.trim();
  return trimmed === '' ? null : trimmed;
}

function camWaypointLegDecreaseHotkeyLabel(): string | null {
  const raw = CONFIG.cam_waypoint_leg_decrease_hotkey;
  if (raw === null) return null;
  const trimmed = raw.trim();
  return trimmed === '' ? null : trimmed;
}

function freecamOverlayDetailHotkeyLabel(): string | null {
  const raw = CONFIG.freecam_overlay_detail_hotkey;
  if (raw === null) return null;
  const trimmed = raw.trim();
  return trimmed === '' ? null : trimmed;
}

// Mirrors the backend's `LEG_NUDGE_STEP_MS`/`MIN_LEG_MS`/`MAX_LEG_MS`
// constants in `commands/scenes.rs` — read-only informational values the
// frontend uses instead of hardcoding a second copy.
const LEG_NUDGE_STEP_MS = 250;
const MIN_LEG_MS = 500;
const MAX_LEG_MS = 30_000;

export function onboardingState(): OnboardingState | null {
  if (demo.onboardingDismissed) return null;
  const layer = RUNNER_INFO.options.find((o) => o.id === CONFIG.runner)?.display_name ?? 'the game';
  // The two folder steps deep-link to the Paths card (the runner's folder row
  // when one is known); plugins lands card-only; scenes/dashboard are whole-tab.
  const folderFocus = { card: 'paths', row: CONFIG.runner } as const;
  const steps = [
    {
      label: `Point VIceBench at your ${layer} folder`,
      done: activeRoot() !== null,
      tab: 'app',
      focus: folderFocus,
    },
    {
      label: 'Install both companion plugins',
      done: CONFIG.vicehook_plugin_dir !== null && CONFIG.kerosene_addon_dir !== null,
      tab: 'app',
      focus: { card: 'plugins', row: null } as const,
    },
    { label: 'Record or install the first scene', done: SCENES.length > 0, tab: 'scenes', focus: null },
    { label: 'Run the first benchmark', done: history.length > 0, tab: 'dashboard', focus: null },
    // The demo has no real disk to scan, so it simulates the game-found step
    // off the layer root (the backend's larp layers collapse the two together;
    // the demo's config always has a root set, so this reads as done).
    { label: 'Find the game folder', done: activeRoot() !== null, tab: 'app', focus: folderFocus },
  ];
  const next = steps.find((s) => !s.done);
  return { steps, next_tab: next ? next.tab : null };
}

/** Whether a benchmark or replay is driving input right now. */
export function runActive(): boolean {
  return sim !== null && sim.idleUntil === 0;
}

/**
 * Arm the "in position?" gate for the selected scene — the checkpointed Start
 * path. Every demo scene declares a starting checkpoint, so every Start pauses
 * here; a scene carrying a captured state reports it as auto-applied (the real
 * backend's plugin round-trip result, resolved instantly in the demo).
 */
export function armCheckpointGate(): void {
  demo.checkpointPending = true;
  const scene = demo.selectedScene !== null ? SCENES[demo.selectedScene] : undefined;
  const applied = Boolean(scene?.scene_state);
  demo.autoApply = applied ? { applied: true, error: null } : null;
  // A verified auto-apply arms the settle window (auto-confirm) instead of
  // waiting on a manual click — mirrors App::checkpoint_finish's Ok(()) arm. A
  // scene with no captured state leaves the manual "in position?" gate.
  demo.checkpointSettleUntil = applied ? Date.now() + CONFIG.checkpoint_settle_s * 1000 : 0;
}

/** Seconds left in a verified checkpoint's settle window, or null when none is
 * pending (manual gate / nothing armed). Saturates at 0, like the backend. */
export function settleRemainingS(): number | null {
  if (!demo.checkpointPending || demo.checkpointSettleUntil === 0) return null;
  return Math.max(0, (demo.checkpointSettleUntil - Date.now()) / 1000);
}

/**
 * Advance the reference suite to its next queued scene — mirrors
 * `App::advance_suite_if_active`: pop the queue, select the scene, and arm the
 * confirm gate when it declares a checkpoint (every demo scene does, so every
 * hop pauses for positioning between scenes). An empty queue ends the suite.
 */
export function advanceSuite(): void {
  if (!demo.suiteActive) return;
  const next = demo.suiteQueue.shift();
  if (next === undefined) {
    demo.suiteActive = false;
    demo.suiteTotal = 0;
    // An A/B suite ends with the session's verdict rather than the
    // reference-suite line: compute it from the runs tagged with the session
    // and notify its summary. When the verdict isn't ready yet (deltas still
    // InsufficientData), say what's missing instead of pretending a call
    // exists. A run matrix ends with its own completion line.
    const testId = demo.abSuiteTestId;
    const wasMatrix = demo.suiteIsMatrix;
    const wasCustom = demo.suiteIsCustom;
    const wasSweep = demo.suiteIsSweep;
    const wasWeatherMatrix = demo.suiteIsWeatherMatrix;
    const weatherMatrixKey = demo.weatherMatrixSettingKey;
    demo.abSuiteTestId = null;
    demo.suiteIsMatrix = false;
    demo.suiteIsCustom = false;
    demo.suiteIsSweep = false;
    demo.suiteIsWeatherMatrix = false;
    demo.weatherMatrixSettingKey = '';
    if (testId !== null) {
      notifyAbSuiteVerdict(testId);
    } else if (wasMatrix) {
      notify('Run matrix complete — every pass recorded in History.', 'Info');
    } else if (wasCustom) {
      notify('Run queue complete — every queued run recorded in History.', 'Info');
    } else if (wasSweep) {
      notify('Settings sweep complete — every value recorded in History.', 'Info');
    } else if (wasWeatherMatrix) {
      notify(
        `Weather × "${weatherMatrixKey}" matrix complete — every weather/value pass recorded in History.`,
        'Info',
      );
    } else {
      notify('Reference suite complete — all reference scenes recorded in History.', 'Info');
    }
    return;
  }
  demo.selectedScene = next;
  const scene = SCENES[next];
  if (scene !== undefined && scene.starting_checkpoint.trim() !== '') {
    armCheckpointGate();
    return;
  }
  startRun(next, 0, 5000 + next);
  notify('Benchmark started.', 'Info');
}

/**
 * The completion line for an A/B suite — mirrors
 * `App::notify_ab_suite_verdict`: computes the session's verdict from the
 * runs tagged with it and notifies its summary; when the verdict isn't ready
 * yet (any delta still InsufficientData), the notify says how many runs are
 * still missing.
 */
function notifyAbSuiteVerdict(testId: string): void {
  const test = demo.abTests.find((t) => t.id === testId);
  if (test === undefined) {
    notify(
      `A/B suite complete — session ${testId} no longer exists; the runs are saved in History.`,
      'Warn',
    );
    return;
  }
  const verdict = computeVerdict(test, history.map((e) => e.record));
  if (verdict.deltas.some((d) => d.call === 'InsufficientData')) {
    const missing = verdict.arms
      .filter((a) => a.below_repetitions)
      .map((a) => `${a.label} (${a.run_count}/${test.repetitions})`);
    notify(
      `A/B suite complete — not enough runs for a call yet (${missing.join(', ')}). The verdict will fill in as you collect the rest.`,
      'Warn',
    );
    return;
  }
  notify(verdict.summary, 'Info');
}

export function buildState(): AppState {
  const s = sim;
  const tailSamples = s ? s.samples.slice(-TAIL_LEN) : [];
  const tailHitches = s ? s.hitches.slice(-TAIL_LEN) : [];
  return {
    config: CONFIG,
    setup_waiting: false,
    hardware: HARDWARE,
    runner: RUNNER_INFO,
    scenes: SCENES,
    selected_scene: demo.selectedScene,
    recording_name: demo.recordingName,
    pending: demo.pending,
    selected_template: demo.selectedTemplate,
    templates: TEMPLATES,
    history: history.map((e) => e.record),
    ab_tests: demo.abTests,
    // The demo has no real ab.json persistence to fail reading, so there's
    // never an unreadable entry to report.
    ab_tests_unreadable: 0,
    // The demo has no real watch.json persistence to fail reading, so there's
    // never an unreadable entry to report.
    watches: demo.watches,
    watches_unreadable: 0,
    // Drift is computed fresh from the watch list + history every snapshot,
    // like the backend's snapshot() — no separate cache to keep in sync.
    drift: demo.watches.map((w) => computeDrift(w, history.map((e) => e.record))),
    active_ab: demo.activeAb,
    settings: SETTINGS_STATE,
    onboarding: onboardingState(),
    suite: suiteStatus(),
    checkpoint_pending: demo.checkpointPending,
    auto_apply: demo.autoApply,
    checkpoint_settle_remaining_s: settleRemainingS(),
    creator_relaunch: null,
    creator_relaunch_cold_launch: false,
    run: runStatusOf(s),
    run_tail: { samples: tailSamples, hitches: tailHitches },
    recording: recordingStatus(),
    playing: demo.playing,
    attached: true,
    frame_source: 'PresentMon',
    frame_time_column_missing: false,
    hotkey_label: 'Slash',
    // Derived from CONFIG.hud_hotkey (null by default, mirroring the Rust
    // default) — see hudHotkeyLabel().
    hud_hotkey_label: hudHotkeyLabel(),
    cam_waypoint_hotkey_label: camWaypointHotkeyLabel(),
    undo_cam_waypoint_hotkey_label: undoCamWaypointHotkeyLabel(),
    cam_waypoint_leg_increase_hotkey_label: camWaypointLegIncreaseHotkeyLabel(),
    cam_waypoint_leg_decrease_hotkey_label: camWaypointLegDecreaseHotkeyLabel(),
    freecam_overlay_detail_hotkey_label: freecamOverlayDetailHotkeyLabel(),
    leg_nudge_step_ms: LEG_NUDGE_STEP_MS,
    min_leg_ms: MIN_LEG_MS,
    max_leg_ms: MAX_LEG_MS,
    listener_error: null,
    playback_error: null,
    hud_enabled: demo.hudEnabled,
    plugin_overlay_on: demo.pluginOverlayOn,
    build_label: demo.buildLabel,
    driver_label: demo.driverLabel,
    message: liveMessage(),
    // The demo has no backend error log to mirror — always zero, so the
    // toast-on-new-entries logic in state.tsx simply never fires here.
    error_log_count: 0,
  };
}