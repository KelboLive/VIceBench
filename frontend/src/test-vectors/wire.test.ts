/**
 * Parity guard for the Rust↔TS wire shape. The same shared vectors
 * (src/test-vectors/appstate-vectors.json) that the Rust side asserts in
 * src-tauri/src/app.rs (`wire_vectors_match_rust_serialization`, via
 * `include_str!`) are asserted here against the TS wire types in
 * `lib/api.ts` / `lib/types.ts` — if one side drifts, one of the two suites
 * fails. That disagreement is the point.
 *
 * Two layers of checking:
 *  - Compile time: every wire interface gets a placeholder object typed
 *    against its TS interface, so TypeScript itself fails the build when a
 *    placeholder drifts from the types (a renamed or added field).
 *  - Runtime: `expectShape` walks each vector case and compares every nested
 *    object's key set against its placeholder's, plus enum-token membership
 *    against the hand-written token lists below.
 *
 * Exact values (the numbers and strings) are the Rust side's job — this file
 * pins the *shape*: field names, enum tokens, and which fields are nullable.
 */
import { describe, expect, it } from 'vitest';

import type {
  AbArm,
  AbAxis,
  AbTest,
  ActiveAb,
  AdapterRow,
  AppConfig,
  AppState,
  AutoApply,
  BuildIdentity,
  ChoiceRow,
  CreatorRunPhase,
  CreatorSettings,
  DriftVerdict,
  EffectiveSettings,
  FrameSourceKind,
  GraphicsConfig,
  HardwareInfo,
  Hitch,
  HudConfig,
  HudCorner,
  HudTile,
  HudTileId,
  LaunchOnlyRow,
  MessageKind,
  MetricSummary,
  OnboardingState,
  OnboardingStep,
  PendingSummary,
  RecordingStatus,
  RegistrySource,
  RunDetail,
  RunRecord,
  RunStatus,
  RunTail,
  Runner,
  RunnerInfo,
  RunnerOption,
  SceneRow,
  SceneState,
  SegmentStats,
  SettingRow,
  SettingsState,
  Snapshot,
  Stats,
  StepFocus,
  SuiteStatus,
  Telemetry,
  TemplateRow,
  Toast,
  Watch,
  WhenRow,
} from '../lib/api';

interface Case {
  name: string;
  description: string;
  expected: unknown;
}

interface Vectors {
  $comment: string;
  cases: Case[];
}

// Loaded through vite's eager glob rather than node:fs — same reason as
// lib/verdict.test.ts: tsconfig pins `types` to ["vite/client"], so
// @types/node isn't in the program. The glob is typed by vite/client.
const modules = import.meta.glob<{ default: Vectors }>('./appstate-vectors.json', {
  eager: true,
});
const vectors = Object.values(modules)[0].default;

/** Fetch one case's `expected` payload, failing loudly if it's missing. */
function expectedOf(name: string): unknown {
  const found = vectors.cases.find((c) => c.name === name);
  expect(found, `vector case "${name}" exists`).toBeDefined();
  return found!.expected;
}

const idle = expectedOf('appstate-idle') as AppState;
const runActive = expectedOf('appstate-run-active') as AppState;
const suiteActive = expectedOf('appstate-suite-active') as AppState;
const telemetry = expectedOf('telemetry') as Telemetry;
const hudConfigs = expectedOf('hud-config') as HudConfig[];
const runDetail = expectedOf('run-detail') as RunDetail;
const adapterRows = expectedOf('adapter-row') as AdapterRow[];

/**
 * Runtime half of the shape contract: every object in `actual` carries
 * exactly the key set its placeholder declares, and every nested object /
 * array element is walked the same way. A nullable field may be `null` in a
 * given case (the key-set check already pinned the field's presence); an
 * empty-object template marks a free-form `Record<string, string>` map
 * (settings snapshots, staged edits) whose keys are whatever the settings
 * file happens to hold.
 */
