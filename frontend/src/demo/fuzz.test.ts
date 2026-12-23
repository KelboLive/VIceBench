// @vitest-environment jsdom
/**
 * App-wide randomized action-sequence fuzzing over the demo-mode IPC layer.
 *
 * Drives `handleInvoke` (the fake `__TAURI_INTERNALS__` surface the real
 * frontend calls through `lib/api.generated.ts`) with long, seeded-random
 * sequences of every command the demo mirrors — scene/template management,
 * the recording → pending-macro → save pipeline, freecam camera-waypoint
 * editing, scene-state capture, preview/drive/fly playback, benchmark
 * control (single runs, the reference suite, run matrix, custom queue,
 * settings sweep, weather × settings matrix, A/B sessions), History,
 * A/B testing, regression watches, Game Settings, the runtime registry,
 * App settings, and the vehicle/weapon catalog + give/spawn-now actions —
 * the same command surface `ipc.ts`'s `handleInvoke` switch implements end
 * to end, not just the newest scenes/waypoint/catalog-picker features.
 *
 * The generator (`pickAction`) draws UNIFORMLY from the full action table
 * below, one entry per demo-mode command (plus one harness-only "advance
 * the simulated clock" tick — not a real command; it stands in for the
 * telemetry pump's timer so a run can accumulate samples and finish
 * naturally, the way `start a run then queue another before it finishes` or
 * `fire give/spawn-now while a capture is in-flight` actually requires real
 * progress rather than an instant no-op Stop). Nothing is weighted toward
 * any one feature area; a uniform pick means long sequences exercise plain
 * run queueing/repeat, the settings sweep, History's repeatability/watch
 * paths, A/B session creation/arm management, Game Settings, and scene
 * creation/deletion at the same depth as the newer waypoint/capture flows.
 *
 * After each action, `checkInvariants` asserts the structural invariants
 * that must hold no matter what random order and timing the UI could throw
 * at the demo: no duplicate run ids, no negative/inconsistent counts, no
 * impossible run/suite/playback state combination, the pending camera-
 * waypoint array always matches its own count, give/spawn-now never touches
 * `SceneState` (the hard guardrail from the catalog-picker/give-spawn-now
 * split), and `demoSceneFingerprint` stays a deterministic pure function of
 * a scene's identity.
 *
 * On any failure the seed and the full action log (cmd + args, in order)
 * are attached to the thrown error — replay a failure by feeding that same
 * seed back into `runSequence` (or by replaying the logged action list
 * directly through `handleInvoke`).
 */
import { afterEach, describe, expect, it } from 'vitest';

import { handleInvoke } from './ipc';
import { demo } from './state';
import {
  SCENES,
  SETTINGS_REGISTRY,
  TEMPLATES,
  VEHICLE_CATALOG,
  WEAPON_CATALOG,
  demoSceneFingerprint,
} from './data';
import { history, setHistory } from './history';
import { advanceSamples, sim } from './sim';
import { mulberry32 } from './rng';
import type { SceneRow } from '../lib/api';

// ── Harness plumbing ────────────────────────────────────────────────────

/** Deep snapshot of the seed scenes, taken once before any test mutates them. */
const SEED_SCENES: SceneRow[] = JSON.parse(JSON.stringify(SCENES));

interface LoggedAction {
  cmd: string;
  args: Record<string, unknown>;
}

/** Reset every piece of mutable demo-module state to a known baseline. */
function resetDemoState(): void {
  SCENES.length = 0;
  for (const s of SEED_SCENES) SCENES.push(JSON.parse(JSON.stringify(s)));
  setHistory([]);
  // A run left active by a previous (failed) sequence must not bleed into
  // the next one's invariant checks.
  if (sim !== null) sim.idleUntil = Date.now() + 1;
  Object.assign(demo, {
    onboardingDismissed: false,
    selectedScene: 0,
    selectedTemplate: null,
    checkpointPending: false,
    autoApply: null,
    checkpointSettleUntil: 0,
    suiteActive: false,
    suiteQueue: [],
    suiteTotal: 0,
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
  });
}

