/**
 * GENERATED FILE — do not edit by hand.
 *
 * Regenerate from the repo root:  node tools/gen-api.mjs
 * CI gate:                        node tools/gen-api.mjs --check
 *
 * Scraped from the 119 #[tauri::command]s in
 * src-tauri/src/commands/*.rs and the wire structs they reference. Every
 * command returns Result<T, String>; invoke turns that into Promise<T>.
 * Field names match the Rust structs verbatim (serde doesn't rename them);
 * JS method and arg names are camelCase — Tauri maps them back to the
 * snake_case wire keys.
 *
 * serde rendering: PathBuf → string, f32/f64/u32/u64/usize → number,
 * Option<T> → T | null. Enums keep variant names verbatim unless
 * #[serde(rename_all)] says otherwise. 64-bit values that exceed JS
 * safe-integer range stay decimal strings (resolve_vehicle_name); don't
 * "normalize" them to numbers.
 */
import { invoke as tauriInvoke } from '@tauri-apps/api/core';
import { reportCommandError } from './error-report';
import { withHistory } from './history-cache';

// Every command returns Result<T, String>; Tauri turns an Err into a rejected
// promise. Before it rejects, the error is reported to the backend's error log
// (fire-and-forget — see frontend/src/lib/error-report.ts), so a failed command
// leaves a durable trace next to the fading toast. This wrapper is emitted here
// rather than hand-written, so every command — current and future — is covered.
// The saved runs travel by themselves: see frontend/src/lib/history-cache.ts.
async function invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    const history = () => tauriInvoke<History>('list_history');
    return await withHistory(await tauriInvoke<T>(cmd, args), history);
  } catch (err) {
    reportCommandError(cmd, err);
    throw err;
  }
}

import type { FrameSourceKind, MessageKind, Runner, SceneState } from './types';

export type { FrameSourceKind, MessageKind, Runner, SceneState };

// ── Wire types (mirror the Rust structs) ─────────────────────────────────

export interface AbArm {
  arm_id: string;
  label: string;
  value: string | null;
}

export interface AbArmInput {
  arm_id: string;
  label: string;
}

export type AbAxis = 'Build' | 'Settings' | 'Weather' | 'Custom';

export interface AbTest {
  id: string;
  axis: AbAxis;
  scene_name: string;
  scene_macro_hash: string;
  scene_fingerprint: string;
  scene_starting_checkpoint: string;
  settings_snapshot: Record<string, string>;
  hardware: HardwareInfo;
  driver_version: string | null;
  arms: AbArm[];
  control_arm_id: string;
  repetitions: number;
  created_at: string;
  target_setting: string | null;
  weather: string | null;
}

export interface AbVerdict {
  test_id: string;
  axis: AbAxis;
  scene_name: string;
  control_arm_id: string;
  repetitions: number;
  fairness: FairnessItem[];
  arms: ArmSummary[];
  deltas: ArmDelta[];
  summary: string;
}

export interface ActiveAb {
  test_id: string;
  arm_id: string;
}

export interface AdapterRow {
  index: number;
  name: string;
  dedicated_vram_mb: number;
}

export interface AppConfig {
  runner: Runner | null;
  layer_roots: Record<string, string>;
  vicehook_plugin_dir: string | null;
  kerosene_addon_dir: string | null;
  target_exe: string;
  settings_ini_override: string | null;
  presentmon_exe: string | null;
  window_title_only: boolean;
  presentmon_template: string;
  hitch_floor_ms: number;
  hitch_multiplier: number;
  benchmark_duration_s: number;
  pre_roll_s: number;
  checkpoint_settle_s: number;
  cold_launch_settle_s: number;
  auto_confirm_checkpoint: boolean;
  auto_apply_additive: boolean;
  check_for_updates: boolean;
  vram_adapter_index: number;
  auto_detect_vram_adapter: boolean;
  recording_hotkey: string | null;
  hud_hotkey: string | null;
  game_menu_hotkey: string | null;
  cam_waypoint_hotkey: string | null;
  undo_cam_waypoint_hotkey: string | null;
  cam_waypoint_leg_increase_hotkey: string | null;
  cam_waypoint_leg_decrease_hotkey: string | null;
  freecam_overlay_detail_hotkey: string | null;
  freecam_ease: number;
  output_dir: string;
  scenes_dir: string;
  reference_scenes_dir: string;
  route_pack_dir: string;
  loop_scene_to_fill_duration: boolean;
  mid_recording_idle_trim_s: number;
  hud: HudConfig;
  onboarding_dismissed: boolean;
  clashing_hotkeys_moved: boolean;
  last_layer: Runner | null;
  started_with: Record<string, string[]>;
}

