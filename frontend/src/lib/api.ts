/**
 * The Tauri command surface + wire types, mirroring `src-tauri/src/commands.rs`
 * and `src-tauri/src/telemetry.rs` one-for-one. Every mutation returns a
 * fresh `AppState`; the telemetry stream carries the live bits in between.
 *
 * Field names match the Rust structs exactly. serde renders `PathBuf` as a
 * string, `f32`/`f64`/`u32`/`u64`/`usize` as numbers, and `Option<T>` as
 * `T | null`. Enums without `#[serde(rename_all)]` keep their variant names
 * verbatim (`MessageKind` → "Info"/"Warn"/"Error", `FrameSourceKind` →
 * "WindowCaption"/"PresentMon"); `Runner` is lowercase.
 */
import { invoke } from '@tauri-apps/api/core';
import type { FrameSourceKind, MessageKind, Runner, SceneState } from './types';

export type { FrameSourceKind, MessageKind, Runner, SceneState };

// ── Wire types (mirror the Rust structs) ───────────────────────────────

/** `metrics::Snapshot` — one instant of the live readout. */
export interface Snapshot {
  t_ms: number;
  fps: number;
  frame_ms: number;
  cpu_process_percent: number;
  cpu_system_percent: number;
  ram_process_mb: number;
  ram_system_used_mb: number;
  vram_used_mb: number;
}

/** `metrics::Hitch` — one detected stutter. */
export interface Hitch {
  t_ms: number;
  frame_ms: number;
  /** How far over the rolling baseline this frame was, in ms. */
  over_baseline_ms: number;
}

/** `build_identity::BuildIdentity` — what the run actually ran on. */
export interface BuildIdentity {
  git_describe: string | null;
  git_commit: string | null;
  git_dirty: boolean;
  exe_blake3: string | null;
  exe_size_bytes: number | null;
  exe_modified: string | null;
  /** User-supplied label, purely for readability in History/Compare. */
  label: string | null;
}

/** `hardware::HardwareInfo` — the machine snapshot stamped onto every run. */
export interface HardwareInfo {
  cpu_name: string;
  logical_cores: number;
  physical_cores: number;
  ram_total_mb: number;
  os: string;
  gpu_name: string;
  gpu_vram_total_mb: number;
  tool_version: string;
}

/** `run_record::Stats` — the summary numbers for one finished run. */
export interface Stats {
  sample_count: number;
  duration_s: number;
  avg_fps: number;
  min_fps: number;
  max_fps: number;
  low_1pct_fps: number;
  low_0_1pct_fps: number;
  frame_ms_p50: number;
  frame_ms_p95: number;
  frame_ms_p99: number;
  avg_cpu_process_percent: number;
  peak_cpu_process_percent: number;
  avg_cpu_system_percent: number;
  avg_vram_mb: number;
  peak_vram_mb: number;
  avg_ram_process_mb: number;
  peak_ram_process_mb: number;
  hitch_count: number;
  hitch_total_extra_ms: number;
  worst_hitch_ms: number;
}

/** `run_record::RunRecord` — one row of History. */
export interface RunRecord {
  id: string;
  scene_name: string;
  scene_starting_checkpoint: string;
  scene_requires_mods: string[];
  scene_macro_hash: string;
  runner: Runner | null;
  started_at: string;
  duration_s: number;
  /** `null` when no frame-time source was active at stop (mirrors the Rust
   * `Option<FrameSourceKind>`); the live snapshot uses the same nullable type. */
  frame_source: FrameSourceKind | null;
  target_exe: string;
  build: BuildIdentity;
  hardware: HardwareInfo;
  driver_version: string | null;
  settings_snapshot: Record<string, string>;
  launch_summary: string | null;
  /** The A/B session this run was tagged with, if any (mirrors the Rust
   * `Option<String>`); null for untagged runs. Older records predate the
   * field — serde defaults it to null on the wire. */
  ab_test_id: string | null;
  /** The arm within that session, if tagged. */
  arm_id: string | null;
  stats: Stats;
}

// ── A/B testing (mirror ab_test.rs) ─────────────────────────────────────

/** What the experiment varies between arms. */
export type AbAxis = 'Build' | 'Settings' | 'Custom';

