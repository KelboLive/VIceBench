/**
 * History — the finished-run records the demo seeds on load, each backed by a
 * real sample series. Owns the mutable `history` array (the IPC handlers and
 * the live sim push/delete into it). Imports series/runid/data downward;
 * nothing here imports the live-sim or IPC modules, so no cycles.
 */

import type { EffectiveSettings, Hitch, RunRecord, Runner, SceneRow, Snapshot } from '../lib/api';
import { BUILD, HARDWARE, SCENES, SETTINGS_STATE, demoSceneFingerprint } from './data';
import { computeStats, generateSeries, type Series, type SeriesSpec } from './series';
import { makeRunId, toLocalRfc3339 } from './runid';

// ── History — four finished runs, each with a real sample series ────────

// Module-private: only this file's exported functions reference it in their
// signatures, and no consumer imports the type (tsc -b is noEmit, so a
// non-exported type in an exported signature is fine).
interface HistoryEntry {
  record: RunRecord;
  samples: Snapshot[];
  hitches: Hitch[];
}

export function makeRecord(
  scene: SceneRow,
  startedAt: Date,
  series: Series,
  runner: Runner,
  driverVersion: string | null,
  launchSummary: string | null,
  registryOverride: { sourceUrl: string; fetchedAt: string } | null = null,
): RunRecord {
  const stats = computeStats(series.samples, series.hitches);
  // Mirror `App::start_benchmark`'s effective-settings capture: every registry
  // setting resolved to its file value (here the demo's settings state), with
  // the registry provenance from the applied override (null = vendored). The
  // demo has no real settings.ini, so the values map is the demo's settings
  // state — representative, not a faithful file read.
  const effective: EffectiveSettings = {
    values: { ...SETTINGS_STATE.values },
    settings_ini_path: SETTINGS_STATE.path,
    runner_root: null,
    registry:
      registryOverride === null
        ? { kind: 'vendored', source_url: null, fetched_at: null }
        : {
            kind: 'override',
            source_url: registryOverride.sourceUrl,
            fetched_at: registryOverride.fetchedAt,
          },
  };
  return {
    id: makeRunId(scene.name, startedAt),
    scene_name: scene.name,
    scene_starting_checkpoint: scene.starting_checkpoint,
    scene_requires_mods: scene.requires_mods,
    scene_macro_hash: scene.content_hash,
    // The scene's full comparability identity (input + route + start state),
    // mirroring the backend stamping `Macro::scene_fingerprint()` at record
    // time.
    scene_fingerprint: demoSceneFingerprint(scene),
    runner,
    started_at: toLocalRfc3339(startedAt),
    duration_s: stats.duration_s,
    frame_source: 'PresentMon',
    target_exe: 'game_scarlett_master.exe',
    build: BUILD,
    hardware: HARDWARE,
    driver_version: driverVersion,
    settings_snapshot: SETTINGS_STATE.values,
    effective_settings: effective,
    ran_with_creator_settings: false,
    launch_summary: launchSummary,
    // Untagged by default — `finishRun` stamps the active A/B tag, mirroring
    // `App::stop_benchmark` reading `active_ab` at record time.
    ab_test_id: null,
    arm_id: null,
    matrix_weather: null,
    // Neutral contamination defaults — the demo has no background-load
    // sampler, mirroring the backend's pre-stamp state (false / None).
    contaminated: false,
    background_stats: null,
    low_pct_history: [],
    stats,
  };
}

export function buildHistory(): HistoryEntry[] {
  const now = Date.now();
  const specs: Array<{
    sceneIndex: number;
    hoursAgo: number;
    spec: SeriesSpec;
    runner: Runner;
    driver: string | null;
    launch: string | null;
  }> = [
    {
      // A repeat of scene 0 on a different runner and driver: this pair is
      // what makes the Repeated-runs aggregation panel and the Drivers
      // fairness warning reachable on load (select both scene-0 runs).
      sceneIndex: 0,
      hoursAgo: 1,
      spec: { seed: 505, frameMsCenter: 10.4, spikeChance: 0.009, count: 1200 },
      runner: 'larpcity',
      driver: 'GeForce 566.40',
      launch: 'C:\\Games\\LARPCity\\settings.ini · 14 settings',
    },
    {
      sceneIndex: 0,
      hoursAgo: 3,
      spec: { seed: 101, frameMsCenter: 10.2, spikeChance: 0.008, count: 1200 },
      runner: 'vodka',
      driver: 'GeForce 566.36',
      launch: 'vodka-launcher.exe --data-dir C:\\Games\\VODKA\\data',
    },
    {
      sceneIndex: 1,
      hoursAgo: 27,
      spec: { seed: 202, frameMsCenter: 11.3, spikeChance: 0.012, count: 1200 },
      runner: 'vodka',
      driver: 'GeForce 566.36',
      launch: 'vodka-launcher.exe --data-dir C:\\Games\\VODKA\\data',
    },
    {
      sceneIndex: 2,
      hoursAgo: 53,
      spec: { seed: 303, frameMsCenter: 13.9, spikeChance: 0.02, count: 1200 },
      runner: 'larpmorebetter',
      driver: 'GeForce 566.36',
      launch: 'C:\\Games\\larp-more-better\\settings.ini · 18 settings',
    },
    {
      sceneIndex: 3,
      hoursAgo: 98,
      spec: { seed: 404, frameMsCenter: 9.5, spikeChance: 0.006, count: 1200 },
      runner: 'vodka',
      driver: 'GeForce 566.36',
      launch: 'vodka-launcher.exe --data-dir C:\\Games\\VODKA\\data',
    },
  ];

  // specs are listed newest-first (1 h ago → 98 h ago), matching the run
  // store's started_at-descending sort, so History reads newest-first.
  return specs.map(({ sceneIndex, hoursAgo, spec, runner, driver, launch }) => {
    const series = generateSeries(spec);
    const startedAt = new Date(now - hoursAgo * 3600_000);
    return {
      record: makeRecord(SCENES[sceneIndex], startedAt, series, runner, driver, launch),
      samples: series.samples,
      hitches: series.hitches,
    };
  });
}

/** The live history the UI reads. `installDemo` seeds it via `setHistory`. */
export let history: HistoryEntry[] = [];
/** Goes up with every change, as `history_rev` does. */
export let historyRev = 0;

/** Replace the whole history (the only cross-module reassignment path). */
export function setHistory(entries: HistoryEntry[]): void {
  history = entries;
  historyRev += 1;
}