export interface AppState {
  config: AppConfig;
  setup_waiting: boolean;
  plugin_need: PluginNeed | null;
  hardware: HardwareInfo;
  runner: RunnerInfo;
  scenes: SceneRow[];
  selected_scene: number | null;
  recording_name: string;
  pending: PendingSummary | null;
  selected_template: number | null;
  templates: TemplateRow[];
  history: RunRecord[];
  history_rev: number;
  ab_tests: AbTest[];
  ab_tests_unreadable: number;
  watches: Watch[];
  watches_unreadable: number;
  drift: DriftVerdict[];
  active_ab: ActiveAb | null;
  settings: SettingsState;
  onboarding: OnboardingState | null;
  suite: SuiteStatus;
  checkpoint_pending: boolean;
  auto_apply: AutoApply | null;
  checkpoint_settle_remaining_s: number | null;
  creator_relaunch: CreatorRunPhase | null;
  creator_relaunch_cold_launch: boolean;
  run: RunStatus | null;
  run_tail: RunTail;
  recording: RecordingStatus;
  playing: boolean;
  attached: boolean;
  frame_source: FrameSourceKind | null;
  frame_time_column_missing: boolean;
  hotkey_label: string | null;
  hud_hotkey_label: string | null;
  cam_waypoint_hotkey_label: string | null;
  undo_cam_waypoint_hotkey_label: string | null;
  cam_waypoint_leg_increase_hotkey_label: string | null;
  cam_waypoint_leg_decrease_hotkey_label: string | null;
  freecam_overlay_detail_hotkey_label: string | null;
  leg_nudge_step_ms: number;
  min_leg_ms: number;
  max_leg_ms: number;
  listener_error: string | null;
  playback_error: string | null;
  hud_enabled: boolean;
  build_label: string;
  driver_label: string;
  message: Toast | null;
  error_log_count: number;
}

export interface AppUpdate {
  version: string;
  notes: string;
  page: string;
  can_install: boolean;
}

export interface ArmDelta {
  arm_id: string;
  label: string;
  is_control: boolean;
  avg_fps_delta: number;
  avg_fps_delta_pct: number;
  low_1pct_delta: number;
  frame_ms_p95_delta: number;
  call: VerdictCall;
  p_value: number | null;
  avg_fps_ci_low: number | null;
  avg_fps_ci_high: number | null;
  summary: string;
}

export interface ArmSummary {
  arm_id: string;
  label: string;
  is_control: boolean;
  run_count: number;
  avg_fps_median: number;
  avg_fps_min: number;
  avg_fps_max: number;
  low_1pct_median: number;
  frame_ms_p95_median: number;
  hitch_count_median: number;
  below_repetitions: boolean;
}

export interface AutoApply {
  applied: boolean;
  error: string | null;
}

export interface BackgroundStats {
  avg_cpu_percent: number;
  peak_cpu_percent: number;
  avg_ram_mb: number;
  peak_ram_mb: number;
  sample_count: number;
}

export interface BottleneckSummary {
  gpu_bound_percent: number | null;
  cpu_bound_percent: number | null;
  balanced_percent: number | null;
}

export interface BuildIdentity {
  git_describe: string | null;
  git_commit: string | null;
  git_dirty: boolean;
  exe_blake3: string | null;
  exe_size_bytes: number | null;
  exe_modified: string | null;
  label: string | null;
}

export interface CamWaypointRow {
  x: number;
  y: number;
  z: number;
  yaw: number;
  leg_ms: number | null;
  label: string | null;
}