function expectShape(actual: unknown, template: object, path: string): void {
  expect(actual, `${path}: present`).not.toBeNull();
  expect(typeof actual, `${path}: is an object`).toBe('object');
  const actualObj = actual as Record<string, unknown>;
  const templateObj = template as Record<string, unknown>;
  expect(Object.keys(actualObj).sort(), `${path}: key set`).toEqual(
    Object.keys(templateObj).sort(),
  );
  for (const [key, templateValue] of Object.entries(templateObj)) {
    const actualValue = actualObj[key];
    if (Array.isArray(templateValue)) {
      expect(Array.isArray(actualValue), `${path}.${key}: is an array`).toBe(true);
      const sample = templateValue[0] as object | undefined;
      if (sample !== undefined && typeof sample === 'object') {
        (actualValue as unknown[]).forEach((element, i) =>
          expectShape(element, sample, `${path}.${key}[${i}]`),
        );
      }
    } else if (templateValue !== null && typeof templateValue === 'object') {
      if (Object.keys(templateValue as object).length === 0) {
        // Free-form map placeholder: shape is "an object", keys are free.
        expect(actualValue, `${path}.${key}: is a map`).not.toBeNull();
        expect(typeof actualValue, `${path}.${key}: is a map`).toBe('object');
      } else if (actualValue !== null) {
        // A nullable field may be null in a given case — nothing to walk.
        expectShape(actualValue, templateValue as object, `${path}.${key}`);
      }
    }
  }
}

// ── Shape placeholders (compile-time key-set enforcement) ────────────────
// Every wire interface gets one placeholder typed against its TS interface:
// TypeScript fails the build if a placeholder drifts from the types, and
// `expectShape` compares the vectors' key sets against these at runtime.

const hardwareShape: HardwareInfo = {
  cpu_name: '',
  logical_cores: 0,
  physical_cores: 0,
  ram_total_mb: 0,
  os: '',
  gpu_name: '',
  gpu_vram_total_mb: 0,
  tool_version: '',
};

const snapshotShape: Snapshot = {
  t_ms: 0,
  fps: 0,
  frame_ms: 0,
  cpu_process_percent: 0,
  cpu_system_percent: 0,
  ram_process_mb: 0,
  ram_system_used_mb: 0,
  vram_used_mb: 0,
  vram_budget_mb: 0,
  vram_valid: true,
  gpu: { util_percent: null, power_watts: null, core_clock_mhz: null, mem_clock_mhz: null, temp_c: null },
};

const hitchShape: Hitch = { t_ms: 0, frame_ms: 0, over_baseline_ms: 0 };

const buildIdentityShape: BuildIdentity = {
  git_describe: null,
  git_commit: null,
  git_dirty: false,
  exe_blake3: null,
  exe_size_bytes: null,
  exe_modified: null,
  label: null,
};

const statsShape: Stats = {
  sample_count: 0,
  duration_s: 0,
  avg_fps: 0,
  min_fps: 0,
  max_fps: 0,
  low_1pct_fps: 0,
  low_0_1pct_fps: 0,
  frame_ms_p50: 0,
  frame_ms_p95: 0,
  frame_ms_p99: 0,
  avg_cpu_process_percent: 0,
  peak_cpu_process_percent: 0,
  avg_cpu_system_percent: 0,
  avg_vram_mb: 0,
  peak_vram_mb: 0,
  vram_budget_mb: null,
  vram_available: true,
  avg_ram_process_mb: 0,
  peak_ram_process_mb: 0,
  hitch_count: 0,
  hitch_total_extra_ms: 0,
  worst_hitch_ms: 0,
  gpu: {
    avg_util_percent: null, peak_util_percent: null, avg_power_watts: null, peak_power_watts: null,
    avg_core_clock_mhz: null, peak_core_clock_mhz: null, avg_mem_clock_mhz: null, peak_mem_clock_mhz: null,
    avg_temp_c: null, peak_temp_c: null,
  },
  bottleneck: { gpu_bound_percent: null, cpu_bound_percent: null, balanced_percent: null },
};

const registrySourceShape: RegistrySource = {
  kind: 'vendored',
  source_url: null,
  fetched_at: null,
};

const effectiveSettingsShape: EffectiveSettings = {
  values: {},
  settings_ini_path: null,
  runner_root: null,
  registry: registrySourceShape,
};

