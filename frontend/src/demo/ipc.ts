/**
 * The telemetry pump and the IPC mock — the fake `window.__TAURI_INTERNALS__`
 * surface: the listener/callback registries, the batch pump that drives the UI
 * on its own, and the `invoke` command handlers mirroring the real backend's
 * `commands.rs`. Imports state/sim/history/data downward; nothing here imports
 * the install module, so the cycles stay broken.
 */

import type {
  AbArm,
  AbAxis,
  AbTest,
  CamWaypointRow,
  Hitch,
  RunDetail,
  Runner,
  ScenePlan,
  SceneState,
  Snapshot,
  Telemetry,
  Toast,
  Watch,
} from '../lib/api';
import { assessRepeatability } from '../lib/repeatability';
import { computeVerdict, sceneIdentitiesMatch } from '../lib/verdict';
import { BATCH_MS } from './constants';
import {
  ADAPTERS,
  CONFIG,
  CONTRACT_CHECK,
  HARDWARE,
  LOCATION_CATALOG,
  RUNNER_INFO,
  SCENES,
  SETTINGS_REGISTRY,
  SETTINGS_STATE,
  TEMPLATES,
  VEHICLE_CATALOG,
  WEAPON_CATALOG,
  demoContentHash,
  demoCreatorSettings,
  demoRegistryCheck,
  demoSceneFingerprint,
  defaultSceneState,
  sanitizeFilename,
} from './data';
import { history, setHistory } from './history';
import { computeSegments } from './series';
import { isValidAbId, makeAbId, makeWatchId, toLocalRfc3339 } from './runid';
import { clamp, round1 } from './rng';
import { FREE_DRIVE, advanceSamples, runStatusOf, sceneOf, sim, startRun } from './sim';
import {
  advanceSuite,
  armCheckpointGate,
  buildState,
  demo,
  finishRun,
  graphicsConfig,
  liveMessage,
  notify,
  onboardingState,
  recordingStatus,
  runActive,
  settleRemainingS,
  suiteStatus,
  takePendingFinishedRunId,
} from './state';

// Mirrors the backend's own constants in `commands/scenes.rs`.
const DEFAULT_CAM_WAYPOINT_LEG_MS = 3_000;
const MIN_LEG_MS = 500;
const MAX_LEG_MS = 30_000;

/**
 * Synthesizes a plausible-looking stop position for the demo's camera-
 * waypoint list — the demo has no real plugin round-trip to capture an
 * actual position from, but the waypoint editor's path diagram and per-leg
 * fields need *something* to render. Walks outward in a loose spiral so
 * consecutive stops land at different, non-overlapping points (a straight
 * line or a tight cluster would make a poor demo of the path diagram), with
 * `yaw` pointed back toward the spiral's center — a plausible "looking at
 * the subject" camera angle, and one that visibly rotates stop to stop so
 * the diagram's direction ticks aren't all identical.
 */
function demoCamWaypointPosition(index: number): { x: number; y: number; z: number; yaw: number } {
  const angle = index * 0.9;
  const radius = 20 + index * 12;
  return {
    x: 1200 + radius * Math.cos(angle),
    y: -2300 + radius * Math.sin(angle),
    z: 12,
    yaw: ((angle * 180) / Math.PI + 180) % 360,
  };
}

/**
 * Rebuilds every stop's own effective leg (the gap to the previous stop,
 * falling back to the default spacing), mirroring the real backend's
 * `renumber_cam_waypoints`/`last_leg_ms` closely enough for the demo's
 * purposes — the demo doesn't track `t_ms` at all, so this only refreshes
 * `last_cam_waypoint_leg_ms`, the one derived value the pending card reads.
 */
function demoLastCamWaypointLegMs(waypoints: CamWaypointRow[]): number | null {
  if (waypoints.length < 2) return null;
  return waypoints[waypoints.length - 1].leg_ms ?? DEFAULT_CAM_WAYPOINT_LEG_MS;
}

let pumpTimer: number | null = null;
let firstBatchTimer: number | null = null;
let firstBatchDone = false;
/** t_ms of the last hitch already emitted, so batches never re-emit one. */
let lastHitchT = -1;
/** The message-slot text already emitted as a one-shot toast (dedup). */
let lastToastText: string | null = null;

/** Seed the hitch dedup cursor (installDemo sets it from the preseeded run). */
export function setLastHitchT(t: number): void {
  lastHitchT = t;
}

// ── Telemetry pump ──────────────────────────────────────────────────────

export function emitToListeners(eventName: string, payload: unknown): void {
  for (const entry of [...listenersByEvent.get(eventName) ?? []]) {
    const cb = callbacks.get(entry.callbackId);
    if (!cb) continue;
    cb.fn({ payload, event: eventName, id: entry.eventId, windowLabel: 'main' });
    if (cb.once) callbacks.delete(entry.callbackId);
  }
}

function emitBatch(): void {
  const now = Date.now();

  // Auto-confirm: a verified checkpoint's settle window just expired — start
  // the measured run on its own (mirrors App::settle_complete_start). A no-op
  // unless the gate is still armed (a confirm/cancel in between disarms it).
  if (demo.checkpointPending && demo.checkpointSettleUntil !== 0 && now >= demo.checkpointSettleUntil) {
    demo.checkpointSettleUntil = 0;
    demo.checkpointPending = false;
    demo.autoApply = null;
    const idx = demo.selectedScene;
    if (idx !== null && idx >= 0 && idx < SCENES.length) {
      startRun(idx, 0, 5001 + idx);
      notify('Benchmark started.', 'Info');
    }
  }

  const s = sim;
  if (!s) return;
  let newSamples: Snapshot[] = [];
  let newHitches: Hitch[] = [];

  if (s.idleUntil !== 0) {
    // While the "in position?" gate is armed, nothing starts on its own — a
    // scene must not begin on top of the confirm prompt. Once it clears, an
    // active suite drives the next scene from its queue; otherwise the idle
    // auto-cycle keeps the demo alive.
    if (now >= s.idleUntil && !demo.checkpointPending) {
      if (demo.suiteActive) {
        advanceSuite();
      } else {
        startRun((s.sceneIndex + 1) % SCENES.length, 0, 5000 + s.sceneIndex);
      }
    }
  } else {
    const elapsedS = (now - s.runStartedAt) / 1000;
    if (elapsedS >= CONFIG.benchmark_duration_s) {
      // Generate the samples due up to now BEFORE finishing, so the run's tail
      // isn't truncated: the real backend's duration-end `stop_benchmark(true)`
      // reads the frame data captured up to the boundary, and the demo's saved
      // record must carry the same final samples. Advance first, then finish.
      newSamples = advanceSamples(s, now);
      newHitches = s.hitches.filter((h) => h.t_ms > lastHitchT);
      if (newHitches.length > 0) lastHitchT = newHitches[newHitches.length - 1].t_ms;
      // The real backend ends a run on duration via `stop_benchmark(true)`,
      // which advances an active suite immediately — mirror that instead of
      // waiting out the idle gap between scenes.
      finishRun(s, true);
      if (demo.suiteActive) advanceSuite();
    } else {
      newSamples = advanceSamples(s, now);
      // Hitches produced since the previous batch: those newer than the
      // last emitted one. Track by t_ms so duplicates never re-emit.
      newHitches = s.hitches.filter((h) => h.t_ms > lastHitchT);
      if (newHitches.length > 0) lastHitchT = newHitches[newHitches.length - 1].t_ms;
    }
  }

  // A finished run — natural duration end or an early Stop — refreshes
  // History exactly once.
  const finishedRunId = takePendingFinishedRunId();

  // The message slot is sticky (~6 s); emit a one-shot toast only when its
  // text changes (the telemetry.rs dedup), re-arming once the slot empties.
  const msg = liveMessage();
  let toast: Toast | null = null;
  if (msg !== null) {
    if (msg.text !== lastToastText) {
      toast = msg;
      lastToastText = msg.text;
    }
  } else {
    lastToastText = null;
  }

  const batch: Telemetry = {
    attached: true,
    run: runStatusOf(sim),
    latest: sim && sim.samples.length > 0 ? sim.samples[sim.samples.length - 1] : null,
    new_samples: newSamples,
    new_hitches: newHitches,
    recording: recordingStatus(),
    playing: demo.playing,
    pending: demo.pending,
    toast,
    onboarding: onboardingState(),
    finished_run_id: finishedRunId,
    checkpoint_pending: demo.checkpointPending,
    auto_apply: demo.autoApply,
    checkpoint_settle_remaining_s: settleRemainingS(),
    creator_relaunch: null,
    creator_relaunch_cold_launch: false,
    suite: suiteStatus(),
    graphics: graphicsConfig(),
    error_log_count: 0,
  };
  emitToListeners('telemetry', batch);
}

export function startPump(): void {
  if (pumpTimer !== null) return;
  pumpTimer = window.setInterval(emitBatch, BATCH_MS);
  firstBatchTimer = window.setTimeout(() => {
    firstBatchTimer = null;
    emitBatch();
  }, 200);
}

/** Stop the pump's timers (the beforeunload guard against leaks). */
export function stopPump(): void {
  if (pumpTimer !== null) window.clearInterval(pumpTimer);
  if (firstBatchTimer !== null) window.clearTimeout(firstBatchTimer);
}

// ── The IPC mock ────────────────────────────────────────────────────────

interface ListenerEntry {
  eventId: number;
  callbackId: number;
}

const listenersByEvent = new Map<string, ListenerEntry[]>();
const callbacks = new Map<number, { fn: (event: unknown) => void; once: boolean }>();
let callbackSeq = 0;
let eventSeq = 0;

/** Register an event callback (the mock's `transformCallback`). */
export function registerCallback(fn: (event: unknown) => void, once = false): number {
  const id = ++callbackSeq;
  callbacks.set(id, { fn, once });
  return id;
}

/** Drop a registered callback (the mock's `unregisterCallback`). */
export function unregisterCallback(id: number): void {
  callbacks.delete(id);
}