afterEach(resetDemoState);

// ── Random helpers ──────────────────────────────────────────────────────

function randInt(rng: () => number, loInclusive: number, hiInclusive: number): number {
  return loInclusive + Math.floor(rng() * (hiInclusive - loInclusive + 1));
}

function pick<T>(rng: () => number, arr: readonly T[]): T | undefined {
  if (arr.length === 0) return undefined;
  return arr[Math.floor(rng() * arr.length)];
}

function randString(rng: () => number, label: string): string {
  // Occasionally a plausible-looking but nonexistent name, to hit the
  // "not found"/"doesn't exist" guards as often as the happy path.
  return `${label}-${randInt(rng, 0, 999_999)}`;
}

const WEATHER_POOL = ['am_clear', 'am_rain', 'pm_clear', 'pm_foggy', 'night_clear', 'night_storm'];

/** A plausible permutation of `[0, len)`, or (sometimes) a deliberately
 * invalid one — exercises `reorder_cam_waypoints`'s validity guard. */
function randOrderOrGarbage(rng: () => number, len: number): number[] {
  const base = Array.from({ length: len }, (_, i) => i);
  if (len === 0 || rng() < 0.25) {
    // Garbage: a random-length array of random (possibly duplicate/OOB)
    // indices.
    const n = randInt(rng, 0, len + 2);
    return Array.from({ length: n }, () => randInt(rng, -1, len));
  }
  for (let i = base.length - 1; i > 0; i--) {
    const j = randInt(rng, 0, i);
    [base[i], base[j]] = [base[j], base[i]];
  }
  return base;
}

function randWaypoints(rng: () => number): Array<Record<string, unknown>> {
  const n = randInt(rng, 0, 10);
  return Array.from({ length: n }, (_, i) => ({
    t_ms: i * 500,
    x: rng() * 4000 - 2000,
    y: rng() * 4000 - 2000,
    z: rng() * 50,
    heading: rng() * 6.283,
  }));
}

// ── The action table: one entry per demo-mode IPC command ───────────────
// Each `build` reads the *current* mutable state (SCENES/demo/history) so
// payloads track whatever the sequence has done so far, the way real UI
// interactions would (picking a scene the queue just created, an A/B test
// just made, a waypoint index the pending card currently has, etc.) —
// mixed with enough invalid/OOB/empty inputs to hit the guard branches at
// the same rate as the happy path.

type ActionBuilder = () => Record<string, unknown>;
interface Action {
  cmd: string;
  build: ActionBuilder;
}