export type CheckFix = 'PickLayer' | 'SetFolder' | 'InstallPlugins' | 'InstallPresentMon' | 'AllowFrameTimes';

export type CheckId = 'Layer' | 'Settings' | 'Saving' | 'Plugins' | 'FrameTimes' | 'Graphics' | 'Game' | 'InGame';

export interface CheckRow {
  id: CheckId;
  state: CheckState;
  says: string;
  fix: CheckFix | null;
}

export type CheckState = 'Good' | 'Warn' | 'Bad' | 'Waiting';

export interface ChoiceRow {
  text: string;
  value: number;
}

export interface CompanionPluginStatus {
  game_dir: string | null;
  game_dir_source: string | null;
  natives: PluginRowStatus;
  control: PluginRowStatus;
}

export type CreatorRunPhase = 'WaitGameClose' | 'WaitAttach' | 'SettingUp' | 'Running';

export interface CreatorSettings {
  runner: Runner;
  values: Record<string, string>;
  registry: RegistrySource;
  captured_at: string;
}

export type DriftCall = 'BaselineMissing' | 'NoComparison' | 'InsufficientData' | 'WithinNoise' | 'LikelyReal';

export interface DriftVerdict {
  watch_id: string;
  scene_name: string;
  scene_macro_hash: string;
  baseline_run_id: string;
  baseline_avg_fps: number;
  comparison_run_count: number;
  excluded_contaminated: number;
  comparison_avg_fps_median: number;
  avg_fps_delta: number;
  avg_fps_delta_pct: number;
  noise_band: number;
  call: DriftCall;
  summary: string;
}

export type DriveStyle = 'Calm' | 'Fast' | 'Getaway';

export interface EffectiveSettings {
  values: Record<string, string>;
  settings_ini_path: string | null;
  runner_root: string | null;
  registry: RegistrySource;
}

export interface FairnessItem {
  ok: boolean;
  label: string;
  detail: string;
}

export interface GpuStatsSummary {
  avg_util_percent: number | null;
  peak_util_percent: number | null;
  avg_power_watts: number | null;
  peak_power_watts: number | null;
  avg_core_clock_mhz: number | null;
  peak_core_clock_mhz: number | null;
  avg_mem_clock_mhz: number | null;
  peak_mem_clock_mhz: number | null;
  avg_temp_c: number | null;
  peak_temp_c: number | null;
}

export interface GpuTelemetry {
  util_percent: number | null;
  power_watts: number | null;
  core_clock_mhz: number | null;
  mem_clock_mhz: number | null;
  temp_c: number | null;
}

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

export interface History {
  rev: number;
  runs: RunRecord[];
}

export interface Hitch {
  t_ms: number;
  frame_ms: number;
  over_baseline_ms: number;
}

export interface HudConfig {
  corner: HudCorner;
  opacity: number;
  scale: number;
  show_graphics: boolean;
  tiles: HudTile[];
}

export type HudCorner = 'TopLeft' | 'TopRight' | 'BottomLeft' | 'BottomRight';

export interface HudTile {
  id: HudTileId;
  visible: boolean;
}

export type HudTileId = 'Fps' | 'Low1Pct' | 'Low01Pct' | 'Frame' | 'Cpu' | 'Vram' | 'Gpu' | 'Ram' | 'Hitches' | 'Freecam';

export interface KeroseneStatus {
  mods_dir: string | null;
  installed: boolean;
  asi_path: string | null;
  dll_installed: boolean;
  dll_path: string | null;
}

export interface LaunchOnlyRow {
  label: string;
  about: string;
  env: string | null;
}

export interface LayerFreshnessRow {
  runner: string;
  display_name: string;
  status: string;
  checked_at: string | null;
  source_url: string | null;
  setting_count: number | null;
  change_count: number;
  error: string | null;
}

export interface LocationCatalogEntry {
  region: string | null;
  raw_address: string | null;
  category: string;
  name: string;
  x: number | null;
  y: number | null;
  status: LocationStatus;
  source_id: string;
}

export type LocationStatus = 'Approximate' | 'Confirmed';