/** One arm of the experiment: a stable id runs are tagged with + a label. */
export interface AbArm {
  arm_id: string;
  label: string;
}

/** A persisted A/B session: pins scene + settings/hardware/driver at
 * creation, declares the axis, labels the arms. */
export interface AbTest {
  id: string;
  axis: AbAxis;
  scene_name: string;
  scene_macro_hash: string;
  scene_starting_checkpoint: string;
  settings_snapshot: Record<string, string>;
  hardware: HardwareInfo;
  driver_version: string | null;
  arms: AbArm[];
  /** Which arm the deltas are measured against. */
  control_arm_id: string;
  /** How many runs per arm the person intends to take. */
  repetitions: number;
  created_at: string;
  /** Settings-axis only: the one setting allowed to differ between arms. */
  target_setting: string | null;
}

/** Which session + arm runs started from now on are tagged with. */
export interface ActiveAb {
  test_id: string;
  arm_id: string;
}

/** The noise-band call for one arm's avg-FPS delta vs the control. */
export type VerdictCall = 'Control' | 'LikelyReal' | 'WithinNoise' | 'InsufficientData';

/** One arm's aggregated numbers across its eligible runs. */
export interface ArmSummary {
  arm_id: string;
  label: string;
  is_control: boolean;
  run_count: number;
  /** Median avg-FPS across the arm's runs — the headline number. */
  avg_fps_median: number;
  /** The arm's avg-FPS spread (min–max across runs) — the noise band. */
  avg_fps_min: number;
  avg_fps_max: number;
  low_1pct_median: number;
  frame_ms_p95_median: number;
  hitch_count_median: number;
  /** True when the arm hasn't reached the session's `repetitions` yet. */
  below_repetitions: boolean;
}

/** One arm's delta vs the control, with its noise-band call. */
export interface ArmDelta {
  arm_id: string;
  label: string;
  is_control: boolean;
  avg_fps_delta: number;
  avg_fps_delta_pct: number;
  low_1pct_delta: number;
  frame_ms_p95_delta: number;
  call: VerdictCall;
  /** A one-line, shareable summary of the call. */
  summary: string;
}

/** One line of the fairness checklist. */
export interface FairnessItem {
  ok: boolean;
  label: string;
  detail: string;
}

/** Everything the verdict card renders. */
export interface AbVerdict {
  test_id: string;
  axis: AbAxis;
  scene_name: string;
  control_arm_id: string;
  repetitions: number;
  fairness: FairnessItem[];
  arms: ArmSummary[];
  deltas: ArmDelta[];
  /** The overall shareable line for the card's header. */
  summary: string;
}

// ── HUD overlay customization (mirror app.rs) ───────────────────────────

/** Which screen corner the HUD overlay is anchored to. */
export type HudCorner = 'TopLeft' | 'TopRight' | 'BottomLeft' | 'BottomRight';

/** A stat tile the HUD overlay can show. */
export type HudTileId = 'Fps' | 'Frame' | 'Cpu' | 'Vram' | 'Ram' | 'Hitches';

/** One tile in the persisted arrangement: which tile, and whether it shows. */
export interface HudTile {
  id: HudTileId;
  visible: boolean;
}

/** Everything configurable about the HUD overlay's appearance. */
export interface HudConfig {
  corner: HudCorner;
  /** 0.2–1.0 — the overlay's opacity (CSS-side; the window is transparent). */
  opacity: number;
  /** 0.5–2.0 — the overlay's scale; the window is resized to match. */
  scale: number;
  /** Tile arrangement + visibility, in display order. */
  tiles: HudTile[];
}

/** `app::AppConfig` — everything persisted between launches. */
export interface AppConfig {
  runner: Runner | null;
  vodka_root: string | null;
  larp_more_better_root: string | null;
  larp_root: string | null;
  vicehook_plugin_dir: string | null;
  kerosene_addon_dir: string | null;
  target_exe: string;
  settings_ini_override: string | null;
  presentmon_exe: string | null;
  presentmon_template: string;
  hitch_floor_ms: number;
  hitch_multiplier: number;
  benchmark_duration_s: number;
  pre_roll_s: number;
  /** Settle window after a verified checkpoint's auto-apply before the measured
   * run starts on its own; 0 starts right away. */
  checkpoint_settle_s: number;
  vram_adapter_index: number;
  recording_hotkey: string | null;
  /** Global key that shows/hides the HUD overlay; null disables it. */
  hud_hotkey: string | null;
  output_dir: string;
  scenes_dir: string;
  reference_scenes_dir: string;
  loop_scene_to_fill_duration: boolean;
  mid_recording_idle_trim_s: number;
  /** The HUD overlay's appearance: corner, opacity, scale, tiles. */
  hud: HudConfig;
  onboarding_dismissed: boolean;
}