const creatorSettingsShape: CreatorSettings = {
  runner: 'vodka',
  values: {},
  registry: registrySourceShape,
  captured_at: '',
};

const runRecordShape: RunRecord = {
  id: '',
  scene_name: '',
  scene_starting_checkpoint: '',
  scene_requires_mods: [],
  scene_macro_hash: '',
  scene_fingerprint: '',
  runner: null,
  started_at: '',
  duration_s: 0,
  frame_source: null,
  target_exe: '',
  build: buildIdentityShape,
  hardware: hardwareShape,
  driver_version: null,
  settings_snapshot: {},
  effective_settings: effectiveSettingsShape,
  ran_with_creator_settings: false,
  launch_summary: null,
  ab_test_id: null,
  arm_id: null,
  matrix_weather: null,
  contaminated: false,
  background_stats: null,
  low_pct_history: [],
  stats: statsShape,
};

const abArmShape: AbArm = { arm_id: '', label: '', value: null };

const abTestShape: AbTest = {
  id: '',
  axis: 'Build',
  scene_name: '',
  scene_macro_hash: '',
  scene_fingerprint: '',
  scene_starting_checkpoint: '',
  settings_snapshot: {},
  hardware: hardwareShape,
  driver_version: null,
  arms: [abArmShape],
  control_arm_id: '',
  repetitions: 0,
  created_at: '',
  target_setting: null,
  weather: null,
};

const activeAbShape: ActiveAb = { test_id: '', arm_id: '' };

const watchShape: Watch = {
  id: '',
  scene_name: '',
  scene_macro_hash: '',
  scene_fingerprint: '',
  baseline_run_id: '',
  created_at: '',
  note: null,
};

const driftVerdictShape: DriftVerdict = {
  watch_id: '',
  scene_name: '',
  scene_macro_hash: '',
  baseline_run_id: '',
  baseline_avg_fps: 0,
  comparison_run_count: 0,
  excluded_contaminated: 0,
  comparison_avg_fps_median: 0,
  avg_fps_delta: 0,
  avg_fps_delta_pct: 0,
  noise_band: 0,
  call: 'NoComparison',
  summary: '',
};

const sceneStateShape: SceneState = {
  x: 0,
  y: 0,
  z: 0,
  heading: 0,
  location_catalog_id: null,
  weather: '',
  weather_frozen: false,
  clear_wanted_level: false,
  captured_wanted_level: null,
  vehicle_model_key: null,
  vehicle_name: null,
  weapon_hash: null,
  weapon_name: null,
  invincible: false,
};

const sceneRowShape: SceneRow = {
  name: '',
  category: '',
  requires_mods: [],
  starting_checkpoint: '',
  duration_s: 0,
  event_count: 0,
  recorded_at: null,
  content_hash: '',
  scene_state: sceneStateShape,
  creator_settings: creatorSettingsShape,
  layer: null,
  reference: false,
  waypoint_count: 0,
  waypoints: [],
  cam_waypoint_count: 0,
  on_foot: false,
  needs_heights: false,
  vehicle_needs_kerosene: false,
};

const templateRowShape: TemplateRow = {
  name: '',
  category: '',
  requires: [],
  targets: '',
  checklist: [],
};

const runnerOptionShape: RunnerOption = { id: 'vodka', display_name: '', blurb: '' };

const runnerInfoShape: RunnerInfo = { pick: null, auto: null, options: [runnerOptionShape] };

const choiceRowShape: ChoiceRow = { text: '', value: 0 };

const whenRowShape: WhenRow = { kind: 'now', reason: null };

const settingRowShape: SettingRow = {
  key: '',
  label: '',
  about: '',
  page: 'picture',
  choices: [choiceRowShape],
  when: whenRowShape,
  env: null,
};

const launchOnlyRowShape: LaunchOnlyRow = { label: '', about: '', env: null };

const settingsStateShape: SettingsState = {
  path: null,
  values: {},
  pending: {},
  registry: [settingRowShape],
  launch_only: [launchOnlyRowShape],
  has_registry: false,
};

const runTailShape: RunTail = { samples: [snapshotShape], hitches: [hitchShape] };

const segmentStatsShape: SegmentStats = {
  index: 0,
  frame_share_percent: 25,
  stats: statsShape,
};