function buildActions(rng: () => number): Action[] {
  const sceneIndexOrInvalid = () => (rng() < 0.15 ? randInt(rng, -2, SCENES.length + 2) : randInt(rng, 0, Math.max(0, SCENES.length - 1)));
  const sceneNameOrInvalid = () => {
    if (rng() < 0.25 || SCENES.length === 0) return randString(rng, 'scene');
    return pick(rng, SCENES)?.name ?? randString(rng, 'scene');
  };
  const settingOrInvalid = () => (rng() < 0.2 ? undefined : pick(rng, SETTINGS_REGISTRY));
  const abTestOrInvalid = () => (rng() < 0.25 || demo.abTests.length === 0 ? undefined : pick(rng, demo.abTests));
  const watchOrInvalid = () => (rng() < 0.25 || demo.watches.length === 0 ? undefined : pick(rng, demo.watches));
  const historyEntryOrInvalid = () => (rng() < 0.25 || history.length === 0 ? undefined : pick(rng, history));
  const pendingCamLen = () => demo.pending?.cam_waypoints.length ?? 0;

  return [
    { cmd: 'get_state', build: () => ({}) },
    { cmd: 'list_adapters', build: () => ({}) },
    { cmd: 'pick_folder', build: () => ({}) },
    { cmd: 'pick_file', build: () => ({}) },
    { cmd: 'plugin_status', build: () => ({}) },
    { cmd: 'kerosene_status', build: () => ({}) },
    { cmd: 'presentmon_status', build: () => ({}) },
    { cmd: 'check_contracts', build: () => ({}) },
    {
      cmd: 'get_run_detail',
      build: () => ({ id: historyEntryOrInvalid()?.record.id ?? randString(rng, 'run') }),
    },
    { cmd: 'collector_staging_dir', build: () => ({}) },
    { cmd: 'dismiss_onboarding', build: () => ({}) },
    { cmd: 'reopen_onboarding', build: () => ({}) },

    { cmd: 'select_scene', build: () => ({ index: rng() < 0.1 ? null : sceneIndexOrInvalid() }) },
    { cmd: 'delete_scene', build: () => ({ index: sceneIndexOrInvalid() }) },
    {
      cmd: 'rename_scene',
      build: () => ({
        oldName: sceneNameOrInvalid(),
        newName: rng() < 0.1 ? '' : randString(rng, 'renamed'),
      }),
    },
    { cmd: 'select_template', build: () => ({ index: rng() < 0.1 ? null : randInt(rng, -1, TEMPLATES.length) }) },

    { cmd: 'start_recording', build: () => ({}) },
    { cmd: 'stop_recording', build: () => ({}) },
    { cmd: 'start_freecam_scene', build: () => ({}) },
    { cmd: 'add_cam_waypoint', build: () => ({}) },
    { cmd: 'remove_cam_waypoint', build: () => ({ index: randInt(rng, -1, pendingCamLen()) }) },
    {
      cmd: 'remove_cam_waypoints',
      build: () => ({
        indices: Array.from({ length: randInt(rng, 0, pendingCamLen() + 1) }, () => randInt(rng, -1, pendingCamLen())),
      }),
    },
    { cmd: 'move_cam_waypoint_up', build: () => ({ index: randInt(rng, -1, pendingCamLen()) }) },
    { cmd: 'move_cam_waypoint_down', build: () => ({ index: randInt(rng, -1, pendingCamLen()) }) },
    { cmd: 'reorder_cam_waypoints', build: () => ({ newOrder: randOrderOrGarbage(rng, pendingCamLen()) }) },
    {
      cmd: 'set_cam_waypoint_label',
      build: () => ({ index: randInt(rng, -1, pendingCamLen()), label: rng() < 0.2 ? '' : randString(rng, 'stop') }),
    },
    { cmd: 'jump_cam_waypoint_to', build: () => ({ index: randInt(rng, -1, pendingCamLen()) }) },
    { cmd: 'undo_cam_waypoint', build: () => ({}) },
    {
      cmd: 'set_cam_waypoint_leg',
      build: () => ({ index: randInt(rng, -1, pendingCamLen()), legMs: randInt(rng, -1000, 40_000) }),
    },
    { cmd: 'adjust_last_cam_waypoint_leg', build: () => ({ deltaMs: randInt(rng, -5000, 5000) }) },
    {
      cmd: 'generate_route_scene',
      build: () => ({ category: pick(rng, ['Driving', 'Mayhem', 'Crowd', '']), waypoints: randWaypoints(rng) }),
    },
    { cmd: 'generate_freecam_orbit', build: () => ({ pointCount: randInt(rng, 0, 24) }) },
    {
      cmd: 'save_scene',
      build: () => ({
        name: rng() < 0.1 ? '' : randString(rng, 'Saved Scene'),
        category: pick(rng, ['Driving', 'Mayhem', 'Crowd']),
        checkpoint: randString(rng, 'Checkpoint'),
        requires: rng() < 0.5 ? ['Kerosene'] : [],
      }),
    },
    { cmd: 'discard_pending', build: () => ({}) },

    { cmd: 'capture_position', build: () => ({}) },
    { cmd: 'capture_weapon', build: () => ({}) },
    { cmd: 'capture_wanted_level', build: () => ({}) },
    { cmd: 'capture_vehicle', build: () => ({}) },
    { cmd: 'capture_scene_state', build: () => ({}) },
    { cmd: 'clear_scene_state', build: () => ({}) },
    {
      cmd: 'update_scene_state',
      build: () => ({
        state: {
          x: rng() * 4000,
          y: rng() * 4000,
          z: rng() * 50,
          heading: rng() * 6.283,
          location_catalog_id: null,
          weather: pick(rng, WEATHER_POOL),
          weather_frozen: rng() < 0.5,
          clear_wanted_level: rng() < 0.5,
          captured_wanted_level: rng() < 0.5 ? randInt(rng, 0, 5) : null,
          vehicle_model_key: null,
          vehicle_name: null,
          weapon_hash: null,
          weapon_name: null,
          invincible: rng() < 0.5,
        },
      }),
    },

    { cmd: 'preview_pending', build: () => ({}) },
    { cmd: 'stop_preview', build: () => ({}) },
    { cmd: 'drive_scene', build: () => ({ sceneName: sceneNameOrInvalid() }) },
    { cmd: 'fly_scene', build: () => ({ sceneName: sceneNameOrInvalid() }) },

    { cmd: 'request_start_benchmark', build: () => ({}) },
    { cmd: 'confirm_checkpoint', build: () => ({}) },
    { cmd: 'cancel_checkpoint', build: () => ({}) },
    { cmd: 'stop_benchmark', build: () => ({}) },
    { cmd: 'queue_reference_suite', build: () => ({}) },
    {
      cmd: 'queue_matrix_suite',
      build: () => ({
        sceneName: sceneNameOrInvalid(),
        weathers: Array.from({ length: randInt(rng, 0, 3) }, () => pick(rng, WEATHER_POOL)),
        repetitions: randInt(rng, 0, 3),
      }),
    },
    {
      cmd: 'queue_custom_suite',
      build: () => {
        const n = randInt(rng, 0, 3);
        const names = Array.from({ length: n }, () => sceneNameOrInvalid());
        return { sceneNames: names, repetitions: names.map(() => randInt(rng, -1, 3)) };
      },
    },
    {
      cmd: 'queue_settings_sweep',
      build: () => {
        const setting = settingOrInvalid();
        return {
          sceneName: sceneNameOrInvalid(),
          settingKey: setting?.key ?? randString(rng, 'setting'),
          values: setting ? [pick(rng, setting.choices)?.text] : [],
        };
      },
    },
    {
      cmd: 'queue_weather_settings_matrix',
      build: () => {
        const setting = settingOrInvalid();
        return {
          sceneName: sceneNameOrInvalid(),
          settingKey: setting?.key ?? randString(rng, 'setting'),
          values: setting ? [pick(rng, setting.choices)?.text] : [],
          weathers: Array.from({ length: randInt(rng, 0, 2) }, () => pick(rng, WEATHER_POOL)),
          repetitions: randInt(rng, 0, 2),
        };
      },
    },
    { cmd: 'cancel_suite', build: () => ({}) },
    { cmd: 'run_ab_session', build: () => ({}) },
    { cmd: 'cancel_relaunch', build: () => ({}) },
    { cmd: 'set_build_label', build: () => ({ label: randString(rng, 'build') }) },
    { cmd: 'set_driver_label', build: () => ({ label: randString(rng, 'driver') }) },
    { cmd: 'set_benchmark_duration', build: () => ({ seconds: randInt(rng, -5, 10) }) },

    { cmd: 'toggle_hud', build: () => ({}) },
    { cmd: 'hud_closed', build: () => ({}) },

    { cmd: 'delete_run', build: () => ({ id: historyEntryOrInvalid()?.record.id ?? randString(rng, 'run') }) },

    {
      cmd: 'create_ab_test',
      build: () => {
        const n = randInt(rng, 1, 3);
        const arms = Array.from({ length: n }, (_, i) => ({ arm_id: `arm${i}`, label: `Arm ${i}` }));
        return {
          sceneIndex: sceneIndexOrInvalid(),
          axis: pick(rng, ['Build', 'Settings', 'Custom']),
          arms,
          controlArmId: rng() < 0.15 ? randString(rng, 'nope') : arms[randInt(rng, 0, arms.length - 1)].arm_id,
          repetitions: randInt(rng, -1, 5),
          targetSetting: rng() < 0.5 ? pick(rng, SETTINGS_REGISTRY)?.key ?? null : null,
        };
      },
    },
    { cmd: 'delete_ab_test', build: () => ({ id: abTestOrInvalid()?.id ?? randString(rng, 'ab') }) },
    {
      cmd: 'set_active_ab',
      build: () => {
        const test = abTestOrInvalid();
        return {
          testId: test?.id ?? randString(rng, 'ab'),
          armId: test ? pick(rng, test.arms)?.arm_id ?? randString(rng, 'arm') : randString(rng, 'arm'),
        };
      },
    },
    { cmd: 'clear_active_ab', build: () => ({}) },
    { cmd: 'ab_verdict', build: () => ({ testId: abTestOrInvalid()?.id ?? randString(rng, 'ab') }) },
    { cmd: 'repeatability_report', build: () => ({}) },

    {
      cmd: 'set_baseline',
      build: () => ({
        runId: historyEntryOrInvalid()?.record.id ?? randString(rng, 'run'),
        note: rng() < 0.5 ? randString(rng, 'note') : '',
      }),
    },
    { cmd: 'delete_baseline', build: () => ({ id: watchOrInvalid()?.id ?? randString(rng, 'watch') }) },

    {
      cmd: 'set_setting_pending',
      build: () => {
        const setting = settingOrInvalid();
        return {
          key: setting?.key ?? randString(rng, 'setting'),
          token: setting ? (rng() < 0.15 ? '' : pick(rng, setting.choices)?.text) : randString(rng, 'token'),
        };
      },
    },
    { cmd: 'clear_settings_pending', build: () => ({}) },
    { cmd: 'save_settings', build: () => ({}) },
    { cmd: 'read_settings_raw', build: () => ({}) },
    { cmd: 'write_settings_raw', build: () => ({}) },

    { cmd: 'check_registry_update', build: () => ({}) },
    { cmd: 'apply_registry_update', build: () => ({}) },
    { cmd: 'discard_registry_update', build: () => ({}) },
    { cmd: 'registry_update_status', build: () => ({}) },
    { cmd: 'layer_freshness', build: () => ({}) },

    { cmd: 'set_runner_pick', build: () => ({ runner: pick(rng, ['vodka', 'larpcity', 'larpmorebetter', null]) }) },
    { cmd: 'set_plugin_overlay', build: () => ({ on: rng() < 0.5 }) },
    { cmd: 'save_app_config', build: () => ({ config: {} }) },

    { cmd: 'resolve_vehicle_name', build: () => ({ name: pick(rng, VEHICLE_CATALOG)?.name ?? randString(rng, 'veh') }) },
    { cmd: 'resolve_weapon_name', build: () => ({ name: pick(rng, WEAPON_CATALOG)?.name ?? randString(rng, 'wep') }) },
    { cmd: 'list_vehicle_catalog', build: () => ({}) },
    { cmd: 'list_weapon_catalog', build: () => ({}) },
    { cmd: 'give_weapon_by_name', build: () => ({ name: pick(rng, WEAPON_CATALOG)?.name ?? randString(rng, 'wep') }) },
    { cmd: 'spawn_vehicle_by_name', build: () => ({ name: pick(rng, VEHICLE_CATALOG)?.name ?? randString(rng, 'veh') }) },

    { cmd: 'import_scene_dialog', build: () => ({}) },

    { cmd: 'plugin:opener|open_url', build: () => ({}) },
    { cmd: 'install_companion_plugin', build: () => ({}) },
    { cmd: 'install_all_companion_plugins', build: () => ({}) },
    { cmd: 'install_kerosene', build: () => ({}) },
    { cmd: 'install_presentmon', build: () => ({}) },
    { cmd: 'refresh_hardware', build: () => ({}) },
    { cmd: 'install_reference_pack', build: () => ({}) },
    { cmd: 'install_route_pack', build: () => ({}) },
    { cmd: 'import_run_dialog', build: () => ({}) },
    { cmd: 'import_runs_folder_dialog', build: () => ({}) },
    { cmd: 'export_all_csv_dialog', build: () => ({}) },
    { cmd: 'export_error_log_dialog', build: () => ({}) },
    { cmd: 'export_report_png_dialog', build: () => ({}) },
    { cmd: 'export_report_html_dialog', build: () => ({}) },
    { cmd: 'export_scene_dialog', build: () => ({}) },
    { cmd: 'export_text_file_dialog', build: () => ({}) },
    { cmd: 'report_frontend_error', build: () => ({ message: randString(rng, 'err') }) },

    // Harness-only pseudo-action: NOT a real IPC command. Stands in for the
    // telemetry pump's timer (`emitBatch`'s `advanceSamples` call) so an
    // in-flight run can accumulate real samples and finish with something to
    // save — otherwise every `request_start_benchmark` immediately followed
    // by `stop_benchmark` would no-op (zero samples), and the "start a run
    // then queue another before it finishes" / "give/spawn-now while a
    // capture is in-flight" interleavings the brief calls for would never
    // actually overlap live simulated time.
    {
      cmd: '__advance_sim_clock__',
      build: () => ({ ms: randInt(rng, 0, 4000) }),
    },
  ];
}

