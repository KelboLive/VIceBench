/**
 * Shared AppState fixture for tests that stub `api.getState`.
 *
 * WHY this module exists: every test file that boots the store used to carry
 * its own copy of the full AppState wire-shape literal, so adding or renaming
 * a wire field meant hunting down and hand-updating each copy. One factory
 * typed against `AppState` is the single source of truth for the shape — tsc
 * fails here the moment the wire shape changes — and each test only spells out
 * the fields it cares about via `overrides`.
 */
import type { AppState, DriftVerdict, RunRecord, RunStatus, TemplateRow, Telemetry, Watch } from './lib/api';

/** Minimal-but-complete TemplateRow; tsc fails if a wire field is missing. */
export function makeTemplate(name: string): TemplateRow {
  return { name, category: '', requires: [], targets: '', checklist: [] };
}

/** Minimal-but-complete RunStatus; tsc fails if a wire field is missing. */
export function makeRunStatus(overrides?: Partial<RunStatus>): RunStatus {
  return {
    scene_name: 'Test Scene',
    scene_starting_checkpoint: '',
    scene_requires_mods: [],
    low_1pct_fps: 0,
    low_0_1pct_fps: 0,
    elapsed_s: 0,
    target_s: 30,
    progress: 0,
    sample_count: 0,
    hitch_count: 0,
    ...overrides,
  };
}

/** Minimal-but-complete Telemetry batch; tsc fails if a wire field is missing. */
export function makeTelemetry(overrides?: Partial<Telemetry>): Telemetry {
  return {
    attached: false,
    run: null,
    latest: null,
    new_samples: [],
    new_hitches: [],
    recording: { active: false, elapsed_s: 0, event_count: 0 },
    playing: false,
    pending: null,
    toast: null,
    onboarding: null,
    finished_run_id: null,
    checkpoint_pending: false,
    auto_apply: null,
    checkpoint_settle_remaining_s: null,
    creator_relaunch: null,
    creator_relaunch_cold_launch: false,
    suite: { active: false, remaining: 0, total: 0, current_scene: null, suite_kind_label: null },
    graphics: { upscaler: null, upscaler_mode: null, frame_generation: null, frame_generator: null },
    error_log_count: 0,
    ...overrides,
  };
}

/** Minimal-but-complete AppState; tsc fails if a wire field is missing. */
export function makeAppState(overrides?: Partial<AppState>): AppState {
  return {
    config: {
      runner: null,
      layer_roots: {},
      vicehook_plugin_dir: null,
      kerosene_addon_dir: null,
      target_exe: '',
      settings_ini_override: null,
      presentmon_exe: null,
      window_title_only: false,
      presentmon_template: '',
      hitch_floor_ms: 2,
      hitch_multiplier: 2,
      benchmark_duration_s: 30,
      pre_roll_s: 2,
      checkpoint_settle_s: 0,
      cold_launch_settle_s: 20,
      vram_adapter_index: 0,
      recording_hotkey: null,
      hud_hotkey: null,
      game_menu_hotkey: null,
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
      hud: { corner: 'BottomRight', opacity: 0.8, scale: 1, show_graphics: true, tiles: [] },
      auto_confirm_checkpoint: false,
      auto_apply_additive: false,
      check_for_updates: true,
      auto_detect_vram_adapter: true,
      onboarding_dismissed: false,
      clashing_hotkeys_moved: true,
      last_layer: null,
      started_with: {},
    },
    setup_waiting: false,
    plugin_need: null,
    hardware: {
      cpu_name: 'Test CPU',
      logical_cores: 8,
      physical_cores: 8,
      ram_total_mb: 32768,
      os: 'Windows 11',
      gpu_name: 'Test GPU',
      gpu_vram_total_mb: 8192,
      tool_version: '0.3.1',
    },
    runner: { pick: null, auto: null, options: [] },
    scenes: [],
    selected_scene: null,
    recording_name: '',
    pending: null,
    selected_template: null,
    templates: [],
    history: [],
    ab_tests: [],
    ab_tests_unreadable: 0,
    active_ab: null,
    watches: [],
    watches_unreadable: 0,
    drift: [],
    settings: { path: null, values: {}, pending: {}, registry: [], launch_only: [], has_registry: false },
    onboarding: null,
    suite: { active: false, remaining: 0, total: 0, current_scene: null, suite_kind_label: null },
    checkpoint_pending: false,
    auto_apply: null,
    checkpoint_settle_remaining_s: null,
    creator_relaunch: null,
    creator_relaunch_cold_launch: false,
    run: null,
    run_tail: { samples: [], hitches: [] },
    recording: { active: false, elapsed_s: 0, event_count: 0 },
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
    message: null,
    error_log_count: 0,
    ...overrides,
  };
}