export interface LowPctPoint {
  t_ms: number;
  low_1pct_fps: number;
  low_0_1pct_fps: number;
}

export interface MetricSummary {
  metric: string;
  sample_count: number;
  min: number;
  max: number;
  avg: number;
  first_ns: number;
  last_ns: number;
}

export interface MetricVariance {
  run_count: number;
  mean: number;
  median: number;
  min: number;
  max: number;
  spread: number;
  std_dev: number;
  cv: number;
}

export interface OnboardingState {
  steps: OnboardingStep[];
  next_tab: string | null;
}

export interface OnboardingStep {
  label: string;
  done: boolean;
  tab: string;
  focus: StepFocus | null;
}

export interface OpenedScene {
  file: string;
  text: string;
}

export interface PendingSummary {
  duration_s: number;
  event_count: number;
  category: string;
  requires_mods: string[];
  starting_checkpoint: string;
  scene_state: SceneState | null;
  waypoint_count: number;
  cam_waypoint_count: number;
  last_cam_waypoint_leg_ms: number | null;
  cam_waypoints: CamWaypointRow[];
  waypoints: RouteWaypointRow[];
}

export type PlanKind = 'Drive' | 'Walk' | 'Fly';

export type PlanLook = 'Ahead' | 'Spot' | 'Sides' | 'Around';

export interface PlanPoint {
  x: number;
  y: number;
}

export interface PluginNeed {
  layer: string;
  trouble: PluginTrouble;
}

export interface PluginRowStatus {
  installed: boolean;
  asi_path: string | null;
  verified: boolean | null;
}

export type PluginTrouble = 'Twice' | 'CannotLoad' | 'Outdated' | 'Missing' | 'NotLoaded';

export interface PresentMonStatus {
  installed: boolean;
  exe_path: string | null;
}

export interface RecordingStatus {
  active: boolean;
  elapsed_s: number;
  event_count: number;
}

export interface RegistryDiffRow {
  added: RegistrySettingRow[];
  removed: RegistrySettingRow[];
  changed: RegistrySettingChangeRow[];
  renamed_added: RenamedKeyRow[];
  renamed_removed: RenamedKeyRow[];
  is_empty: boolean;
}

export type RegistryKind = 'vendored' | 'override';

export interface RegistrySettingChangeRow {
  key: string;
  before: RegistrySettingRow;
  after: RegistrySettingRow;
  fields: string[];
}

export interface RegistrySettingRow {
  key: string;
  label: string;
  about: string;
  page: 'picture' | 'untested';
  choices: ChoiceRow[];
  when: WhenRow;
  env: string | null;
}

export interface RegistrySource {
  kind: RegistryKind;
  source_url: string | null;
  fetched_at: string | null;
}

export interface RegistryUpdateCheck {
  source_url: string;
  fetched_at: string;
  setting_count: number;
  diff: RegistryDiffRow;
}

export interface RegistryUpdateStatus {
  active: boolean;
  source_url: string | null;
  fetched_at: string | null;
  check_pending: boolean;
}

export interface RenamedKeyRow {
  old: string;
  new: string;
}

export interface RepeatabilityReport {
  groups: SceneRepeatability[];
  single_run_scenes: number;
  contaminated_runs_excluded: number;
  avg_fps_cv_median: number | null;
}

export interface RouteWaypointRow {
  x: number;
  y: number;
  z: number;
  heading_deg: number;
}

export interface RunDetail {
  record: RunRecord;
  samples: Snapshot[];
  hitches: Hitch[];
  segments: SegmentStats[];
  metrics: MetricSummary[];
  metrics_skipped: number;
}

export interface RunRecord {
  id: string;
  scene_name: string;
  scene_starting_checkpoint: string;
  scene_requires_mods: string[];
  scene_macro_hash: string;
  scene_fingerprint: string;
  runner: Runner | null;
  started_at: string;
  duration_s: number;
  frame_source: FrameSourceKind | null;
  target_exe: string;
  build: BuildIdentity;
  hardware: HardwareInfo;
  driver_version: string | null;
  settings_snapshot: Record<string, string>;
  effective_settings: EffectiveSettings | null;
  ran_with_creator_settings: boolean;
  launch_summary: string | null;
  ab_test_id: string | null;
  arm_id: string | null;
  matrix_weather: string | null;
  contaminated: boolean;
  background_stats: BackgroundStats | null;
  stats: Stats;
  low_pct_history: LowPctPoint[];
}