function runHarnessAction(cmd: string, args: Record<string, unknown>): void {
  if (cmd === '__advance_sim_clock__') {
    if (sim !== null && sim.idleUntil === 0) {
      advanceSamples(sim, Date.now() + (args.ms as number));
    }
    return;
  }
  handleInvoke(cmd, args);
}

// ── Invariant checks ────────────────────────────────────────────────────

function assertInvariants(seed: number, step: number, log: LoggedAction[]): void {
  const fail = (message: string): never => {
    const tail = log.slice(-25);
    throw new Error(
      `${message}\nseed=${seed} step=${step}\nlast ${tail.length} action(s): ${JSON.stringify(tail)}`,
    );
  };

  // No duplicate run ids in History.
  const ids = history.map((e) => e.record.id);
  if (new Set(ids).size !== ids.length) {
    fail('duplicate run id(s) in History');
  }

  // No negative counts anywhere observable.
  if (demo.suiteQueue.length < 0 || demo.suiteTotal < 0) fail('negative suite count');
  if (demo.suiteQueue.length > demo.suiteTotal) fail('suite queue longer than its own total');
  if (sim !== null) {
    if (sim.sampleCount < 0 || sim.hitchCount < 0) fail('negative sim sample/hitch count');
    if (sim.samples.length > sim.sampleCount) fail('stored sample array longer than the true running count');
  }
  for (const scene of SCENES) {
    if (scene.waypoint_count < 0 || scene.cam_waypoint_count < 0) fail(`negative waypoint count on scene "${scene.name}"`);
    if (scene.waypoint_count !== scene.waypoints.length) {
      fail(`scene "${scene.name}" waypoint_count (${scene.waypoint_count}) != waypoints.length (${scene.waypoints.length})`);
    }
  }

  // No impossible run/suite/playback state combination.
  const runActive = sim !== null && sim.idleUntil === 0;
  if (runActive && demo.playing) fail('a benchmark run and a preview/drive/fly playback are active at once');
  if (runActive && demo.checkpointPending) fail('a benchmark is running while the checkpoint gate is still armed');
  if (demo.suiteActive && demo.suiteTotal === 0 && demo.suiteQueue.length === 0 && !runActive && !demo.checkpointPending) {
    // A suite reporting active with nothing queued and nothing running is
    // only valid for one tick right before advanceSuite ends it — handleInvoke
    // always calls advanceSuite synchronously after mutating the queue, so
    // this combination should never be observable between commands.
    fail('suite reports active with an empty queue/total and no run or checkpoint gate in flight');
  }

  // The pending camera-waypoint card's count must always match its own array.
  if (demo.pending !== null) {
    if (demo.pending.cam_waypoint_count !== demo.pending.cam_waypoints.length) {
      fail(
        `pending cam_waypoint_count (${demo.pending.cam_waypoint_count}) != cam_waypoints.length (${demo.pending.cam_waypoints.length})`,
      );
    }
    if (demo.pending.cam_waypoint_count < 0 || demo.pending.waypoint_count < 0) {
      fail('negative waypoint count on the pending card');
    }
    // No dangling/duplicate indices after reorder/remove: every stop is a
    // distinct, fully-populated row (reorder/remove only ever splice or
    // remap — never leave a hole).
    const seen = new Set<number>();
    for (const wp of demo.pending.cam_waypoints) {
      if (wp === undefined || wp === null) fail('a dangling (undefined) camera waypoint slot after reorder/remove');
      const key = wp.x * 1e6 + wp.y;
      // Not a strict dedup check (positions can legitimately repeat across a
      // generated orbit at radius 0), just a crash guard on the shape.
      seen.add(key);
    }
  }

  // Scene fingerprints are a deterministic pure function of scene identity:
  // same scene, same fingerprint, every time it's asked.
  for (const scene of SCENES) {
    const a = demoSceneFingerprint(scene);
    const b = demoSceneFingerprint(scene);
    if (a !== b) fail(`demoSceneFingerprint is non-deterministic for scene "${scene.name}"`);
  }
}