const metricSummaryShape: MetricSummary = {
  metric: 'gpu_temp_c',
  sample_count: 2,
  min: 61.5,
  max: 62,
  avg: 61.75,
  first_ns: 1734720000000000,
  last_ns: 1734720100000000,
};

const runDetailShape: RunDetail = {
  record: runRecordShape,
  samples: [snapshotShape],
  hitches: [hitchShape],
  segments: [segmentStatsShape],
  metrics: [metricSummaryShape],
  metrics_skipped: 0,
};

const adapterRowShape: AdapterRow = { index: 0, name: '', dedicated_vram_mb: 0 };

const hudTileShape: HudTile = { id: 'Fps', visible: true };

const hudConfigShape: HudConfig = {
  corner: 'TopLeft',
  opacity: 1,
  scale: 1,
  show_graphics: true,
  tiles: [hudTileShape],
};

const appConfigShape: AppConfig = {
  runner: null,
  layer_roots: {},
  vicehook_plugin_dir: null,
  kerosene_addon_dir: null,
  target_exe: '',
  settings_ini_override: null,
  presentmon_exe: null,
  window_title_only: false,
  presentmon_template: '',
  hitch_floor_ms: 0,
  hitch_multiplier: 0,
  benchmark_duration_s: 0,
  pre_roll_s: 0,
  checkpoint_settle_s: 0,
  cold_launch_settle_s: 20,
  auto_confirm_checkpoint: false,
  auto_apply_additive: false,
  check_for_updates: true,
  vram_adapter_index: 0,
  auto_detect_vram_adapter: true,
  recording_hotkey: null,
  hud_hotkey: null,
  game_menu_hotkey: 'BackSlash',
  cam_waypoint_hotkey: null,
  undo_cam_waypoint_hotkey: null,
  cam_waypoint_leg_increase_hotkey: null,
  cam_waypoint_leg_decrease_hotkey: null,
  freecam_overlay_detail_hotkey: null,
  freecam_ease: 0.18,
  output_dir: '',
  scenes_dir: '',
  reference_scenes_dir: '',
  route_pack_dir: '',
  loop_scene_to_fill_duration: false,
  mid_recording_idle_trim_s: 0,
  hud: hudConfigShape,
  onboarding_dismissed: false,
  clashing_hotkeys_moved: true,
  last_layer: null,
  started_with: {},
};

const stepFocusShape: StepFocus = { card: '', row: null };

const onboardingStepShape: OnboardingStep = {
  label: '',
  done: false,
  tab: '',
  focus: stepFocusShape,
};

const onboardingStateShape: OnboardingState = {
  steps: [onboardingStepShape],
  next_tab: null,
};

const suiteStatusShape: SuiteStatus = {
  active: false,
  remaining: 0,
  total: 0,
  current_scene: null,
  suite_kind_label: null,
};

const autoApplyShape: AutoApply = { applied: false, error: null };

const runStatusShape: RunStatus = {
  scene_name: '',
  scene_starting_checkpoint: '',
  scene_requires_mods: [],
  low_1pct_fps: 0,
  low_0_1pct_fps: 0,
  elapsed_s: 0,
  target_s: 0,
  progress: 0,
  sample_count: 0,
  hitch_count: 0,
};

const recordingStatusShape: RecordingStatus = { active: false, elapsed_s: 0, event_count: 0 };

const pendingSummaryShape: PendingSummary = {
  duration_s: 0,
  event_count: 0,
  category: '',
  requires_mods: [],
  starting_checkpoint: '',
  scene_state: sceneStateShape,
  waypoint_count: 0,
  cam_waypoint_count: 0,
  last_cam_waypoint_leg_ms: null,
  cam_waypoints: [],
  waypoints: [],
};

const toastShape: Toast = { text: '', kind: 'Info' };

const graphicsShape: GraphicsConfig = {
  upscaler: null,
  upscaler_mode: null,
  frame_generation: null,
  frame_generator: null,
};