// ── Command wire payloads (mirror commands.rs) ─────────────────────────

export interface RunnerOption {
  id: Runner;
  display_name: string;
  blurb: string;
}

export interface RunnerInfo {
  /** The manual pick, if any. */
  pick: Runner | null;
  /** The layer in effect right now (pick, or auto-detect). */
  auto: Runner | null;
  options: RunnerOption[];
}

export interface SceneRow {
  name: string;
  category: string;
  requires_mods: string[];
  starting_checkpoint: string;
  duration_s: number;
  event_count: number;
  /** When the scene was recorded (RFC3339 or a plain date); null if unknown. */
  recorded_at: string | null;
  content_hash: string;
  scene_state: SceneState | null;
}

export interface TemplateRow {
  name: string;
  category: string;
  requires: string[];
  targets: string;
  checklist: string[];
}

export interface ChoiceRow {
  text: string;
  value: number;
}

export interface WhenRow {
  /** "now", "reset" or "start". */
  kind: 'now' | 'reset' | 'start';
  /** The reason a "start" change needs a restart, when there is one. */
  reason: string | null;
}

export interface SettingRow {
  key: string;
  label: string;
  about: string;
  /** "picture" or "untested" — the frontend splits "picture" into the
   * Picture / HDR tuning groups by key prefix, like the old UI did. */
  page: 'picture' | 'untested';
  choices: ChoiceRow[];
  when: WhenRow;
  env: string | null;
}

export interface LaunchOnlyRow {
  label: string;
  about: string;
  env: string | null;
}

export interface SettingsState {
  path: string | null;
  /** What's actually in the file right now. */
  values: Record<string, string>;
  /** What the editor would write if saved. */
  pending: Record<string, string>;
  /** The active runner's full registry surface, grouped by the frontend. */
  registry: SettingRow[];
  /** Settings the layer passes at launch instead of writing to the file. */
  launch_only: LaunchOnlyRow[];
}

export interface RunTail {
  samples: Snapshot[];
  hitches: Hitch[];
}

export interface RunDetail {
  record: RunRecord;
  samples: Snapshot[];
  hitches: Hitch[];
}

export interface AdapterRow {
  index: number;
  name: string;
  dedicated_vram_mb: number;
}

/** Everything the frontend needs to render all five tabs from scratch. */
export interface AppState {
  config: AppConfig;
  hardware: HardwareInfo;
  runner: RunnerInfo;
  scenes: SceneRow[];
  selected_scene: number | null;
  recording_name: string;
  pending: PendingSummary | null;
  selected_template: number | null;
  templates: TemplateRow[];
  history: RunRecord[];
  /** Every persisted A/B session, newest first (mirror ab_test.rs). */
  ab_tests: AbTest[];
  /** The session + arm runs started from now on are tagged with, if any. */
  active_ab: ActiveAb | null;
  settings: SettingsState;
  onboarding: OnboardingState | null;
  suite: SuiteStatus;
  checkpoint_pending: boolean;
  auto_apply: AutoApply | null;
  /** Seconds left in a verified checkpoint's settle window (auto-confirm
   * countdown), or null when no settle is pending. */
  checkpoint_settle_remaining_s: number | null;
  run: RunStatus | null;
  run_tail: RunTail;
  recording: RecordingStatus;
  /** Whether a scene-preview playback is currently running. */
  playing: boolean;
  attached: boolean;
  frame_source: FrameSourceKind | null;
  frame_time_column_missing: boolean;
  hotkey_label: string | null;
  /** The resolved HUD-toggle hotkey, if one is set; null when it's off or
   * its configured name didn't parse. */
  hud_hotkey_label: string | null;
  listener_error: string | null;
  playback_error: string | null;
  hud_enabled: boolean;
  plugin_overlay_on: boolean;
  build_label: string;
  driver_label: string;
  /** The current message slot, so a toast already on screen survives a reload. */
  message: Toast | null;
}