/**
 * The catalog-picker/give-spawn-now split's hard guardrail: a pure in-game
 * side effect (`give_weapon_by_name`/`spawn_vehicle_by_name`) must never
 * touch `demo.pending`'s `scene_state` — that's the separate "use for this
 * scene" capture path's job. Checked tightly around the two give/spawn
 * commands specifically (not just the general invariant pass), including
 * while a scene-state capture is in-flight (a pending card with a non-null
 * `scene_state`), which is exactly the interleaving the brief calls for.
 */
function runGiveOrSpawnAndCheckGuardrail(cmd: 'give_weapon_by_name' | 'spawn_vehicle_by_name', args: Record<string, unknown>, seed: number, step: number, log: LoggedAction[]): void {
  const before = demo.pending === null ? null : JSON.stringify(demo.pending.scene_state);
  handleInvoke(cmd, args);
  const after = demo.pending === null ? null : JSON.stringify(demo.pending.scene_state);
  if (before !== after) {
    const tail = log.slice(-25);
    throw new Error(
      `${cmd} mutated the pending scene's SceneState/fingerprint — give/spawn-now must be a pure in-game side effect\n` +
        `seed=${seed} step=${step}\nlast ${tail.length} action(s): ${JSON.stringify(tail)}`,
    );
  }
}