const appStateShape: AppState = {
  config: appConfigShape,
  setup_waiting: false,
  plugin_need: null,
  hardware: hardwareShape,
  runner: runnerInfoShape,
  scenes: [sceneRowShape],
  selected_scene: null,
  recording_name: '',
  pending: pendingSummaryShape,
  selected_template: null,
  templates: [templateRowShape],
  history: [runRecordShape],
  history_rev: 0,
  ab_tests: [abTestShape],
  ab_tests_unreadable: 0,
  watches: [watchShape],
  watches_unreadable: 0,
  drift: [driftVerdictShape],
  active_ab: activeAbShape,
  settings: settingsStateShape,
  onboarding: onboardingStateShape,
  suite: suiteStatusShape,
  checkpoint_pending: false,
  auto_apply: autoApplyShape,
  checkpoint_settle_remaining_s: null,
  creator_relaunch: null,
  creator_relaunch_cold_launch: false,
  run: runStatusShape,
  run_tail: runTailShape,
  recording: recordingStatusShape,
  playing: false,
  attached: false,
  frame_source: null,
  frame_time_column_missing: false,
  hotkey_label: null,
  hud_hotkey_label: null,
  cam_waypoint_hotkey_label: null,
  undo_cam_waypoint_hotkey_label: null,
  cam_waypoint_leg_increase_hotkey_label: null,
  cam_waypoint_leg_decrease_hotkey_label: null,
  freecam_overlay_detail_hotkey_label: null,
  leg_nudge_step_ms: 250,
  min_leg_ms: 500,
  max_leg_ms: 30_000,
  listener_error: null,
  playback_error: null,
  hud_enabled: false,
  build_label: '',
  driver_label: '',
  message: toastShape,
  error_log_count: 0,
};

const telemetryShape: Telemetry = {
  attached: false,
  run: runStatusShape,
  latest: snapshotShape,
  new_samples: [snapshotShape],
  new_hitches: [hitchShape],
  recording: recordingStatusShape,
  playing: false,
  pending: pendingSummaryShape,
  toast: toastShape,
  onboarding: onboardingStateShape,
  finished_run_id: null,
  checkpoint_pending: false,
  auto_apply: autoApplyShape,
  checkpoint_settle_remaining_s: null,
  creator_relaunch: null,
  creator_relaunch_cold_launch: false,
  suite: suiteStatusShape,
  graphics: graphicsShape,
  error_log_count: 0,
};

// ── Enum tokens (hand-written TS lists vs the vectors) ───────────────────

const RUNNER_TOKENS: readonly Runner[] = ['vodka', 'larpmorebetter', 'larpcity', 'darner'];
const MESSAGE_KIND_TOKENS: readonly MessageKind[] = ['Info', 'Warn', 'Error'];
const FRAME_SOURCE_TOKENS: readonly FrameSourceKind[] = ['WindowCaption', 'PresentMon'];
const AB_AXIS_TOKENS: readonly AbAxis[] = ['Build', 'Settings', 'Custom'];
const CREATOR_PHASE_TOKENS: readonly CreatorRunPhase[] = ['WaitGameClose', 'WaitAttach', 'SettingUp', 'Running'];
const WHEN_KIND_TOKENS = ['now', 'reset', 'start'] as const;
const SETTING_PAGE_TOKENS = ['picture', 'untested'] as const;
const HUD_CORNER_TOKENS: readonly HudCorner[] = ['TopLeft', 'TopRight', 'BottomLeft', 'BottomRight'];
const HUD_TILE_ID_TOKENS: readonly HudTileId[] = [
  'Fps',
  'Low1Pct',
  'Low01Pct',
  'Frame',
  'Cpu',
  'Vram',
  'Gpu',
  'Ram',
  'Hitches',
  'Freecam',
];

