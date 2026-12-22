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
import type { AppState, RunStatus, TemplateRow, Telemetry } from './lib/api';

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
    suite: { active: false, remaining: 0, total: 0, current_scene: null, is_custom: false },
    graphics: { upscaler: null, upscaler_mode: null, frame_generation: null, frame_generator: null },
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
      presentmon_template: '',
      hitch_floor_ms: 2,
      hitch_multiplier: 2,
      benchmark_duration_s: 30,
      pre_roll_s: 2,
      checkpoint_settle_s: 0,
      vram_adapter_index: 0,
      recording_hotkey: null,
      hud_hotkey: null,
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
      auto_detect_vram_adapter: true,
      onboarding_dismissed: false,
    },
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
    suite: { active: false, remaining: 0, total: 0, current_scene: null, is_custom: false },
    checkpoint_pending: false,
    auto_apply: null,
    checkpoint_settle_remaining_s: null,
    creator_relaunch: null,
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
    plugin_overlay_on: false,
    build_label: '',
    driver_label: '',
    message: null,
    ...overrides,
  };
}