// ── Telemetry wire payloads (mirror telemetry.rs) ──────────────────────

export interface RunStatus {
  scene_name: string;
  scene_starting_checkpoint: string;
  scene_requires_mods: string[];
  elapsed_s: number;
  target_s: number;
  progress: number;
  sample_count: number;
  hitch_count: number;
}

export interface RecordingStatus {
  active: boolean;
  elapsed_s: number;
  event_count: number;
}

export interface PendingSummary {
  duration_s: number;
  event_count: number;
  category: string;
  requires_mods: string[];
  starting_checkpoint: string;
  scene_state: SceneState | null;
}

export interface Toast {
  text: string;
  kind: MessageKind;
}

export interface OnboardingStep {
  label: string;
  done: boolean;
  tab: string;
}

export interface OnboardingState {
  steps: OnboardingStep[];
  /** The tab the banner's "Next step" jumps to: the first unfinished step. */
  next_tab: string | null;
}

export interface AutoApply {
  applied: boolean;
  error: string | null;
}

export interface SuiteStatus {
  active: boolean;
  /** Scenes still queued (0 once the last scene has started). */
  remaining: number;
  total: number;
  /** The scene the suite is on right now, when active. */
  current_scene: string | null;
}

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
  suite: SuiteStatus;
}

/** `plugin_install::PluginRowStatus` — one plugin's row on the status card. */
export interface PluginRowStatus {
  /** Whether the plugin's `.asi` file is in place. */
  installed: boolean;
  /** Where the `.asi` lives (or would be installed to), when known. */
  asi_path: string | null;
}

/** `plugin_install::CompanionPluginStatus` — what the card renders. */
export interface CompanionPluginStatus {
  /** The game folder, if it could be found. */
  game_dir: string | null;
  /** How the game folder was found: "running process" or "launcher config". */
  game_dir_source: string | null;
  natives: PluginRowStatus;
  control: PluginRowStatus;
}

// ── Command wrappers ───────────────────────────────────────────────────