describe('wire shapes — shared parity vectors (Rust mirror: app.rs)', () => {
  it('the vector file is not empty', () => {
    expect(vectors.cases.length).toBeGreaterThan(0);
  });

  it('appstate-idle: the empty/None shape of every AppState field', () => {
    expectShape(idle, appStateShape, 'appstate-idle');
  });

  it('appstate-run-active: scenes, history, settings registry, onboarding, a live run', () => {
    expectShape(runActive, appStateShape, 'appstate-run-active');
  });

  it('appstate-suite-active: A/B sessions (Settings + Custom axes), suite status, WindowCaption timing', () => {
    expectShape(suiteActive, appStateShape, 'appstate-suite-active');
  });

  it('telemetry: every batch field, populated', () => {
    expectShape(telemetry, telemetryShape, 'telemetry');
  });

  it('hud-config: all four corners; TopRight pins tile reorder + a hidden tile', () => {
    expect(hudConfigs.length).toBe(4);
    hudConfigs.forEach((config, i) => expectShape(config, hudConfigShape, `hud-config[${i}]`));
  });

  it('run-detail: record + samples + hitches, with A/B session stamping', () => {
    expectShape(runDetail, runDetailShape, 'run-detail');
  });

  it('adapter-row: one discrete GPU and one software adapter', () => {
    expect(adapterRows.length).toBe(2);
    adapterRows.forEach((row, i) => expectShape(row, adapterRowShape, `adapter-row[${i}]`));
  });
});

describe('wire enum tokens — hand-written TS lists vs the vectors', () => {
  it('Runner: lowercase tokens, all built-in layers, in auto-detect order', () => {
    expect(runActive.runner.options.map((option) => option.id)).toEqual(RUNNER_TOKENS);
  });

  it('MessageKind: PascalCase tokens, every severity appears', () => {
    const kinds = new Set<MessageKind>([
      idle.message!.kind,
      runActive.message!.kind,
      suiteActive.message!.kind,
      telemetry.toast!.kind,
    ]);
    expect([...kinds].sort()).toEqual([...MESSAGE_KIND_TOKENS].sort());
  });

  it('FrameSourceKind: variant names verbatim; idle has none', () => {
    expect(idle.frame_source).toBeNull();
    const sources = new Set<FrameSourceKind>([runActive.frame_source!, suiteActive.frame_source!]);
    expect([...sources].sort()).toEqual([...FRAME_SOURCE_TOKENS].sort());
  });

  it('AbAxis: the suite-active case covers Settings + Custom (Build is pinned by verdict-vectors.json)', () => {
    const axes = new Set<AbAxis>(suiteActive.ab_tests.map((test) => test.axis));
    for (const axis of axes) {
      expect(AB_AXIS_TOKENS).toContain(axis);
    }
    expect([...axes].sort()).toEqual(['Custom', 'Settings']);
  });

  it('CreatorRunPhase: PascalCase tokens verbatim; idle has none, run-active is Running', () => {
    expect(idle.creator_relaunch).toBeNull();
    expect(runActive.creator_relaunch).toBe('Running');
    expect(CREATOR_PHASE_TOKENS).toContain(runActive.creator_relaunch!);
  });

  it('SceneRow.creator_settings: the run-active scene carries a VODKA capture', () => {
    const captured = runActive.scenes[0]!.creator_settings!;
    expect(captured.runner).toBe('vodka');
    expect(Object.keys(captured.values).sort()).toEqual(['display_mode', 'hdr']);
    expect(captured.registry.kind).toBe('vendored');
  });

  it('SceneRow.layer: the run-active scene pins the layer it was recorded on', () => {
    expect(runActive.scenes[0]!.layer).toBe('vodka');
  });

  it('WhenRow.kind: now/reset/start all appear in the registry', () => {
    const kinds = new Set(runActive.settings.registry.map((row) => row.when.kind));
    expect([...kinds].sort()).toEqual([...WHEN_KIND_TOKENS].sort());
  });

  it('SettingRow.page: picture/untested both appear in the registry', () => {
    const pages = new Set(runActive.settings.registry.map((row) => row.page));
    expect([...pages].sort()).toEqual([...SETTING_PAGE_TOKENS].sort());
  });

  it('HudCorner: all four corners, in order', () => {
    expect(hudConfigs.map((config) => config.corner)).toEqual(HUD_CORNER_TOKENS);
  });

  it('HudTileId: every tile id appears across the corners', () => {
    const ids = new Set<HudTileId>(
      hudConfigs.flatMap((config) => config.tiles.map((tile) => tile.id)),
    );
    expect([...ids].sort()).toEqual([...HUD_TILE_ID_TOKENS].sort());
  });
});