export interface RunStatus {
  scene_name: string;
  scene_starting_checkpoint: string;
  scene_requires_mods: string[];
  elapsed_s: number;
  target_s: number;
  progress: number;
  sample_count: number;
  hitch_count: number;
  low_1pct_fps: number;
  low_0_1pct_fps: number;
}

export interface RunTail {
  samples: Snapshot[];
  hitches: Hitch[];
}

export interface RunnerInfo {
  pick: Runner | null;
  auto: Runner | null;
  options: RunnerOption[];
}

export interface RunnerOption {
  id: Runner;
  display_name: string;
  blurb: string;
}

export interface ScenePlan {
  name: string;
  kind: PlanKind;
  path: PlanPoint[];
  speed: number;
  style: DriveStyle;
  vehicle: string | null;
  height: number;
  tilt: number;
  look: PlanLook;
  spot: PlanPoint | null;
  end_height: number | null;
  lean: boolean;
  weather: string;
}

export interface SceneRepeatability {
  scene_name: string;
  scene_macro_hash: string;
  run_count: number;
  excluded_contaminated: number;
  avg_fps: MetricVariance;
  low_1pct_fps: MetricVariance;
  hitch_count: MetricVariance;
  mixed_hardware: boolean;
}

export interface SceneRow {
  name: string;
  category: string;
  requires_mods: string[];
  starting_checkpoint: string;
  duration_s: number;
  event_count: number;
  content_hash: string;
  scene_state: SceneState | null;
  creator_settings: CreatorSettings | null;
  recorded_at: string | null;
  layer: Runner | null;
  reference: boolean;
  waypoint_count: number;
  waypoints: RouteWaypointRow[];
  cam_waypoint_count: number;
  on_foot: boolean;
  needs_heights: boolean;
  vehicle_needs_kerosene: boolean;
}

export interface SegmentStats {
  index: number;
  frame_share_percent: number;
  stats: Stats;
}

export interface SettingRow {
  key: string;
  label: string;
  about: string;
  page: 'picture' | 'untested';
  choices: ChoiceRow[];
  when: WhenRow;
  env: string | null;
}

export interface SettingsState {
  path: string | null;
  values: Record<string, string>;
  pending: Record<string, string>;
  registry: SettingRow[];
  launch_only: LaunchOnlyRow[];
  has_registry: boolean;
}

export interface SetupCheck {
  rows: CheckRow[];
}

export type SharedKind = 'Recording' | 'Drive' | 'Walk' | 'Flight';

export interface SharedScene {
  name: string;
  added_as: string;
  already: boolean;
  kind: SharedKind;
  path: PlanPoint[];
  from_map: boolean;
  smooth: boolean;
  duration_s: number;
  vehicle: string | null;
  style: DriveStyle;
  weather: string;
  has_settings: boolean;
  needs_heights: boolean;
  vehicle_needs_kerosene: boolean;
  requires_mods: string[];
  layer: Runner | null;
  can_try: boolean;
  bytes: number;
}

export interface Snapshot {
  t_ms: number;
  fps: number;
  frame_ms: number;
  cpu_process_percent: number;
  cpu_system_percent: number;
  ram_process_mb: number;
  ram_system_used_mb: number;
  vram_used_mb: number;
  vram_budget_mb: number;
  vram_valid: boolean;
  gpu: GpuTelemetry;
}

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
  vram_budget_mb: number | null;
  vram_available: boolean;
  avg_ram_process_mb: number;
  peak_ram_process_mb: number;
  hitch_count: number;
  hitch_total_extra_ms: number;
  worst_hitch_ms: number;
  gpu: GpuStatsSummary;
  bottleneck: BottleneckSummary;
}

export interface StepFocus {
  card: string;
  row: string | null;
}

export interface SuiteStatus {
  active: boolean;
  remaining: number;
  total: number;
  current_scene: string | null;
  suite_kind_label: string | null;
}