// ── The driver ──────────────────────────────────────────────────────────

/** True JS crashes (as opposed to the demo's own deliberate `throw new
 * Error(...)` guard rejections, which are part of the command contract and
 * expected to fire often under fuzzing) are the only thing that should stop
 * a sequence early. */
function isUnexpectedCrash(e: unknown): boolean {
  return e instanceof TypeError || e instanceof ReferenceError || e instanceof RangeError;
}

function runSequence(seed: number, steps: number): void {
  resetDemoState();
  const rng = mulberry32(seed);
  const actions = buildActions(rng);
  const log: LoggedAction[] = [];

  for (let i = 0; i < steps; i++) {
    const action = actions[Math.floor(rng() * actions.length)];
    const args = action.build();
    log.push({ cmd: action.cmd, args });

    try {
      if (action.cmd === 'give_weapon_by_name' || action.cmd === 'spawn_vehicle_by_name') {
        runGiveOrSpawnAndCheckGuardrail(action.cmd, args, seed, i, log);
      } else {
        runHarnessAction(action.cmd, args);
      }
    } catch (e) {
      if (isUnexpectedCrash(e)) {
        const tail = log.slice(-25);
        throw new Error(
          `unexpected crash (not a deliberate guard rejection) from "${action.cmd}": ${(e as Error).message}\n` +
            `seed=${seed} step=${i}\nlast ${tail.length} action(s): ${JSON.stringify(tail)}`,
          { cause: e },
        );
      }
      // A deliberate `throw new Error(...)` guard (busy/not-found/validation)
      // — exactly what the command contract documents; not a failure.
    }

    assertInvariants(seed, i, log);
  }
}