export const api = {
  getState: () => invoke<AppState>('get_state'),
  refreshHardware: () => invoke<AppState>('refresh_hardware'),
  dismissOnboarding: () => invoke<AppState>('dismiss_onboarding'),
  listAdapters: () => invoke<AdapterRow[]>('list_adapters'),

  selectScene: (index: number | null) => invoke<AppState>('select_scene', { index }),
  deleteScene: (index: number) => invoke<AppState>('delete_scene', { index }),
  /** Rename a saved scene's file and update references; names are raw. */
  renameScene: (oldName: string, newName: string) => invoke<AppState>('rename_scene', { oldName, newName }),
  selectTemplate: (index: number | null) => invoke<AppState>('select_template', { index }),
  savePendingScene: (name: string) => invoke<AppState>('save_pending_scene', { name }),
  discardPending: () => invoke<AppState>('discard_pending'),
  /** Stage the pending scene's category label (free text). */
  setPendingCategory: (name: string) => invoke<AppState>('set_pending_category', { name }),
  /** Stage the pending scene's starting checkpoint (free text). */
  setPendingCheckpoint: (name: string) => invoke<AppState>('set_pending_checkpoint', { name }),
  /** Stage the pending scene's required third-party tools. */
  setPendingRequires: (mods: string[]) => invoke<AppState>('set_pending_requires', { mods }),
  startRecording: () => invoke<AppState>('start_recording'),
  stopRecording: () => invoke<AppState>('stop_recording'),
  previewPending: () => invoke<AppState>('preview_pending'),
  stopPreview: () => invoke<AppState>('stop_preview'),
  capturePosition: () => invoke<AppState>('capture_position'),
  captureWeapon: () => invoke<AppState>('capture_weapon'),
  captureVehicle: () => invoke<AppState>('capture_vehicle'),
  /**
   * Confirm a vehicle name resolves via the backend's catalog. Returns the
   * 64-bit model key as a decimal string (it exceeds JS safe-integer range);
   * the caller only needs the success/failure to validate the name — scenes
   * store the name and the backend re-resolves it at apply time.
   */
  resolveVehicleName: (name: string) => invoke<string>('resolve_vehicle_name', { name }),
  clearSceneState: () => invoke<AppState>('clear_scene_state'),
  updateSceneState: (state: SceneState) => invoke<AppState>('update_scene_state', { state }),
  setPluginOverlay: (on: boolean) => invoke<AppState>('set_plugin_overlay', { on }),
  installReferencePack: () => invoke<AppState>('install_reference_pack'),
  importSceneDialog: () => invoke<AppState>('import_scene_dialog'),

  requestStartBenchmark: () => invoke<AppState>('request_start_benchmark'),
  confirmCheckpoint: () => invoke<AppState>('confirm_checkpoint'),
  cancelCheckpoint: () => invoke<AppState>('cancel_checkpoint'),
  stopBenchmark: () => invoke<AppState>('stop_benchmark'),
  queueReferenceSuite: () => invoke<AppState>('queue_reference_suite'),
  cancelSuite: () => invoke<AppState>('cancel_suite'),
  setBuildLabel: (label: string) => invoke<AppState>('set_build_label', { label }),
  setDriverLabel: (label: string) => invoke<AppState>('set_driver_label', { label }),
  setBenchmarkDuration: (seconds: number) => invoke<AppState>('set_benchmark_duration', { seconds }),

  toggleHud: () => invoke<AppState>('toggle_hud'),
  hudClosed: () => invoke<AppState>('hud_closed'),

  deleteRun: (id: string) => invoke<AppState>('delete_run', { id }),
  getRunDetail: (id: string) => invoke<RunDetail>('get_run_detail', { id }),
  importRunDialog: () => invoke<AppState>('import_run_dialog'),
  importRunsFolderDialog: () => invoke<AppState>('import_runs_folder_dialog'),
  exportAllCsvDialog: () => invoke<AppState>('export_all_csv_dialog'),

  // ── A/B testing ───────────────────────────────────────────────────────
  /** Creates a session pinned to the given scene; tags the next runs with
   * the control arm. `arms` carry snake_case keys (the wire struct). */
  createAbTest: (
    sceneIndex: number,
    axis: AbAxis,
    arms: Array<{ arm_id: string; label: string }>,
    controlArmId: string,
    repetitions: number,
    targetSetting: string | null,
  ) =>
    invoke<AppState>('create_ab_test', {
      sceneIndex,
      axis,
      arms,
      controlArmId,
      repetitions,
      targetSetting,
    }),
  deleteAbTest: (id: string) => invoke<AppState>('delete_ab_test', { id }),
  /** Tags runs started from now on with this session + arm. */
  setActiveAb: (testId: string, armId: string) =>
    invoke<AppState>('set_active_ab', { testId, armId }),
  /** Clears the tag — runs won't be attributed. */
  clearActiveAb: () => invoke<AppState>('clear_active_ab'),
  /** The verdict for one session, computed from the runs tagged with it. */
  abVerdict: (testId: string) => invoke<AbVerdict>('ab_verdict', { testId }),

  saveSettings: () => invoke<AppState>('save_settings'),
  /** Stage one setting edit; empty token = Default (key removed). */
  setSettingPending: (key: string, token: string) => invoke<AppState>('set_setting_pending', { key, token }),
  /** "Reset to Defaults": drop every staged edit. */
  clearSettingsPending: () => invoke<AppState>('clear_settings_pending'),

  setRunnerPick: (runner: Runner | null) => invoke<AppState>('set_runner_pick', { runner }),
  saveAppConfig: (config: AppConfig) => invoke<AppState>('save_app_config', { config }),

  /** Local-only companion-plugin status for the App-settings card. */
  pluginStatus: () => invoke<CompanionPluginStatus>('plugin_status'),
  /** Downloads + installs one plugin from the latest GitHub release. */
  installCompanionPlugin: (plugin: 'natives' | 'control') => invoke<AppState>('install_companion_plugin', { plugin }),

  pickFolder: () => invoke<string | null>('pick_folder'),
  pickFile: () => invoke<string | null>('pick_file'),
};