/**
 * Contract with the real backend (src-tauri/src/commands.rs), mirrored here:
 *
 * - Error style: a handler that throws becomes a rejected promise (see
 *   installDemo's invoke wrapper), mirroring the backend's `Err(...)`; a guard
 *   that notifies and returns Ok mirrors the backend's warn paths (mid-run
 *   refusals of Start/preview/queue, "pick a scene first"). The frontend
 *   surfaces both as toasts, so the user-visible text matches either way.
 * - Every guard the demo implements is pinned by frontend/src/demo-parity.test.ts.
 * - The default branch throws for commands the demo doesn't mirror, so an
 *   unmirrored command surfaces loudly (a rejected promise → an error toast)
 *   instead of silently looking like success. The deliberate inert
 *   passthroughs — plugin commands and backend commands the demo answers
 *   with the current AppState — are explicit cases, pinned by
 *   frontend/src/demo-parity.test.ts.
 *
 * Known divergences (deliberate; documented at each handler):
 * - set_active_ab throws on an unknown session/arm; the backend notifies
 *   (MessageKind::Error) and returns Ok. Same text, different delivery channel.
 * - rename_scene mirrors the backend's stale-scene and duplicate-name guards
 *   (both throw the backend's Err text) but not its empty-name or busy gates —
 *   those silently no-op (the demo has no run/recording state to gate on).
 * - delete_scene clamps the selection to 0 after the list shrinks; the backend
 *   clears it when the deleted index was selected and decrements past it.
 * - queue_reference_suite queues the three demo scenes standing in for the
 *   reference templates; the backend queues scenes flagged as reference (or
 *   matching a template name exactly) and would refuse them here.
 * - run_ab_session queues the active session's repetitions of its pinned
 *   scene (scene index 0 stands in for the pin); the backend replays the
 *   session's pinned scene by name. Its checkpoint gate stands in for the
 *   backend's in-flight plugin round-trip, which the demo can't represent.
 * - set_runner_pick maps a null (auto-detect) pick to 'vodka'; the backend
 *   stores null.
 */