describe('demo-mode action-sequence fuzzing (app-wide)', () => {
  // A handful of different seeds, a few hundred actions each — bounded,
  // deterministic, and fast (well under a second per sequence; no real
  // timers or sleeps), rather than an unbounded property-based search.
  const SEEDS = [1, 2, 3, 4, 5, 6, 7, 8];
  const STEPS_PER_SEQUENCE = 400;

  for (const seed of SEEDS) {
    it(`holds every invariant over ${STEPS_PER_SEQUENCE} random actions (seed ${seed})`, () => {
      runSequence(seed, STEPS_PER_SEQUENCE);
    });
  }
});

describe('known issues surfaced by fuzzing (not fixed here — see comment)', () => {
  // Found at seed=75 with 2500 steps (a wider, ad hoc run; not one of the
  // seeds/step-counts above — raise STEPS_PER_SEQUENCE and widen SEEDS to
  // reproduce it directly from the generator). Minimized to the two root
  // causes below. `it.fails` keeps this a live, visible part of the suite:
  // it currently passes *because* the bug reproduces, and will start
  // failing the day someone fixes either root cause — a prompt to come
  // back and un-skip it rather than a silently-green gap in coverage.
  //
  // Root cause (two bugs compounding):
  //   1. `queue_reference_suite`'s busy guard only checks
  //      `runActive() || demo.playing` — unlike every sibling suite-queue
  //      command (`queue_matrix_suite`, `queue_custom_suite`,
  //      `queue_settings_sweep`, `queue_weather_settings_matrix`,
  //      `run_ab_session`), which also refuse while
  //      `demo.checkpointPending` is true. So queuing the reference suite
  //      while an unrelated checkpoint gate is still armed (unconfirmed,
  //      uncancelled) is allowed to proceed instead of being refused.
  //   2. `advanceSuite()` (demo/state.ts) hardcodes the reference suite's
  //      queue to scene indices `[0, 2, 3]` (ipc.ts's `queue_reference_suite`)
  //      with no revalidation against the *current* `SCENES` array. If a
  //      queued index no longer resolves (scenes deleted/reordered since
  //      queuing — `delete_scene` has no busy guard either), `advanceSuite`
  //      falls back to starting a run directly
  //      (`startRun(next, 0, 5000 + next)`) instead of arming the checkpoint
  //      gate — which also means it never clears a *pre-existing* armed gate.
  //
  // Together: a run can end up genuinely active (`sim.idleUntil === 0`)
  // while `demo.checkpointPending` is still true — the "in position?"
  // confirm prompt would show in the UI while a benchmark is already
  // running underneath it. This is a demo-side suite-advance bug, not
  // obviously one that also afflicts the real backend (its reference suite
  // matches scenes by template *name*, not by a raw index into a mutable
  // array) — flagged here rather than spuriously fixed, since the right
  // fix depends on a product decision this task shouldn't make alone:
  // should a stale queued scene be skipped, end the suite early, or refuse
  // the whole queue a priori? All three are reasonable; picking one isn't a
  // "small, clearly-scoped fix".
  it.fails('queue_reference_suite can leave a run active with the checkpoint gate still armed', () => {
    resetDemoState();
    handleInvoke('select_scene', { index: 0 });
    handleInvoke('request_start_benchmark', {}); // arms the gate; doesn't start a run yet
    expect(demo.checkpointPending).toBe(true);
    while (SCENES.length > 0) handleInvoke('delete_scene', { index: 0 }); // the queued indices go stale
    handleInvoke('queue_reference_suite', {}); // should refuse (gate armed) — currently doesn't
    const runActive = sim !== null && sim.idleUntil === 0;
    expect(runActive && demo.checkpointPending).toBe(false); // currently fails: both are true
  });
});