export interface TemplateRow {
  name: string;
  category: string;
  requires: string[];
  targets: string;
  checklist: string[];
}

export interface Toast {
  text: string;
  kind: MessageKind;
}

export interface VehicleCatalogEntry {
  name: string;
  display: string;
  category: string;
  resolvable: boolean;
}

export type VerdictCall = 'Control' | 'LikelyReal' | 'WithinNoise' | 'InsufficientData';

export interface Watch {
  id: string;
  scene_name: string;
  scene_macro_hash: string;
  scene_fingerprint: string;
  baseline_run_id: string;
  created_at: string;
  note: string | null;
}

export interface WeaponCatalogEntry {
  name: string;
  category: string;
  maker: string | null;
  class: string | null;
  caliber: string | null;
  resolvable: boolean;
}

export interface WhenRow {
  kind: 'now' | 'reset' | 'start';
  reason: string | null;
}

// ── Command wrappers (one per #[tauri::command]) ─────────────────────────

export const api = {
  createAbTest: (sceneIndex: number, axis: AbAxis, arms: AbArmInput[], controlArmId: string, repetitions: number, targetSetting: string | null) => invoke<AppState>('create_ab_test', { sceneIndex, axis, arms, controlArmId, repetitions, targetSetting }),
  deleteAbTest: (id: string) => invoke<AppState>('delete_ab_test', { id }),
  setActiveAb: (testId: string, armId: string) => invoke<AppState>('set_active_ab', { testId, armId }),
  clearActiveAb: () => invoke<AppState>('clear_active_ab'),
  runAbSession: () => invoke<AppState>('run_ab_session'),
  abVerdict: (testId: string) => invoke<AbVerdict>('ab_verdict', { testId }),
  startTest: (sceneName: string, settingKey: string | null, values: string[], weathers: string[], repetitions: number) => invoke<AppState>('start_test', { sceneName, settingKey, values, weathers, repetitions }),
  continueTest: (testId: string) => invoke<AppState>('continue_test', { testId }),
  refreshHardware: () => invoke<AppState>('refresh_hardware'),
  listAdapters: () => invoke<AdapterRow[]>('list_adapters'),
  getState: () => invoke<AppState>('get_state'),
  dismissOnboarding: () => invoke<AppState>('dismiss_onboarding'),
  reopenOnboarding: () => invoke<AppState>('reopen_onboarding'),
  installReferencePack: () => invoke<AppState>('install_reference_pack'),
  installRoutePack: () => invoke<AppState>('install_route_pack'),
  pickFolder: () => invoke<string | null>('pick_folder'),
  pickFile: () => invoke<string | null>('pick_file'),
  reportFrontendError: (command: string, message: string) => invoke<void>('report_frontend_error', { command, message }),
  checkSetup: () => invoke<SetupCheck>('check_setup'),
  allowFrameTimes: () => invoke<void>('allow_frame_times'),
  problemReport: () => invoke<string>('problem_report'),
  exportReportPngDialog: (bytes: number[], defaultName: string) => invoke<AppState>('export_report_png_dialog', { bytes, defaultName }),
  exportReportHtmlDialog: (html: string, defaultName: string) => invoke<AppState>('export_report_html_dialog', { html, defaultName }),
  exportTextFileDialog: (text: string, defaultName: string) => invoke<AppState>('export_text_file_dialog', { text, defaultName }),
  requestStartBenchmark: () => invoke<AppState>('request_start_benchmark'),
  confirmCheckpoint: () => invoke<AppState>('confirm_checkpoint'),
  cancelCheckpoint: () => invoke<AppState>('cancel_checkpoint'),
  stopBenchmark: () => invoke<AppState>('stop_benchmark'),
  queueReferenceSuite: () => invoke<AppState>('queue_reference_suite'),
  queueCustomSuite: (sceneNames: string[], repetitions: number[]) => invoke<AppState>('queue_custom_suite', { sceneNames, repetitions }),
  cancelSuite: () => invoke<AppState>('cancel_suite'),
  cancelRelaunch: () => invoke<AppState>('cancel_relaunch'),
  setBuildLabel: (label: string) => invoke<AppState>('set_build_label', { label }),
  setDriverLabel: (label: string) => invoke<AppState>('set_driver_label', { label }),
  setBenchmarkDuration: (seconds: number) => invoke<AppState>('set_benchmark_duration', { seconds }),
  deleteRun: (id: string) => invoke<AppState>('delete_run', { id }),
  getRunDetail: (id: string) => invoke<RunDetail>('get_run_detail', { id }),
  findRuns: () => invoke<AppState>('find_runs'),
  listHistory: () => invoke<History>('list_history'),
  repeatabilityReport: () => invoke<RepeatabilityReport>('repeatability_report'),
  collectorStagingDir: () => invoke<string | null>('collector_staging_dir'),
  importRunDialog: () => invoke<AppState>('import_run_dialog'),
  importRunsFolderDialog: () => invoke<AppState>('import_runs_folder_dialog'),
  exportAllCsvDialog: () => invoke<AppState>('export_all_csv_dialog'),
  selectScene: (index: number | null) => invoke<AppState>('select_scene', { index }),
  deleteScene: (index: number) => invoke<AppState>('delete_scene', { index }),
  renameScene: (oldName: string, newName: string) => invoke<AppState>('rename_scene', { oldName, newName }),
  selectTemplate: (index: number | null) => invoke<AppState>('select_template', { index }),
  planScene: (plan: ScenePlan) => invoke<AppState>('plan_scene', { plan }),
  saveScene: (name: string, category: string, checkpoint: string, requires: string[], camEaseOverride: number | null) => invoke<AppState>('save_scene', { name, category, checkpoint, requires, camEaseOverride }),
  discardPending: () => invoke<AppState>('discard_pending'),
  startRecording: () => invoke<AppState>('start_recording'),
  stopRecording: () => invoke<AppState>('stop_recording'),
  startFreecamScene: () => invoke<AppState>('start_freecam_scene'),
  generateFreecamOrbit: (radius: number | null, height: number | null, pointCount: number | null, legMs: number | null) => invoke<AppState>('generate_freecam_orbit', { radius, height, pointCount, legMs }),
  addCamWaypoint: () => invoke<AppState>('add_cam_waypoint'),
  undoCamWaypoint: () => invoke<AppState>('undo_cam_waypoint'),
  removeCamWaypoint: (index: number) => invoke<AppState>('remove_cam_waypoint', { index }),
  moveCamWaypointUp: (index: number) => invoke<AppState>('move_cam_waypoint_up', { index }),
  moveCamWaypointDown: (index: number) => invoke<AppState>('move_cam_waypoint_down', { index }),
  setCamWaypointLeg: (index: number, legMs: number) => invoke<AppState>('set_cam_waypoint_leg', { index, legMs }),
  adjustLastCamWaypointLeg: (deltaMs: number) => invoke<AppState>('adjust_last_cam_waypoint_leg', { deltaMs }),
  removeCamWaypoints: (indices: number[]) => invoke<AppState>('remove_cam_waypoints', { indices }),
  reorderCamWaypoints: (newOrder: number[]) => invoke<AppState>('reorder_cam_waypoints', { newOrder }),
  setCamWaypointLabel: (index: number, label: string) => invoke<AppState>('set_cam_waypoint_label', { index, label }),
  jumpCamWaypointTo: (index: number) => invoke<AppState>('jump_cam_waypoint_to', { index }),
  previewPending: () => invoke<AppState>('preview_pending'),
  stopPreview: () => invoke<AppState>('stop_preview'),
  driveScene: (sceneName: string) => invoke<AppState>('drive_scene', { sceneName }),
  tryPlan: (plan: ScenePlan) => invoke<AppState>('try_plan', { plan }),
  flyScene: (sceneName: string) => invoke<AppState>('fly_scene', { sceneName }),
  capturePosition: () => invoke<AppState>('capture_position'),
  teleportToCatalogLocation: (x: number, y: number, sourceId: string) => invoke<AppState>('teleport_to_catalog_location', { x, y, sourceId }),
  captureWeapon: () => invoke<AppState>('capture_weapon'),
  captureWantedLevel: () => invoke<AppState>('capture_wanted_level'),
  captureVehicle: () => invoke<AppState>('capture_vehicle'),
  captureSceneState: () => invoke<AppState>('capture_scene_state'),
  clearSceneState: () => invoke<AppState>('clear_scene_state'),
  updateSceneState: (state: SceneState) => invoke<AppState>('update_scene_state', { state }),
  resolveVehicleName: (name: string) => invoke<string>('resolve_vehicle_name', { name }),
  resolveWeaponName: (name: string) => invoke<string>('resolve_weapon_name', { name }),
  listVehicleCatalog: () => invoke<VehicleCatalogEntry[]>('list_vehicle_catalog'),
  listWeaponCatalog: () => invoke<WeaponCatalogEntry[]>('list_weapon_catalog'),
  listLocationCatalog: () => invoke<LocationCatalogEntry[]>('list_location_catalog'),
  giveWeaponByName: (name: string) => invoke<AppState>('give_weapon_by_name', { name }),
  spawnVehicleByName: (name: string) => invoke<AppState>('spawn_vehicle_by_name', { name }),
  lookAtScene: (text: string) => invoke<SharedScene>('look_at_scene', { text }),
  sceneDetails: (name: string) => invoke<SharedScene>('scene_details', { name }),
  addScene: (text: string) => invoke<AppState>('add_scene', { text }),
  tryScene: (text: string) => invoke<AppState>('try_scene', { text }),
  takeOpenedScenes: () => invoke<OpenedScene[]>('take_opened_scenes'),
  pickSceneFiles: () => invoke<OpenedScene[]>('pick_scene_files'),
  copySceneFile: (name: string) => invoke<void>('copy_scene_file', { name }),
  exportSceneDialog: (sceneName: string) => invoke<AppState>('export_scene_dialog', { sceneName }),
  toggleHud: () => invoke<AppState>('toggle_hud'),
  hudClosed: () => invoke<AppState>('hud_closed'),
  saveSettings: () => invoke<AppState>('save_settings'),
  setSettingPending: (key: string, token: string) => invoke<AppState>('set_setting_pending', { key, token }),
  clearSettingsPending: () => invoke<AppState>('clear_settings_pending'),
  readSettingsRaw: () => invoke<string>('read_settings_raw'),
  writeSettingsRaw: (text: string) => invoke<AppState>('write_settings_raw', { text }),
  setRunnerPick: (runner: Runner | null) => invoke<AppState>('set_runner_pick', { runner }),
  saveAppConfig: (config: AppConfig) => invoke<AppState>('save_app_config', { config }),
  checkAppUpdate: () => invoke<AppUpdate | null>('check_app_update'),
  installAppUpdate: (version: string) => invoke<void>('install_app_update', { version }),
  pluginStatus: () => invoke<CompanionPluginStatus>('plugin_status'),
  installCompanionPlugin: (plugin: 'natives' | 'control') => invoke<AppState>('install_companion_plugin', { plugin }),
  installAllCompanionPlugins: () => invoke<AppState>('install_all_companion_plugins'),
  keroseneStatus: () => invoke<KeroseneStatus>('kerosene_status'),
  installKerosene: () => invoke<AppState>('install_kerosene'),
  presentmonStatus: () => invoke<PresentMonStatus>('presentmon_status'),
  installPresentmon: () => invoke<AppState>('install_presentmon'),
  checkRegistryUpdate: () => invoke<RegistryUpdateCheck>('check_registry_update'),
  applyRegistryUpdate: () => invoke<AppState>('apply_registry_update'),
  discardRegistryUpdate: () => invoke<AppState>('discard_registry_update'),
  registryUpdateStatus: () => invoke<RegistryUpdateStatus>('registry_update_status'),
  layerFreshness: () => invoke<LayerFreshnessRow[]>('layer_freshness'),
  setBaseline: (runId: string, note: string | null) => invoke<AppState>('set_baseline', { runId, note }),
  deleteBaseline: (id: string) => invoke<AppState>('delete_baseline', { id }),
};