/** Minimal-but-complete RunRecord; tsc fails if a wire field is missing. */
export function makeRunRecord(overrides?: Partial<RunRecord>): RunRecord {
  return {
    id: 'run-1',
    scene_name: 'Downtown Drive',
    scene_starting_checkpoint: 'Downtown bookmark',
    scene_requires_mods: [],
    scene_macro_hash: 'hash-1',
    scene_fingerprint: '',
    runner: 'vodka',
    started_at: '2026-12-17T12:00:00-05:00',
    duration_s: 60,
    frame_source: 'PresentMon',
    target_exe: 'game_scarlett_master.exe',
    build: {
      git_describe: null,
      git_commit: null,
      git_dirty: false,
      exe_blake3: null,
      exe_size_bytes: null,
      exe_modified: null,
      label: null,
    },
    hardware: {
      cpu_name: 'Test CPU',
      logical_cores: 16,
      physical_cores: 8,
      ram_total_mb: 32768,
      os: 'Windows 11',
      gpu_name: 'Test GPU',
      gpu_vram_total_mb: 16384,
      tool_version: '1.0',
    },
    driver_version: null,
    settings_snapshot: {},
    effective_settings: null,
    ran_with_creator_settings: false,
    launch_summary: null,
    ab_test_id: null,
    arm_id: null,
    matrix_weather: null,
    contaminated: false,
    background_stats: null,
    low_pct_history: [],
    stats: {
      sample_count: 600,
      duration_s: 60,
      avg_fps: 60,
      min_fps: 50,
      max_fps: 80,
      low_1pct_fps: 42,
      low_0_1pct_fps: 35,
      frame_ms_p50: 14,
      frame_ms_p95: 16,
      frame_ms_p99: 20,
      avg_cpu_process_percent: 30,
      peak_cpu_process_percent: 55,
      avg_cpu_system_percent: 10,
      avg_vram_mb: 8000,
      peak_vram_mb: 9000,
      vram_budget_mb: 12000,
      vram_available: true,
      avg_ram_process_mb: 4000,
      peak_ram_process_mb: 5000,
      hitch_count: 2,
      hitch_total_extra_ms: 30,
      worst_hitch_ms: 15,
      gpu: {
        avg_util_percent: null, peak_util_percent: null, avg_power_watts: null, peak_power_watts: null,
        avg_core_clock_mhz: null, peak_core_clock_mhz: null, avg_mem_clock_mhz: null, peak_mem_clock_mhz: null,
        avg_temp_c: null, peak_temp_c: null,
      },
      bottleneck: {
        gpu_bound_percent: null, cpu_bound_percent: null, balanced_percent: null,
      },
    },
    ...overrides,
  };
}

/** Minimal-but-complete Watch; tsc fails if a wire field is missing. */
export function makeWatch(overrides?: Partial<Watch>): Watch {
  return {
    id: 'watch-1',
    scene_name: 'Downtown Drive',
    scene_macro_hash: 'hash-1',
    scene_fingerprint: '',
    baseline_run_id: 'run-baseline',
    created_at: '2026-12-17T12:00:00-05:00',
    note: null,
    ...overrides,
  };
}

/** Minimal-but-complete DriftVerdict; tsc fails if a wire field is missing. */
export function makeDriftVerdict(overrides?: Partial<DriftVerdict>): DriftVerdict {
  return {
    watch_id: 'watch-1',
    scene_name: 'Downtown Drive',
    scene_macro_hash: 'hash-1',
    baseline_run_id: 'run-baseline',
    baseline_avg_fps: 60,
    comparison_run_count: 3,
    excluded_contaminated: 0,
    comparison_avg_fps_median: 60,
    avg_fps_delta: 0,
    avg_fps_delta_pct: 0,
    noise_band: 2,
    call: 'WithinNoise',
    summary: 'avg-FPS held within the run-to-run noise band of the baseline (+0.0% vs baseline).',
    ...overrides,
  };
}