export function handleInvoke(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    case 'get_state':
      return buildState();
    case 'list_adapters':
      return ADAPTERS;
    case 'pick_folder':
      return 'C:\\Games\\VODKA';
    case 'pick_file':
      return 'C:\\Program Files\\PresentMon\\PresentMon.exe';
    case 'plugin_status':
      // Demo: one plugin installed, one not — exercises both pill states.
      // `install_companion_plugin` is an explicit inert case below.
      return {
        game_dir: 'C:\\Games\\OpenWorld',
        game_dir_source: 'running process',
        natives: {
          installed: true,
          asi_path: 'C:\\Games\\OpenWorld\\mods\\ViceBenchNatives.asi',
        },
        control: {
          installed: false,
          asi_path: 'C:\\Games\\OpenWorld\\mods\\ViceBenchControl.asi',
        },
      };
    case 'kerosene_status':
      // Demo: Kerosene fully installed — the demo represents a complete setup
      // (mod menu loaded, vehicle spawning works). Mirrors the real
      // KeroseneStatus shape; `install_kerosene` is an explicit inert case
      // below.
      return {
        mods_dir: 'C:\\Games\\OpenWorld\\mods',
        installed: true,
        asi_path: 'C:\\Games\\OpenWorld\\mods\\Kerosene.asi',
        dll_installed: true,
        dll_path: 'C:\\Games\\OpenWorld\\xinput1_4.dll',
      };
    case 'presentmon_status':
      // Demo: PresentMon fully installed — mirrors the real PresentMonStatus
      // shape; `install_presentmon` is an explicit inert case below.
      return {
        installed: true,
        exe_path: 'C:\\Program Files\\PresentMon\\PresentMon.exe',
      };
    case 'check_contracts':
      // Demo: the contract-drift diagnostic over the demo's VODKA setup —
      // every pinned contract in place (the complete-setup state the demo
      // represents elsewhere). The report shape lives in data.ts.
      return CONTRACT_CHECK;
    case 'get_run_detail': {
      const id = typeof args.id === 'string' ? args.id : '';
      const entry = history.find((e) => e.record.id === id);
      // Backend: a run not found in history (deleted elsewhere, or a stale
      // id) is Err("That run is no longer in History."), not a substitute.
      if (entry === undefined) {
        throw new Error('That run is no longer in History.');
      }
      const detail: RunDetail = {
        record: entry.record,
        samples: entry.samples,
        hitches: entry.hitches,
        segments: computeSegments(entry.samples, entry.hitches),
        // Phase 5: the demo doesn't simulate a third-party probe writing
        // collector metrics, so a demo run has no collected metrics.
        metrics: [],
        metrics_skipped: 0,
      };
      return detail;
    }
    case 'collector_staging_dir':
      // Phase 5: the demo has no active run writing collector metrics, so the
      // staging dir is null (mirrors the real backend with no run in flight).
      return null;

    // ── Onboarding ─────────────────────────────────────────────────────
    case 'dismiss_onboarding':
      // The banner's ✕ — hidden for good (the real backend persists it;
      // here it only lives for the session).
      demo.onboardingDismissed = true;
      return buildState();
    case 'reopen_onboarding':
      // The re-open affordance — undo the dismissal so the banner comes
      // back (the real backend persists it and suppresses the auto-dismiss
      // tick; here it only lives for the session).
      demo.onboardingDismissed = false;
      return buildState();

    // ── Scenes: selection, rename, delete, templates ───────────────────
    case 'select_scene': {
      const index = typeof args.index === 'number' ? args.index : null;
      demo.selectedScene = index !== null && index >= 0 && index < SCENES.length ? index : null;
      return buildState();
    }
    case 'delete_scene': {
      const index = typeof args.index === 'number' ? args.index : -1;
      if (index >= 0 && index < SCENES.length) SCENES.splice(index, 1);
      // Keep the selection valid after the list shrinks.
      if (demo.selectedScene !== null && demo.selectedScene >= SCENES.length) {
        demo.selectedScene = SCENES.length > 0 ? 0 : null;
      }
      return buildState();
    }
    case 'rename_scene': {
      const oldName = typeof args.oldName === 'string' ? args.oldName : '';
      const newName = typeof args.newName === 'string' ? args.newName.trim() : '';
      if (newName === '') return buildState();
      const scene = SCENES.find((s) => s.name === oldName);
      // Backend: a stale snapshot (scene deleted elsewhere) lands here as
      // "not found" rather than renaming the wrong file.
      if (scene === undefined) {
        throw new Error('That scene is no longer in your scenes folder.');
      }
      // Backend: the new file name must not already exist — checked before
      // the rename, with no exemption for the scene's own current name (a
      // same-name "rename" collides with its own file on disk and errors
      // too). Mirrored here as a collision on the display name, the demo's
      // closest equivalent.
      if (SCENES.some((s) => s.name === newName)) {
        throw new Error(`A scene named ${newName} already exists.`);
      }
      scene.name = newName;
      return buildState();
    }
    case 'select_template': {
      const index = typeof args.index === 'number' ? args.index : null;
      demo.selectedTemplate = index !== null && index >= 0 && index < TEMPLATES.length ? index : null;
      return buildState();
    }

    // ── Recording → pending macro ──────────────────────────────────────
    case 'start_recording':
      // A pending scene waiting on a name/save would be silently overwritten
      // by stop_recording, and a live recording would be thrown away — refuse
      // both, like the real backend.
      if (demo.pending !== null) {
        notify('Finish or discard the pending scene before starting a new recording.', 'Warn');
      } else if (demo.recordingActive) {
        notify('A recording is already in progress — stop it first.', 'Warn');
      } else {
        demo.recordingActive = true;
        // Backdate the start so an immediate stop still yields at least one
        // captured event — the demo's counter is one event per second, and the
        // real backend's stop path never refuses a recording that captured
        // anything (the "No input was captured" warn is the empty-buffer path,
        // pinned by its own test below).
        demo.recordingStartedAt = Date.now() - 1500;
      }
      return buildState();
    case 'stop_recording': {
      if (!demo.recordingActive) return buildState();
      const status = recordingStatus();
      demo.recordingActive = false;
      if (status.event_count === 0) {
        notify('No input was captured — make sure the game (or any window) had focus while recording.', 'Warn');
        return buildState();
      }
      demo.pending = {
        duration_s: status.elapsed_s,
        event_count: status.event_count,
        category: '',
        requires_mods: [],
        starting_checkpoint: '',
        scene_state: null,
        // The demo doesn't model the scout sampler, so a demo recording is
        // never a scout route (0 waypoints). The real backend fills this from
        // the position sampler when the plugin is loaded.
        waypoint_count: 0,
        // An ordinary recording is never a freecam flythrough either — that
        // path goes through start_freecam_scene/add_cam_waypoint instead.
        cam_waypoint_count: 0,
        last_cam_waypoint_leg_ms: null,
        cam_waypoints: [],
        waypoints: [],
      };
      // `apply_selected_template` stamps the selected template's name onto
      // the pending card's name field (and its category/requires).
      const tpl = demo.selectedTemplate !== null ? TEMPLATES[demo.selectedTemplate] : undefined;
      if (tpl !== undefined) {
        demo.recordingName = tpl.name;
        demo.pending.category = tpl.category;
        demo.pending.requires_mods = [...tpl.requires];
      }
      notify('Recording stopped — name and save it here.', 'Info');
      return buildState();
    }
    case 'start_freecam_scene':
      // Same re-entry guard the real backend uses (minus the recorder-only
      // checks, which this path never touches — see start_freecam_scene_inner).
      if (demo.pending !== null) {
        notify('Finish or discard the pending scene before starting a new freecam flythrough.', 'Warn');
      } else {
        demo.pending = {
          duration_s: 0,
          event_count: 0,
          category: 'Freecam',
          requires_mods: [],
          starting_checkpoint: '',
          scene_state: null,
          waypoint_count: 0,
          waypoints: [],
          cam_waypoint_count: 0,
          last_cam_waypoint_leg_ms: null,
          cam_waypoints: [],
        };
        notify('Freecam flythrough started — walk or drive to a spot and add a camera waypoint.', 'Info');
      }
      return buildState();
    case 'add_cam_waypoint':
      if (demo.pending === null) {
        notify('Start a freecam flythrough before adding a camera waypoint.', 'Warn');
      } else {
        const pending = demo.pending;
        pending.cam_waypoints.push({
          ...demoCamWaypointPosition(pending.cam_waypoints.length),
          leg_ms: null,
          label: null,
        });
        pending.cam_waypoint_count = pending.cam_waypoints.length;
        pending.last_cam_waypoint_leg_ms = demoLastCamWaypointLegMs(pending.cam_waypoints);
        notify(`Camera waypoint ${pending.cam_waypoint_count} added.`, 'Info');
      }
      return buildState();
    case 'remove_cam_waypoint': {
      const index = typeof args.index === 'number' ? args.index : -1;
      if (demo.pending !== null && index >= 0 && index < demo.pending.cam_waypoints.length) {
        const pending = demo.pending;
        pending.cam_waypoints.splice(index, 1);
        pending.cam_waypoint_count = pending.cam_waypoints.length;
        pending.last_cam_waypoint_leg_ms = demoLastCamWaypointLegMs(pending.cam_waypoints);
        notify(`Camera waypoint removed — ${pending.cam_waypoint_count} left.`, 'Info');
      }
      return buildState();
    }
    case 'remove_cam_waypoints': {
      // The batch counterpart to remove_cam_waypoint above — one confirm
      // dialog on the frontend side covers however many indices arrive here.
      // Highest-index-first, same reasoning as the real backend's
      // `remove_cam_waypoints_inner`: removing one must not shift the
      // position of another index still waiting to be removed.
      const indices = Array.isArray(args.indices)
        ? [...new Set((args.indices as unknown[]).filter((i): i is number => typeof i === 'number'))].sort(
            (a, b) => b - a,
          )
        : [];
      if (demo.pending === null) {
        notify('No freecam flythrough is being authored.', 'Warn');
        return buildState();
      }
      const pending = demo.pending;
      let removed = 0;
      for (const index of indices) {
        if (index >= 0 && index < pending.cam_waypoints.length) {
          pending.cam_waypoints.splice(index, 1);
          removed += 1;
        }
      }
      if (removed > 0) {
        pending.cam_waypoint_count = pending.cam_waypoints.length;
        pending.last_cam_waypoint_leg_ms = demoLastCamWaypointLegMs(pending.cam_waypoints);
        notify(`${removed} camera waypoint(s) removed — ${pending.cam_waypoint_count} left.`, 'Info');
      }
      return buildState();
    }
    case 'move_cam_waypoint_up': {
      const index = typeof args.index === 'number' ? args.index : -1;
      if (demo.pending !== null && index > 0 && index < demo.pending.cam_waypoints.length) {
        const wp = demo.pending.cam_waypoints;
        [wp[index - 1], wp[index]] = [wp[index], wp[index - 1]];
      }
      return buildState();
    }
    case 'move_cam_waypoint_down': {
      const index = typeof args.index === 'number' ? args.index : -1;
      if (demo.pending !== null && index >= 0 && index < demo.pending.cam_waypoints.length - 1) {
        const wp = demo.pending.cam_waypoints;
        [wp[index], wp[index + 1]] = [wp[index + 1], wp[index]];
      }
      return buildState();
    }
    case 'reorder_cam_waypoints': {
      // The drag-and-drop reorder's wire shape: `newOrder[i]` is the original
      // index of the stop that ends up at position `i` — mirroring the real
      // backend's `reorder_cam_waypoints_inner` exactly, including its
      // refusal when the array isn't a valid permutation of the current list.
      if (demo.pending === null) {
        notify('No freecam flythrough is being authored.', 'Warn');
        return buildState();
      }
      const pending = demo.pending;
      const newOrder = Array.isArray(args.newOrder)
        ? (args.newOrder as unknown[]).filter((i): i is number => typeof i === 'number')
        : [];
      const len = pending.cam_waypoints.length;
      const seen = new Set<number>();
      const valid =
        newOrder.length === len &&
        newOrder.every((i) => {
          const ok = i >= 0 && i < len && !seen.has(i);
          seen.add(i);
          return ok;
        });
      if (!valid) {
        notify("Couldn't reorder the camera waypoints — the new order didn't match the list.", 'Warn');
        return buildState();
      }
      pending.cam_waypoints = newOrder.map((i) => pending.cam_waypoints[i]);
      return buildState();
    }
    case 'set_cam_waypoint_label': {
      const index = typeof args.index === 'number' ? args.index : -1;
      const label = typeof args.label === 'string' ? args.label.trim() : '';
      if (demo.pending !== null && index >= 0 && index < demo.pending.cam_waypoints.length) {
        demo.pending.cam_waypoints[index].label = label === '' ? null : label;
      }
      return buildState();
    }
    case 'jump_cam_waypoint_to': {
      // The demo has no real camera to move — this just confirms the stop
      // exists, the same shape of feedback the real command gives.
      const index = typeof args.index === 'number' ? args.index : -1;
      if (demo.pending === null) {
        notify('No freecam flythrough is being authored.', 'Warn');
      } else if (index >= 0 && index < demo.pending.cam_waypoints.length) {
        notify(`Camera jumped to stop ${index + 1}.`, 'Info');
      }
      return buildState();
    }
    case 'undo_cam_waypoint':
      if (demo.pending !== null && demo.pending.cam_waypoints.length > 0) {
        const pending = demo.pending;
        pending.cam_waypoints.pop();
        pending.cam_waypoint_count = pending.cam_waypoints.length;
        pending.last_cam_waypoint_leg_ms = demoLastCamWaypointLegMs(pending.cam_waypoints);
        notify(`Camera waypoint removed — ${pending.cam_waypoint_count} left.`, 'Info');
      }
      return buildState();
    case 'set_cam_waypoint_leg': {
      const index = typeof args.index === 'number' ? args.index : -1;
      const legMs = typeof args.legMs === 'number' ? args.legMs : NaN;
      if (demo.pending === null) {
        notify('No freecam flythrough is being authored.', 'Warn');
      } else if (index === 0) {
        notify("The first stop has no travel time of its own — it's where the camera starts.", 'Warn');
      } else if (index > 0 && index < demo.pending.cam_waypoints.length && Number.isFinite(legMs)) {
        const pending = demo.pending;
        const clamped = clamp(legMs, MIN_LEG_MS, MAX_LEG_MS);
        pending.cam_waypoints[index].leg_ms = clamped;
        pending.last_cam_waypoint_leg_ms = demoLastCamWaypointLegMs(pending.cam_waypoints);
        notify(`Stop ${index + 1}: ${(clamped / 1000).toFixed(1)}s to reach it.`, 'Info');
      }
      return buildState();
    }
    case 'adjust_last_cam_waypoint_leg': {
      const deltaMs = typeof args.deltaMs === 'number' ? args.deltaMs : 0;
      if (demo.pending === null) {
        notify('No freecam flythrough is being authored.', 'Warn');
      } else if (demo.pending.cam_waypoints.length <= 1) {
        notify(
          'Add a second waypoint before adjusting travel time — the first stop has no travel time of its own.',
          'Warn',
        );
      } else {
        const pending = demo.pending;
        const last = pending.cam_waypoints.length - 1;
        const current = pending.cam_waypoints[last].leg_ms ?? DEFAULT_CAM_WAYPOINT_LEG_MS;
        const clamped = clamp(current + deltaMs, MIN_LEG_MS, MAX_LEG_MS);
        pending.cam_waypoints[last].leg_ms = clamped;
        pending.last_cam_waypoint_leg_ms = clamped;
        notify(`Last leg: ${(clamped / 1000).toFixed(1)}s`, 'Info');
      }
      return buildState();
    }
    case 'generate_route_scene': {
      // "Generate, don't drive": the whole waypoint list arrives in one call
      // (from a script or an agent, not the recorder or the freecam capture
      // loop), so it lands straight in pending — same guard chain as
      // start_freecam_scene above, plus the empty-list refusal
      // generate_route_scene_inner adds.
      if (demo.pending !== null) {
        notify('Finish or discard the pending scene before generating a new route.', 'Warn');
        return buildState();
      }
      const category = typeof args.category === 'string' ? args.category : '';
      const rawWaypoints = Array.isArray(args.waypoints) ? (args.waypoints as unknown[]) : [];
      if (rawWaypoints.length === 0) {
        notify("Can't generate a route with no waypoints.", 'Warn');
        return buildState();
      }
      // The wire shape (`Waypoint`: x/y/z/heading in radians, plus the t_ms
      // the generator used to space them) differs from the scene-side
      // `RouteWaypointRow` (x/y/z/heading_deg) a saved scene carries — convert
      // here so `demo.pending.waypoints` actually matches its own
      // `waypoint_count` once `save_scene` copies both across.
      const waypoints = rawWaypoints.map((w) => {
        const row = w as Record<string, unknown>;
        return {
          x: typeof row.x === 'number' ? row.x : 0,
          y: typeof row.y === 'number' ? row.y : 0,
          z: typeof row.z === 'number' ? row.z : 0,
          heading_deg: typeof row.heading === 'number' ? (row.heading * 180) / Math.PI : 0,
        };
      });
      demo.pending = {
        duration_s: 0,
        event_count: 0,
        category,
        requires_mods: [],
        starting_checkpoint: '',
        scene_state: null,
        waypoint_count: waypoints.length,
        cam_waypoint_count: 0,
        last_cam_waypoint_leg_ms: null,
        cam_waypoints: [],
        waypoints,
      };
      notify(`Route generated — ${waypoints.length} waypoints. Name and save it here.`, 'Info');
      return buildState();
    }
    case 'plan_scene': {
      // Straight to a saved scene, never over one that's there, like
      // plan_scene_inner.
      const plan = args.plan as ScenePlan;
      if (SCENES.some((s) => s.name === plan.name)) {
        throw new Error(`There's already a scene called "${plan.name}".`);
      }
      const metres = plan.path.reduce(
        (sum, p, i) => (i === 0 ? 0 : sum + Math.hypot(p.x - plan.path[i - 1].x, p.y - plan.path[i - 1].y)),
        0,
      );
      const fly = plan.kind === 'Fly';
      SCENES.unshift({
        name: plan.name,
        category: fly ? 'Freecam' : plan.kind === 'Walk' ? 'Walking' : 'Driving',
        requires_mods: [],
        starting_checkpoint: '',
        duration_s: metres / plan.speed,
        event_count: 0,
        content_hash: `planned-${plan.name}`,
        scene_state: null,
        creator_settings: null,
        recorded_at: new Date().toISOString(),
        layer: 'vodka',
        reference: false,
        waypoint_count: fly ? 0 : plan.path.length,
        waypoints: fly ? [] : plan.path.map((p) => ({ x: p.x, y: p.y, z: 0, heading_deg: 0 })),
        cam_waypoint_count: fly ? plan.path.length : 0,
        on_foot: plan.kind === 'Walk',
        needs_heights: fly,
        vehicle_needs_kerosene: false,
      });
      if (demo.selectedScene !== null) demo.selectedScene += 1;
      notify(`"${plan.name}" is saved.`, 'Info');
      return buildState();
    }
    case 'generate_freecam_orbit': {
      // Built-in generator: no waypoints to supply at all, just a one-click
      // orbit around wherever the demo's stand-in "current position" is.
      // Same guard chain as start_freecam_scene above.
      if (demo.pending !== null) {
        notify('Finish or discard the pending scene before generating a new freecam orbit.', 'Warn');
        return buildState();
      }
      const pointCount =
        typeof args.pointCount === 'number' && args.pointCount > 0 ? args.pointCount : 12;
      // The orbit generator lays its points out with the same default even
      // spacing `add_cam_waypoint` uses, same as the real backend — and on a
      // real ring around a center point, so the path diagram shows an actual
      // orbit rather than the add-waypoint spiral stand-in.
      const orbitWaypoints: CamWaypointRow[] = Array.from({ length: pointCount }, (_, i) => {
        const angle = (i / pointCount) * Math.PI * 2;
        return {
          x: 1200 + 20 * Math.cos(angle),
          y: -2300 + 20 * Math.sin(angle),
          z: 12 + 8,
          // Looking inward, toward the orbit's own center — see
          // `waypoint-path-diagram.tsx`'s tick-direction doc comment for
          // this app's heading/yaw convention.
          yaw: ((angle * 180) / Math.PI + 180) % 360,
          leg_ms: null,
          label: null,
        };
      });
      demo.pending = {
        duration_s: 0,
        event_count: 0,
        category: 'Freecam',
        requires_mods: [],
        starting_checkpoint: '',
        scene_state: null,
        waypoint_count: 0,
        waypoints: [],
        cam_waypoint_count: pointCount,
        last_cam_waypoint_leg_ms: pointCount > 1 ? DEFAULT_CAM_WAYPOINT_LEG_MS : null,
        cam_waypoints: orbitWaypoints,
      };
      notify(`Freecam orbit generated — ${pointCount} waypoints. Name and save it here.`, 'Info');
      return buildState();
    }
    case 'save_scene': {
      // The bundled save: ONE call carries the name plus the pending card's
      // category/checkpoint/requires drafts (the blur-commit setters are gone
      // in the real backend), so the demo overwrites the pending's metadata
      // from the args before unshifting — the saved scene holds exactly what
      // the card showed.
      const name = typeof args.name === 'string' ? args.name.trim() : '';
      if (name === '') throw new Error('Name it before saving.');
      if (demo.pending === null) return buildState();
      // Backend (`scene_name_collision`, commands/scenes.rs): two distinct names
      // can sanitize to one file stem ("Beach Patrol" and "Beach_Patrol" both →
      // "Beach_Patrol"), so saving over an existing scene's file would silently
      // destroy it. Refuse when the target belongs to a DIFFERENT scene and keep
      // the pending so the user can rename and retry; a same-name re-save is
      // allowed (the scene is replacing itself). Mirrored here as a collision on
      // the sanitized display name — the demo's closest equivalent of the file.
      const stem = sanitizeFilename(name);
      const occupant = SCENES.find((s) => sanitizeFilename(s.name) === stem && s.name !== name);
      if (occupant !== undefined) {
        throw new Error(
          `A scene named "${occupant.name}" already exists — "${name}" would replace it. Pick a different name.`,
        );
      }
      if (typeof args.category === 'string') demo.pending.category = args.category;
      if (typeof args.checkpoint === 'string') demo.pending.starting_checkpoint = args.checkpoint;
      if (Array.isArray(args.requires)) {
        demo.pending.requires_mods = (args.requires as unknown[]).filter(
          (m): m is string => typeof m === 'string',
        );
      }
      SCENES.unshift({
        name,
        category: demo.pending.category,
        requires_mods: [...demo.pending.requires_mods],
        starting_checkpoint: demo.pending.starting_checkpoint,
        duration_s: round1(demo.pending.duration_s),
        event_count: demo.pending.event_count,
        recorded_at: toLocalRfc3339(new Date()),
        content_hash: demoContentHash(name),
        scene_state: demo.pending.scene_state,
        // Mirrors the backend's unconditional best-effort capture at save
        // time (`commands/scenes.rs`): whichever runner is in effect gets its
        // current settings.ini values baked into the scene. `RUNNER_INFO.auto`
        // is always set in the demo (unlike the real backend, which can have
        // no runner picked), so this never falls back to null the way a
        // freshly-installed real app's first save could.
        creator_settings:
          RUNNER_INFO.auto !== null
            ? demoCreatorSettings(
                RUNNER_INFO.auto,
                demo.registryOverride !== null
                  ? { kind: 'override', source_url: demo.registryOverride.sourceUrl, fetched_at: demo.registryOverride.fetchedAt }
                  : { kind: 'vendored', source_url: null, fetched_at: null },
                toLocalRfc3339(new Date()),
              )
            : null,
        // The real backend pins a saved scene to the layer in effect
        // (`created_on = active_runner()`); the demo mirrors that.
        layer: RUNNER_INFO.auto,
        // The demo doesn't model the reference-scene flag (its suite queues
        // fixed scene indices), so a freshly saved demo scene is never one.
        reference: false,
        // The demo's pending recording carries whatever waypoint count the
        // fake sampler produced (0 unless a scout route was recorded).
        waypoint_count: demo.pending.waypoint_count,
        waypoints: demo.pending.waypoints,
        // Carries through whatever camera waypoints were added while this
        // pending scene was a freecam flythrough (0 for an ordinary one).
        cam_waypoint_count: demo.pending.cam_waypoint_count,
        // The demo's config always has the Kerosene addon folder set, so no
        // saved demo scene is ever flagged for a missing vehicle dependency.
        on_foot: false,
        needs_heights: false,
        vehicle_needs_kerosene: false,
      });
      demo.pending = null;
      demo.recordingName = '';
      notify('Scene saved.', 'Info');
      return buildState();
    }
    case 'discard_pending':
      demo.pending = null;
      return buildState();

    // ── Scene-state capture (plugin round-trips, resolved instantly) ───
    case 'capture_position': {
      if (demo.pending !== null) {
        if (demo.pending.scene_state === null) demo.pending.scene_state = defaultSceneState();
        const state = demo.pending.scene_state;
        state.x = 1234.5;
        state.y = -2345.6;
        state.z = 12.3;
        state.heading = 1.57;
        // A fresh manual capture supersedes any catalog pick, same as the
        // real `capture_position_inner`.
        state.location_catalog_id = null;
      }
      notify('Position captured.', 'Info');
      return buildState();
    }
    case 'capture_weapon': {
      if (demo.pending !== null) {
        if (demo.pending.scene_state === null) demo.pending.scene_state = defaultSceneState();
        demo.pending.scene_state.weapon_hash = 2712847316;
      }
      notify('Weapon captured.', 'Info');
      return buildState();
    }
    case 'capture_wanted_level': {
      if (demo.pending !== null) {
        if (demo.pending.scene_state === null) demo.pending.scene_state = defaultSceneState();
        demo.pending.scene_state.captured_wanted_level = 3;
      }
      notify('Wanted level captured.', 'Info');
      return buildState();
    }
    case 'capture_vehicle': {
      if (demo.pending !== null) {
        if (demo.pending.scene_state === null) demo.pending.scene_state = defaultSceneState();
        // A captured vehicle carries the key only — the name stays null.
        demo.pending.scene_state.vehicle_model_key = '10887769197653048297';
        demo.pending.scene_state.vehicle_name = null;
      }
      notify('Vehicle captured.', 'Info');
      return buildState();
    }
    case 'capture_scene_state': {
      // The bundle: all three captures in one call, mirroring the singles'
      // fixed demo values (the demo has no plugin dirs, so every part lands).
      if (demo.pending !== null) {
        if (demo.pending.scene_state === null) demo.pending.scene_state = defaultSceneState();
        const state = demo.pending.scene_state;
        state.x = 1234.5;
        state.y = -2345.6;
        state.z = 12.3;
        state.heading = 1.57;
        state.weapon_hash = 2712847316;
        // A captured vehicle carries the key only — the name stays null.
        state.vehicle_model_key = '10887769197653048297';
        state.vehicle_name = null;
        state.location_catalog_id = null;
      }
      notify('Scene state captured.', 'Info');
      return buildState();
    }
    case 'clear_scene_state':
      if (demo.pending !== null) demo.pending.scene_state = null;
      return buildState();
    case 'update_scene_state':
      if (demo.pending !== null && typeof args.state === 'object' && args.state !== null) {
        demo.pending.scene_state = args.state as SceneState;
      }
      return buildState();
    case 'teleport_to_catalog_location': {
      // The demo has no real game to fail to reach, so it always lands.
      if (demo.pending !== null) {
        if (demo.pending.scene_state === null) demo.pending.scene_state = defaultSceneState();
        const state = demo.pending.scene_state;
        state.x = typeof args.x === 'number' ? args.x : state.x;
        state.y = typeof args.y === 'number' ? args.y : state.y;
        state.location_catalog_id = typeof args.sourceId === 'string' ? args.sourceId : null;
        notify("Teleported. This is now the scene's start.", 'Info');
      } else {
        notify('Teleported.', 'Info');
      }
      return buildState();
    }

    // ── Preview playback ───────────────────────────────────────────────
    case 'preview_pending': {
      if (demo.pending === null) return buildState();
      if (runActive() || demo.playing) {
        notify('A benchmark or replay is already running — let it finish first.', 'Warn');
        return buildState();
      }
      demo.playing = true;
      notify('Replaying the recording once — watch it, then come back here to save or discard.', 'Info');
      return buildState();
    }
    case 'stop_preview':
      demo.playing = false;
      return buildState();
    case 'drive_scene': {
      // Closed-loop route drive (Phase 3b): mirrors the backend's drive_scene
      // guard chain. The demo has no plugin feedback, so it can't actually steer;
      // it flips the shared playback flag (like preview_pending, since a drive
      // shares playback's stop/active flags) and toasts, so the Drive button
      // resolves cleanly and Stop ends it.
      if (runActive() || demo.playing) {
        notify('A benchmark or replay is already running — let it finish first.', 'Warn');
        return buildState();
      }
      if (demo.suiteActive) {
        notify('A suite is already running — let it finish or cancel it first.', 'Warn');
        return buildState();
      }
      const sceneName = typeof args.sceneName === 'string' ? args.sceneName : '';
      const scene = SCENES.find((s) => s.name === sceneName);
      if (scene === undefined) {
        notify(`Scene "${sceneName}" is no longer in your scenes folder.`, 'Warn');
        return buildState();
      }
      if (scene.waypoint_count === 0) {
        notify(
          `Scene "${scene.name}" has no scouted waypoints — record it with the position plugin enabled (or install a route pack) before driving it.`,
          'Warn',
        );
        return buildState();
      }
      demo.playing = true;
      notify(
        `Driving "${scene.name}" along its ${scene.waypoint_count} waypoints — Stop ends the drive.`,
        'Info',
      );
      return buildState();
    }
    case 'fly_scene': {
      // Freecam flythrough (Stage D): same guard chain and shared-flag
      // mirroring as drive_scene above, just for cam_waypoint_count.
      if (runActive() || demo.playing) {
        notify('A benchmark or replay is already running — let it finish first.', 'Warn');
        return buildState();
      }
      if (demo.suiteActive) {
        notify('A suite is already running — let it finish or cancel it first.', 'Warn');
        return buildState();
      }
      const sceneName = typeof args.sceneName === 'string' ? args.sceneName : '';
      const scene = SCENES.find((s) => s.name === sceneName);
      if (scene === undefined) {
        notify(`Scene "${sceneName}" is no longer in your scenes folder.`, 'Warn');
        return buildState();
      }
      if (scene.cam_waypoint_count === 0) {
        notify(
          `Scene "${scene.name}" carries no camera waypoints — author one with Start Freecam Scene first.`,
          'Warn',
        );
        return buildState();
      }
      demo.playing = true;
      notify(
        `Flying "${scene.name}" through its ${scene.cam_waypoint_count} camera waypoints — Stop ends the flythrough.`,
        'Info',
      );
      return buildState();
    }

    // ── Benchmark control ──────────────────────────────────────────────
    case 'request_start_benchmark': {
      if (runActive() || demo.playing) {
        notify('A benchmark or replay is already running — let it finish first.', 'Warn');
        return buildState();
      }
      const picked = demo.selectedScene ?? FREE_DRIVE;
      const idx = SCENES[picked] === undefined ? FREE_DRIVE : picked;
      if ((sceneOf(idx)?.starting_checkpoint ?? '').trim() === '') {
        startRun(idx, 0, 5001 + idx);
        notify('Benchmark started.', 'Info');
      } else {
        // Every demo scene declares a checkpoint — arm the "in position?"
        // gate instead of starting blind.
        armCheckpointGate();
      }
      return buildState();
    }
    case 'confirm_checkpoint': {
      if (runActive() || demo.playing) {
        notify('A benchmark or replay is already running — let it finish first.', 'Warn');
        return buildState();
      }
      // Only meaningful while the gate is actually armed — a stale or double
      // click must not start a benchmark on its own.
      if (!demo.checkpointPending) return buildState();
      demo.checkpointPending = false;
      // A stray confirm during a settle window starts now; drop the deadline so
      // the pump's auto-start doesn't fire a second time.
      demo.checkpointSettleUntil = 0;
      const picked = demo.selectedScene ?? FREE_DRIVE;
      const idx = SCENES[picked] === undefined ? FREE_DRIVE : picked;
      startRun(idx, 0, 5001 + idx);
      notify('Benchmark started.', 'Info');
      return buildState();
    }
    case 'cancel_checkpoint': {
      // Backing out also cancels any settle window a verified apply armed.
      demo.checkpointSettleUntil = 0;
      if (demo.suiteActive) {
        // Cancelling mid-suite aborts the whole suite, not just the gate.
        demo.suiteActive = false;
        demo.suiteQueue = [];
        demo.suiteTotal = 0;
        demo.abSuiteTestId = null;
        demo.suiteIsMatrix = false;
        demo.suiteIsSweep = false;
        demo.suiteIsWeatherMatrix = false;
        demo.suiteIsCustom = false;
        demo.checkpointPending = false;
        demo.autoApply = null;
        if (sim !== null && sim.idleUntil === 0) finishRun(sim, false);
        notify('Reference suite cancelled.', 'Info');
      } else {
        demo.checkpointPending = false;
        demo.autoApply = null;
      }
      return buildState();
    }
    case 'stop_benchmark': {
      if (sim === null || sim.idleUntil !== 0) return buildState();
      // Early Stop: save what was captured, then the suite (if any) advances.
      finishRun(sim, true);
      if (demo.suiteActive) advanceSuite();
      return buildState();
    }
    case 'queue_reference_suite': {
      if (runActive() || demo.playing) {
        throw new Error('A benchmark or replay is already running — let it finish first.');
      }
      if (demo.checkpointPending) {
        throw new Error(
          'A checkpoint scene is still being set up — give it a moment, then try the suite again.',
        );
      }
      if (demo.suiteActive) {
        throw new Error('A suite is already running — cancel it first, or wait for it to finish.');
      }
      // The real backend matches template names exactly and would refuse here
      // ("Fast Highway Driving" and "Mayhem" match no saved scene). The demo
      // queues the three scenes that stand in for them — Downtown Drive
      // (highway), Mayhem — Riot Downtown (mayhem), Crowded City Walkthrough
      // (crowd) — so the suite is explorable end to end.
      demo.suiteQueue = [0, 2, 3];
      demo.suiteTotal = demo.suiteQueue.length;
      demo.abSuiteTestId = null;
      demo.suiteIsMatrix = false;
      demo.suiteIsSweep = false;
      demo.suiteIsWeatherMatrix = false;
      demo.suiteActive = true;
      advanceSuite();
      return buildState();
    }
    case 'queue_matrix_suite': {
      // Run matrix (Phase 3c): queue the scene across weather × repetitions
      // (VIrage-style passes). The demo has no companion plugin, so it can't
      // actually set each pass's weather — it queues the scene N times (like
      // the A/B suite) and toasts, so the matrix is explorable end to end; the
      // real backend applies each pass's weather through the checkpoint path.
      if (runActive() || demo.playing) {
        throw new Error('A benchmark or replay is already running — let it finish first.');
      }
      if (demo.checkpointPending) {
        throw new Error(
          'A checkpoint scene is still being set up — give it a moment, then try the matrix again.',
        );
      }
      if (demo.suiteActive) {
        throw new Error('A suite is already running — cancel it first, or wait for it to finish.');
      }
      const weathers = Array.isArray(args.weathers) ? (args.weathers as string[]) : [];
      const repetitions = typeof args.repetitions === 'number' ? args.repetitions : 0;
      const passes = weathers.length * repetitions;
      if (passes === 0) {
        throw new Error('A run matrix needs at least one weather condition and one repetition.');
      }
      const sceneName = typeof args.sceneName === 'string' ? args.sceneName : '';
      const idx = SCENES.findIndex((s) => s.name === sceneName);
      if (idx === -1) {
        throw new Error(`Scene "${sceneName}" not found — record it first.`);
      }
      demo.suiteQueue = Array.from({ length: passes }, () => idx);
      demo.suiteTotal = demo.suiteQueue.length;
      demo.abSuiteTestId = null;
      demo.suiteIsMatrix = true;
      demo.suiteIsSweep = false;
      demo.suiteIsWeatherMatrix = false;
      demo.suiteActive = true;
      notify(
        `Run matrix queued — ${passes} passes (${weathers.length} weather × ${repetitions} repetitions). Demo mode can't set weather; the backend applies it per pass.`,
        'Info',
      );
      advanceSuite();
      return buildState();
    }
    case 'queue_custom_suite': {
      // Run queue (queue-builder UI): an ordered list of (scene, repetition
      // count) pairs, run strictly sequentially. Same gates as the matrix
      // suite; `sceneNames`/`repetitions` are parallel arrays (one rep count
      // per scene), matching the real command's param shape.
      if (runActive() || demo.playing) {
        throw new Error('A benchmark or replay is already running — let it finish first.');
      }
      if (demo.checkpointPending) {
        throw new Error(
          'A checkpoint scene is still being set up — give it a moment, then try the queue again.',
        );
      }
      if (demo.suiteActive) {
        throw new Error('A suite is already running — cancel it first, or wait for it to finish.');
      }
      const sceneNames = Array.isArray(args.sceneNames) ? (args.sceneNames as string[]) : [];
      const repetitions = Array.isArray(args.repetitions) ? (args.repetitions as number[]) : [];
      if (sceneNames.length !== repetitions.length) {
        throw new Error('Each queued scene needs exactly one repetition count.');
      }
      if (sceneNames.length === 0) {
        throw new Error('The run queue is empty — add at least one scene first.');
      }
      const indices: number[] = [];
      for (let i = 0; i < sceneNames.length; i++) {
        const idx = SCENES.findIndex((s) => s.name === sceneNames[i]);
        if (idx === -1) {
          throw new Error(`Scene "${sceneNames[i]}" not found — record it first.`);
        }
        const reps = repetitions[i];
        if (!Number.isFinite(reps) || reps < 1) {
          throw new Error(`Scene "${sceneNames[i]}" needs at least 1 repetition in the queue.`);
        }
        for (let r = 0; r < reps; r++) indices.push(idx);
      }
      demo.suiteQueue = indices;
      demo.suiteTotal = demo.suiteQueue.length;
      demo.abSuiteTestId = null;
      demo.suiteIsMatrix = false;
      demo.suiteIsSweep = false;
      demo.suiteIsWeatherMatrix = false;
      demo.suiteIsCustom = true;
      demo.suiteActive = true;
      advanceSuite();
      return buildState();
    }
    case 'queue_settings_sweep': {
      // Settings sweep (MVP): the scene replayed once per checked value of
      // one setting. The demo has no live game process to
      // apply a setting to, so (like the run matrix) it queues the scene N
      // times and toasts that the real backend applies each pass's value;
      // the gates mirror `queue_settings_sweep_inner`'s.
      if (runActive() || demo.playing) {
        throw new Error('A benchmark or replay is already running — let it finish first.');
      }
      if (demo.checkpointPending) {
        throw new Error(
          'A checkpoint scene is still being set up — give it a moment, then try the sweep again.',
        );
      }
      if (demo.suiteActive) {
        throw new Error('A suite is already running — cancel it first, or wait for it to finish.');
      }
      const sceneName = typeof args.sceneName === 'string' ? args.sceneName : '';
      const idx = SCENES.findIndex((s) => s.name === sceneName);
      if (idx === -1) {
        throw new Error(`Scene "${sceneName}" not found — record it first.`);
      }
      const settingKey = typeof args.settingKey === 'string' ? args.settingKey : '';
      const setting = SETTINGS_REGISTRY.find((s) => s.key === settingKey);
      if (!setting) {
        throw new Error(`"${settingKey}" isn't a setting this layer ships.`);
      }
      const values = Array.isArray(args.values) ? (args.values as string[]) : [];
      if (values.length === 0) {
        throw new Error('A settings sweep needs at least one value to sweep across.');
      }
      for (const value of values) {
        if (!setting.choices.some((c) => c.text === value)) {
          throw new Error(`"${value}" isn't one of ${settingKey}'s choices.`);
        }
      }
      demo.suiteQueue = values.map(() => idx);
      demo.suiteTotal = demo.suiteQueue.length;
      demo.abSuiteTestId = null;
      demo.suiteIsSweep = true;
      demo.suiteActive = true;
      notify(
        `Settings sweep queued — ${values.length} pass(es) of "${settingKey}". The app starts the game with each value; the demo has no game to start.`,
        'Info',
      );
      advanceSuite();
      return buildState();
    }
    case 'queue_weather_settings_matrix': {
      // Weather × settings matrix: one scene replayed under every (weather,
      // setting value) pair. Demo mode can't set weather or apply a setting
      // live, so (like the run matrix / settings sweep) it queues the scene
      // N times and toasts that the real backend applies both per pass; the
      // gates mirror `queue_weather_settings_matrix_inner`'s.
      if (runActive() || demo.playing) {
        throw new Error('A benchmark or replay is already running — let it finish first.');
      }
      if (demo.checkpointPending) {
        throw new Error(
          'A checkpoint scene is still being set up — give it a moment, then try the matrix again.',
        );
      }
      if (demo.suiteActive) {
        throw new Error('A suite is already running — cancel it first, or wait for it to finish.');
      }
      const sceneName = typeof args.sceneName === 'string' ? args.sceneName : '';
      const idx = SCENES.findIndex((s) => s.name === sceneName);
      if (idx === -1) {
        throw new Error(`Scene "${sceneName}" not found — record it first.`);
      }
      const settingKey = typeof args.settingKey === 'string' ? args.settingKey : '';
      const setting = SETTINGS_REGISTRY.find((s) => s.key === settingKey);
      if (!setting) {
        throw new Error(`"${settingKey}" isn't a setting this layer ships.`);
      }
      const values = Array.isArray(args.values) ? (args.values as string[]) : [];
      if (values.length === 0) {
        throw new Error('A weather × settings matrix needs at least one value to sweep across.');
      }
      for (const value of values) {
        if (!setting.choices.some((c) => c.text === value)) {
          throw new Error(`"${value}" isn't one of ${settingKey}'s choices.`);
        }
      }
      const weathers = Array.isArray(args.weathers) ? (args.weathers as string[]) : [];
      const repetitions = typeof args.repetitions === 'number' ? args.repetitions : 0;
      const passes = weathers.length * values.length * repetitions;
      if (passes === 0) {
        throw new Error(
          'A weather × settings matrix needs at least one weather condition, one value, and one repetition.',
        );
      }
      demo.suiteQueue = Array.from({ length: passes }, () => idx);
      demo.suiteTotal = demo.suiteQueue.length;
      demo.abSuiteTestId = null;
      demo.suiteIsWeatherMatrix = true;
      demo.weatherMatrixSettingKey = settingKey;
      demo.suiteActive = true;
      notify(
        `Weather × settings matrix queued — ${passes} passes (${weathers.length} weather × ${values.length} values × ${repetitions} repetitions) of "${settingKey}". The app starts the game with each value; the demo has no game to start.`,
        'Info',
      );
      advanceSuite();
      return buildState();
    }
    case 'cancel_suite': {
      demo.suiteActive = false;
      demo.suiteQueue = [];
      demo.suiteTotal = 0;
      demo.abSuiteTestId = null;
      demo.suiteIsMatrix = false;
      demo.suiteIsCustom = false;
      demo.suiteIsSweep = false;
      demo.suiteIsWeatherMatrix = false;
      demo.checkpointPending = false;
      demo.autoApply = null;
      demo.checkpointSettleUntil = 0;
      if (sim !== null && sim.idleUntil === 0) finishRun(sim, false);
      notify('Reference suite cancelled.', 'Info');
      return buildState();
    }
    case 'run_ab_session': {
      if (runActive() || demo.playing) {
        throw new Error('A benchmark or replay is already running — let it finish first.');
      }
      // The backend gates on the in-flight plugin round-trip
      // (checkpoint_apply_in_flight / pending_checkpoint_apply), which the demo
      // can't represent — apply resolves instantly. The pending gate stands in
      // for it: refuse while a checkpoint is still pending. (autoApply is the
      // last apply's display result, not a setup-in-progress marker — the
      // backend never gates on it here, so the demo must not either.)
      if (demo.checkpointPending) {
        throw new Error(
          'A checkpoint scene is still being set up — give it a moment, then try again.',
        );
      }
      if (demo.activeAb === null) {
        throw new Error(
          'Pick an option first (A/B tab) — the runs are tagged with the arm you select.',
        );
      }
      const test = demo.abTests.find((t) => t.id === demo.activeAb?.test_id);
      if (test === undefined) {
        throw new Error(`A/B session ${demo.activeAb.test_id} doesn't exist.`);
      }
      if (demo.suiteActive) {
        throw new Error('A suite is already running — let it finish or cancel it first.');
      }
      // Queue the session's repetitions of its pinned scene back to back —
      // the arm comes from `activeAb` (each run is tagged at finish), so the
      // suite just replays the scene N times. On completion the session's
      // verdict is notified instead of the reference-suite line.
      demo.suiteQueue = Array.from({ length: test.repetitions }, () => 0);
      demo.suiteTotal = demo.suiteQueue.length;
      demo.abSuiteTestId = test.id;
      demo.suiteIsMatrix = false;
      demo.suiteIsSweep = false;
      demo.suiteIsWeatherMatrix = false;
      demo.suiteActive = true;
      advanceSuite();
      return buildState();
    }
    case 'cancel_relaunch': {
      // The demo never simulates a scene-layer relaunch (creator_relaunch is
      // always null), so the banner's Cancel button can't appear here — an
      // explicit inert passthrough keeps the command from throwing in demo.
      return buildState();
    }
    case 'set_build_label':
      demo.buildLabel = typeof args.label === 'string' ? args.label : '';
      return buildState();
    case 'set_driver_label':
      demo.driverLabel = typeof args.label === 'string' ? args.label : '';
      return buildState();
    case 'set_benchmark_duration': {
      const seconds = typeof args.seconds === 'number' ? args.seconds : 120;
      CONFIG.benchmark_duration_s = Number.isFinite(seconds) ? clamp(seconds, 1, 86400) : 120;
      return buildState();
    }

    // ── HUD overlay ────────────────────────────────────────────────────
    case 'toggle_hud':
      demo.hudEnabled = !demo.hudEnabled;
      return buildState();
    case 'hud_closed':
      demo.hudEnabled = false;
      return buildState();

    // ── History ────────────────────────────────────────────────────────
    case 'delete_run': {
      const id = typeof args.id === 'string' ? args.id : '';
      const before = history.length;
      setHistory(history.filter((e) => e.record.id !== id));
      // Backend: deleting a run id with no backing folder fails the
      // filesystem remove and notifies an error (not a silent no-op).
      if (history.length === before) {
        notify(`Couldn't delete the run: run ${id} not found.`, 'Error');
      } else {
        notify(`Deleted run ${id}.`, 'Info');
      }
      return buildState();
    }

    // ── A/B testing ────────────────────────────────────────────────────
    case 'create_ab_test': {
      const sceneIndex = typeof args.sceneIndex === 'number' ? args.sceneIndex : -1;
      const scene = sceneIndex >= 0 && sceneIndex < SCENES.length ? SCENES[sceneIndex] : undefined;
      if (scene === undefined) {
        throw new Error('Pick a scene to pin first — the session replays exactly this recording.');
      }
      const axis: AbAxis =
        args.axis === 'Settings' || args.axis === 'Custom' ? (args.axis as AbAxis) : 'Build';
      const rawArms = Array.isArray(args.arms) ? (args.arms as Array<Record<string, unknown>>) : [];
      const arms: AbArm[] = [];
      const seen = new Set<string>();
      for (const raw of rawArms) {
        const id = typeof raw.arm_id === 'string' ? raw.arm_id.trim() : '';
        if (id === '') throw new Error('Every option needs an id.');
        if (!isValidAbId(id)) {
          throw new Error(`Option id "${id}": may not be '.' or contain '..', path separators, control characters, or a drive prefix.`);
        }
        if (seen.has(id)) throw new Error(`Option id "${id}" is used twice.`);
        seen.add(id);
        const label = typeof raw.label === 'string' ? raw.label.trim() : '';
        arms.push({ arm_id: id, label: label === '' ? id : label });
      }
      if (arms.length === 0) throw new Error('An A/B session needs at least one option.');
      const control = typeof args.controlArmId === 'string' ? args.controlArmId.trim() : '';
      if (!arms.some((a) => a.arm_id === control)) {
        throw new Error('The baseline must be one of the options.');
      }
      const repsRaw = typeof args.repetitions === 'number' && Number.isFinite(args.repetitions) ? args.repetitions : 1;
      const repetitions = Math.min(20, Math.max(1, Math.round(repsRaw)));
      const targetRaw = typeof args.targetSetting === 'string' ? args.targetSetting.trim() : '';
      const driverLabel = demo.driverLabel.trim();
      const test: AbTest = {
        id: makeAbId(scene.name, new Date()),
        axis,
        scene_name: scene.name,
        scene_macro_hash: scene.content_hash,
        // The scene's full comparability identity, mirroring the backend
        // pinning `Macro::scene_fingerprint()` at session creation.
        scene_fingerprint: demoSceneFingerprint(scene),
        scene_starting_checkpoint: scene.starting_checkpoint,
        // Snapshot copies — later settings edits must not mutate the pin.
        settings_snapshot: { ...SETTINGS_STATE.values },
        hardware: HARDWARE,
        driver_version: driverLabel === '' ? null : driverLabel,
        arms,
        control_arm_id: control,
        repetitions,
        created_at: toLocalRfc3339(new Date()),
        target_setting: axis === 'Settings' && targetRaw !== '' ? targetRaw : null,
      };
      demo.abTests.unshift(test);
      // Cap like `history` (`finishRun`'s `if (history.length > 8) history.pop()`)
      // — an unbounded demo session could otherwise grow this array forever.
      if (demo.abTests.length > 8) demo.abTests.pop();
      // Tag the next runs with the control arm, so the first repetition is
      // one click away (mirrors the backend's auto-tag on create).
      demo.activeAb = { test_id: test.id, arm_id: test.control_arm_id };
      notify(
        `A/B session created — pinned to "${test.scene_name}". Runs from now on are tagged with the baseline.`,
        'Info',
      );
      return buildState();
    }
    case 'delete_ab_test': {
      const id = typeof args.id === 'string' ? args.id : '';
      demo.abTests = demo.abTests.filter((t) => t.id !== id);
      // Runs tagged with this session keep their (now dangling) tag — the
      // verdict simply can't be computed for a deleted session.
      if (demo.activeAb !== null && demo.activeAb.test_id === id) demo.activeAb = null;
      notify(`Deleted A/B session ${id}.`, 'Info');
      return buildState();
    }
    case 'set_active_ab': {
      const testId = typeof args.testId === 'string' ? args.testId : '';
      const armId = typeof args.armId === 'string' ? args.armId : '';
      const test = demo.abTests.find((t) => t.id === testId);
      if (test === undefined) {
        throw new Error(`A/B session ${testId} doesn't exist.`);
      }
      if (!test.arms.some((arm) => arm.arm_id === armId)) {
        throw new Error(`Option "${armId}" isn't part of that session.`);
      }
      demo.activeAb = { test_id: testId, arm_id: armId };
      notify('Runs from now on are tagged with this A/B session.', 'Info');
      return buildState();
    }
    case 'clear_active_ab':
      demo.activeAb = null;
      notify('A/B tag cleared — runs won\'t be attributed.', 'Info');
      return buildState();
    case 'ab_verdict': {
      const testId = typeof args.testId === 'string' ? args.testId : '';
      const test = demo.abTests.find((t) => t.id === testId);
      if (test === undefined) {
        throw new Error(`A/B session ${testId} doesn't exist.`);
      }
      return computeVerdict(test, history.map((e) => e.record));
    }
    case 'repeatability_report':
      return assessRepeatability(history.map((e) => e.record));

    // ── Regression watch ───────────────────────────────────────────────
    case 'set_baseline': {
      const runId = typeof args.runId === 'string' ? args.runId : '';
      // The cached history is the authoritative run set (same lookup the
      // backend uses) — stamping the watch from the record itself keeps it
      // data-honest even if the scene is re-recorded later.
      const record = history.find((e) => e.record.id === runId)?.record;
      if (record === undefined) {
        throw new Error(`Run ${runId} doesn't exist — pick a saved run to pin.`);
      }
      const noteRaw = typeof args.note === 'string' ? args.note.trim() : '';
      const watch: Watch = {
        id: makeWatchId(record.scene_name, new Date()),
        scene_name: record.scene_name,
        scene_macro_hash: record.scene_macro_hash,
        // Stamped from the record itself (backend parity): the watch pins the
        // run's full identity, not just its input hash.
        scene_fingerprint: record.scene_fingerprint,
        baseline_run_id: record.id,
        created_at: toLocalRfc3339(new Date()),
        note: noteRaw === '' ? null : noteRaw,
      };
      // One watch per scene: drop any existing watch pinning this exact scene
      // (name + identity) first, so the store never holds two watches for the
      // same scene. A different scene (or a re-recorded scene with a different
      // input, route or start state) keeps its own watch — same identity rule
      // the backend's replace filter uses.
      demo.watches = demo.watches.filter(
        (w) =>
          w.scene_name !== watch.scene_name ||
          !sceneIdentitiesMatch(
            w.scene_macro_hash,
            w.scene_fingerprint,
            watch.scene_macro_hash,
            watch.scene_fingerprint,
          ),
      );
      demo.watches.unshift(watch);
      // Cap like `abTests` — an unbounded demo watch list could otherwise grow
      // forever.
      if (demo.watches.length > 8) demo.watches.pop();
      notify(
        `Baseline pinned — "${watch.scene_name}" is now watched against run ${watch.baseline_run_id}.`,
        'Info',
      );
      return buildState();
    }
    case 'delete_baseline': {
      const id = typeof args.id === 'string' ? args.id : '';
      demo.watches = demo.watches.filter((w) => w.id !== id);
      // Runs stay untouched — only the watch (and its verdict) goes away.
      notify(`Deleted watch ${id}.`, 'Info');
      return buildState();
    }

    // ── Game settings ──────────────────────────────────────────────────
    case 'set_setting_pending': {
      // The backend validates the key/token against the active runner's
      // registry at the command boundary (a crafted call can't stage a key
      // or value the layer wouldn't recognize). The demo mirrors that with
      // its single registry: unknown keys and tokens that aren't one of the
      // setting's choices are refused — a rejected promise, like the
      // backend's Err. An empty token still means "Default".
      const key = typeof args.key === 'string' ? args.key : '';
      const token = typeof args.token === 'string' ? args.token : '';
      const setting = SETTINGS_REGISTRY.find((s) => s.key === key);
      if (!setting) {
        throw new Error(`"${key}" isn't a setting this layer ships.`);
      }
      if (token === '') {
        delete SETTINGS_STATE.pending[key];
      } else if (setting.choices.some((c) => c.text === token)) {
        SETTINGS_STATE.pending[key] = token;
      } else {
        throw new Error(`"${token}" isn't one of ${key}'s choices.`);
      }
      return buildState();
    }
    case 'clear_settings_pending':
      SETTINGS_STATE.pending = {};
      return buildState();
    case 'save_settings': {
      // Wholesale apply, mirroring the backend's `settings_values = pending`
      // (settings.rs): a key removed from pending (set to Default) drops out of
      // values too, so the save writes exactly the pending map — a merge would
      // leave stale keys the user reset to Default. Pending is left as-is, so
      // it still equals values afterwards and the tab is not dirty.
      SETTINGS_STATE.values = { ...SETTINGS_STATE.pending };
      const layer = RUNNER_INFO.options.find((o) => o.id === CONFIG.runner)?.display_name ?? 'the game';
      notify(`Saved. ${layer} reads its settings when it starts, so restart the game to use them.`, 'Info');
      return buildState();
    }
    case 'read_settings_raw': {
      // The raw editor's read half. The demo layer has a registry, so this
      // case only exists for demo-parity (the real command returns the file
      // text byte-for-byte); it synthesizes the same `[ViceBench]` shape the
      // preview card shows.
      return (
        '[ViceBench]\n' +
        Object.entries(SETTINGS_STATE.values)
          .map(([key, value]) => `${key}=${value}`)
          .join('\n') +
        '\n'
      );
    }
    case 'write_settings_raw': {
      // The raw editor's write half. The demo has no real settings.ini — it
      // notifies like the backend and returns the (unchanged) state.
      const layer = RUNNER_INFO.options.find((o) => o.id === CONFIG.runner)?.display_name ?? 'the game';
      notify(`Saved ${layer}'s settings.ini.`, 'Info');
      return buildState();
    }

    // ── Runtime registry updates ────────────────────────────────────────
    case 'check_registry_update': {
      // The real command fetches the upstream registry over the network; the
      // demo has no network, so it returns a canned diff against the demo
      // registry (one added, one changed, one removed setting) and caches it
      // as the pending check. Mirrors the backend's review-then-apply flow:
      // nothing about what the app writes changes until apply.
      const check = demoRegistryCheck();
      demo.pendingCheck = { check };
      return check;
    }
    case 'apply_registry_update': {
      // Backend: apply requires a prior check (Err otherwise) and refuses
      // mid-run. The demo mirrors both guards; applying marks the override
      // active (the status card then reports it) and notifies like the backend.
      if (runActive() || demo.playing) {
        throw new Error('A benchmark or replay is running — apply the registry update once it finishes.');
      }
      if (demo.pendingCheck === null) {
        throw new Error('Run "Check for updates" first — nothing has been reviewed for this runner yet.');
      }
      demo.registryOverride = {
        sourceUrl: demo.pendingCheck.check.source_url,
        fetchedAt: demo.pendingCheck.check.fetched_at,
      };
      demo.pendingCheck = null;
      const layer = RUNNER_INFO.options.find((o) => o.id === CONFIG.runner)?.display_name ?? 'the game';
      notify(`Applied ${layer}'s updated registry — the editor now follows upstream.`, 'Info');
      return buildState();
    }
    case 'discard_registry_update': {
      // Mirrors the backend: clears the cached pending check so a visible
      // Discard also clears `registry_update_status`'s `check_pending`
      // instead of leaving it stuck reporting true.
      demo.pendingCheck = null;
      return buildState();
    }
    case 'registry_update_status': {
      // Local-only status (no network in the real backend either): whether an
      // override is active for the runner and whether a check is pending.
      return {
        active: demo.registryOverride !== null,
        source_url: demo.registryOverride?.sourceUrl ?? null,
        fetched_at: demo.registryOverride?.fetchedAt ?? null,
        check_pending: demo.pendingCheck !== null,
      };
    }
    case 'layer_freshness': {
      // The real command reports what the background freshness thread stored
      // for every layer; the demo has no background thread, so it reports the
      // same shape for the demo's layers — the active runner's row mirrors
      // whatever the demo's own pending check says (so the badge stays
      // consistent with the review flow), the others report up-to-date.
      const now = toLocalRfc3339(new Date());
      return RUNNER_INFO.options.map((o) => ({
        runner: o.id,
        display_name: o.display_name,
        status: o.id === CONFIG.runner && demo.pendingCheck !== null ? 'update_available' : 'up_to_date',
        checked_at: now,
        source_url: o.id === CONFIG.runner && demo.pendingCheck !== null ? demo.pendingCheck.check.source_url : null,
        setting_count: o.id === CONFIG.runner && demo.pendingCheck !== null ? demo.pendingCheck.check.setting_count : null,
        change_count: o.id === CONFIG.runner && demo.pendingCheck !== null ? demo.pendingCheck.check.diff.added.length + demo.pendingCheck.check.diff.removed.length + demo.pendingCheck.check.diff.changed.length : 0,
        error: null,
      }));
    }

    // ── App settings ───────────────────────────────────────────────────
    case 'set_runner_pick': {
      // The backend refuses mid-run with an Err (not a warn + Ok), so the
      // demo rejects too — the frontend surfaces command-level errors as a
      // toast.
      if (runActive() || demo.playing) {
        throw new Error('A benchmark or replay is running — change the runner once it finishes.');
      }
      // `Runner` is an open id (no closed set to switch on), so this checks
      // against the demo's own known options rather than a hardcoded list —
      // same rejection the real backend's `LayerId` deserialization gives
      // an id outside its `LAYERS` registry.
      const runner = RUNNER_INFO.options.some((o) => o.id === args.runner) ? (args.runner as Runner) : null;
      CONFIG.runner = runner;
      RUNNER_INFO.pick = runner ?? 'vodka';
      RUNNER_INFO.auto = runner ?? 'vodka';
      return buildState();
    }
    case 'set_plugin_overlay':
      demo.pluginOverlayOn = args.on === true;
      return buildState();

    case 'save_app_config': {
      // The real command persists the whole config and live-applies the HUD
      // overlay's appearance (geometry on the window, tiles/opacity via the
      // "hud-config" event). Demo: swap the in-memory config and emit the
      // same event so a demo HUD window updates live too. A benchmark or
      // replay mid-flight refuses the save with the same Err the backend
      // returns (the frontend would otherwise mark an unsaved draft saved).
      if (runActive() || demo.playing) {
        throw new Error('A benchmark or replay is running — save app settings once it finishes.');
      }
      if (args.config !== undefined && typeof args.config === 'object') {
        Object.assign(CONFIG, args.config);
      }
      emitToListeners('hud-config', CONFIG.hud);
      notify('App settings saved.', 'Info');
      return buildState();
    }

    case 'plugin:event|listen': {
      const eventName = typeof args.event === 'string' ? args.event : 'unknown';
      const handler = typeof args.handler === 'number' ? args.handler : -1;
      if (!callbacks.has(handler)) return eventSeq;
      const eventId = ++eventSeq;
      const list = listenersByEvent.get(eventName) ?? [];
      list.push({ eventId, callbackId: handler });
      listenersByEvent.set(eventName, list);
      // The first telemetry listener gets a batch right away, so the UI
      // never waits a full pump period for its first frame data.
      if (eventName === 'telemetry' && !firstBatchDone) {
        firstBatchDone = true;
        emitBatch();
      }
      return eventId;
    }
    case 'plugin:event|unlisten': {
      const eventName = typeof args.event === 'string' ? args.event : '';
      const eventId = typeof args.eventId === 'number' ? args.eventId : -1;
      const list = listenersByEvent.get(eventName);
      if (list) {
        const next = list.filter((e) => e.eventId !== eventId);
        if (next.length > 0) listenersByEvent.set(eventName, next);
        else listenersByEvent.delete(eventName);
      }
      return null;
    }
    case 'plugin:event|emit':
    case 'plugin:event|emit_to':
      return null;
    case 'resolve_vehicle_name':
      // The real command returns the 64-bit model key as a decimal string (it
      // exceeds JS safe-integer range). Demo: every name "resolves" to a fixed
      // key; the value only confirms the name is valid and is never stored.
      return '10887769197653048297';
    case 'resolve_weapon_name':
      // The real command returns the 32-bit item-catalog hash as a decimal
      // string; the value only confirms the name is valid and is never stored.
      // Demo: every name "resolves" to a fixed hash (Duke 1922's real hash,
      // 0x63701876 = 1668290678).
      return '1668290678';
    case 'list_vehicle_catalog':
      // The full verified catalog, converted from the same source file the
      // backend embeds (see `demo/data.ts`'s doc comment) — the picker sees
      // the real 361-row scale and the real 25-resolvable split in demo mode.
      return VEHICLE_CATALOG;
    case 'list_weapon_catalog':
      return WEAPON_CATALOG;
    case 'list_location_catalog':
      // A representative slice, not the full 1,899-row catalog — see
      // `demo/data.ts`'s doc comment on `LOCATION_CATALOG`.
      return LOCATION_CATALOG;
    case 'give_weapon_by_name': {
      // Demo: like `resolve_weapon_name`, every name "succeeds" — there's no
      // real plugin to fail against. Doesn't touch `demo.pending` at all
      // (mirrors the real command: a pure in-game side effect, never a scene
      // mutation — "Use for this scene" is the separate path that stamps a
      // name onto scene_state).
      const name = typeof args.name === 'string' ? args.name : '';
      notify(`Gave "${name}".`, 'Info');
      return buildState();
    }
    case 'spawn_vehicle_by_name': {
      const name = typeof args.name === 'string' ? args.name : '';
      notify(`Spawned "${name}".`, 'Info');
      return buildState();
    }
    case 'import_scene_dialog':
      // Demo: simulate importing a scene by adding a new one to the list.
      // The real backend would pick a file and copy it into scenes/.
      if (SCENES.length < 6) {
        SCENES.push({
          name: `Imported Scene ${SCENES.length + 1}`,
          category: 'Imported',
          requires_mods: [],
          starting_checkpoint: 'Demo bookmark',
          duration_s: 75,
          event_count: 15,
          recorded_at: '2026-12-15',
          content_hash: 'a'.repeat(64),
          scene_state: null,
          creator_settings: null,
          layer: RUNNER_INFO.auto,
          reference: false,
          waypoint_count: 0,
          waypoints: [],
          cam_waypoint_count: 0,
          on_foot: false,
          needs_heights: false,
          vehicle_needs_kerosene: false,
        });
        notify('Imported scene "Imported Scene ' + SCENES.length + '".', 'Info');
      }
      return buildState();
    // ── Deliberate inert passthroughs ──────────────────────────────────
    // These commands are NOT mirrored, but the demo answers them with the
    // current state on purpose — pinned by demo-parity.test.ts. They're
    // explicit cases so the throwing default branch can't swallow them.
    case 'plugin:opener|open_url':
      // Plugin passthrough: the donate button fires openUrl(...)
      // fire-and-forget through the same __TAURI_INTERNALS__ the demo
      // installs. The demo has no browser to open — resolve with the current
      // state, mutate nothing, never reject (a throw would break the button
      // in demo mode).
      return buildState();
    case 'install_companion_plugin':
      // A real backend command the demo doesn't implement (noted at the
      // plugin_status handler): an inert mutation that answers with the
      // snapshot, like the real surface does for mutations.
      return buildState();
    case 'install_all_companion_plugins':
      // The bundle of the two per-plugin installs — equally unmirrored in the
      // demo (no plugin folders to write into). Inert, like its single.
      return buildState();
    case 'install_kerosene':
      // The Kerosene mod-menu install — equally unmirrored in the demo (no
      // layer folder to write into; kerosene_status above already shows it
      // installed). Inert, like the companion-plugin installs.
      return buildState();
    case 'install_presentmon':
      // The PresentMon install — equally unmirrored in the demo (no folder to
      // write into; presentmon_status above already shows it installed).
      // Inert, like the Kerosene install.
      return buildState();
    case 'refresh_hardware':
      // Re-probing hardware is a real-backend action (adapter/PresentMon
      // scan); the demo's hardware list is static demo data with nothing to
      // re-probe. Inert: answer with the snapshot so the "Refresh hardware"
      // button resolves cleanly in demo mode instead of throwing.
      return buildState();
    case 'install_reference_pack':
      // Installing the reference scene pack writes scene files into the
      // scenes directory; the demo has no directory to write into. Inert
      // passthrough so the "Install reference pack" button doesn't break.
      return buildState();
    case 'install_route_pack':
      // Installing the route pack writes route files into the scenes
      // directory; the demo has no directory to write into. Inert passthrough
      // so the "Install route pack" button doesn't break.
      return buildState();
    case 'import_run_dialog':
    case 'import_runs_folder_dialog':
    case 'export_all_csv_dialog':
    case 'export_error_log_dialog':
    case 'export_report_png_dialog':
    case 'export_report_html_dialog':
    case 'export_scene_dialog':
    case 'export_text_file_dialog':
      // The native file dialogs (import a run, import a folder of runs,
      // export all runs as CSV, export the error log, export a shareable
      // report, export a scene, export a run's raw CSV/JSON) can't open in
      // a browser demo. Inert passthroughs so the History tab's, App
      // settings' and Scenes tab's buttons resolve cleanly instead of
      // throwing.
      return buildState();
    case 'report_frontend_error':
      // Fire-and-forget error reporting to the backend's error log. The demo
      // has no backend to log to; resolve with null (the command's unit
      // return) so the generated API wrapper's report never rejects in demo.
      return null;

    default:
      // Anything else is unmirrored: throw instead of silently answering
      // with the current state, so a command the demo doesn't implement
      // surfaces loudly (rejected promise → error toast) rather than looking
      // like success.
      throw new Error(`demo: unmirrored command '${cmd}'`);
  }
}

/**
 * Demo-only mirror of the real global HUD hotkey. The real app's input
 * listener captures the configured HUD hotkey and the telemetry thread
 * surfaces a press as a `hud-toggle` event; the demo has no global hook, so
 * this listens in-page instead. When a HUD hotkey is configured and its key
 * is pressed, emit the same event — making the hotkey-driven toggle path
 * exercisable (and testable) in demo mode. Matching uses `event.code` (rdev
 * names like "F9", "KeyA", "Space") or the plain `event.key`; the DOM's
 * "ArrowUp"/"Enter" don't match the rdev "UpArrow"/"Return", a demo-only
 * limitation.
 */
export function onDemoKeydown(event: KeyboardEvent): void {
  const hotkey = CONFIG.hud_hotkey;
  if (hotkey === null) return;
  const name = hotkey.trim();
  if (name === '') return;
  if (
    event.code === name ||
    event.key === name ||
    event.key.toLowerCase() === name.toLowerCase()
  ) {
    emitToListeners('hud-toggle', null);
  }
}