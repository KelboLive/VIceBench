#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]

use super::*;
use crate::app::*;
use crate::settings_apply;

/// Representative hardware for the vectors — every field populated.
fn wire_hardware() -> crate::hardware::HardwareInfo {
    crate::hardware::HardwareInfo {
        cpu_name: "AMD Ryzen 7 5800X3D".to_string(),
        logical_cores: 16,
        physical_cores: 8,
        ram_total_mb: 32768.0,
        os: "Windows 11".to_string(),
        gpu_name: "NVIDIA GeForce RTX 3080".to_string(),
        gpu_vram_total_mb: 10240.0,
        tool_version: "vicebench 0.4.0".to_string(),
    }
}

/// All numbers in the vector constructors are binary-exact (halves and
/// quarters) so the frozen JSON round-trips through serde's f64 rendering
/// without artifacts — `Snapshot.cpu_process_percent` and
/// `RunStatus.progress` are f32, and a value like 0.35f32 would serialize
/// as 0.35000000149011612.
fn wire_snapshot(t_ms: u64) -> crate::metrics::Snapshot {
    crate::metrics::Snapshot {
        t_ms,
        fps: 80.0,
        frame_ms: 12.5,
        cpu_process_percent: 25.5,
        cpu_system_percent: 12.75,
        ram_process_mb: 2048.5,
        ram_system_used_mb: 16384.25,
        vram_used_mb: 4096.5,
        vram_budget_mb: 4096.5,
        vram_valid: true,
        gpu: crate::gpu_telemetry::GpuTelemetry::default(),
    }
}

fn wire_hitch(t_ms: u64) -> crate::metrics::Hitch {
    crate::metrics::Hitch {
        t_ms,
        frame_ms: 87.5,
        over_baseline_ms: 45.5,
    }
}

fn wire_scene_state() -> crate::input_macro::SceneState {
    crate::input_macro::SceneState {
        from_map: false,
        x: 123.5,
        y: -240.25,
        z: 15.75,
        heading: 90.0,
        location_catalog_id: None,
        weather: "am_clear".to_string(),
        weather_frozen: true,
        clear_wanted_level: true,
        captured_wanted_level: Some(3),
        vehicle_model_key: Some(0x96F79E5E3405B7E9),
        seated: false,
        vehicle_name: None,
        weapon_hash: Some(0x1234ABCD),
        weapon_name: None,
        invincible: true,
    }
}

/// A creator-settings picture carried on a scene: the whole VODKA registry
/// resolved to the creator's values, a vendored registry, and the capture
/// stamp. The vectors pin its shape (runner / values / registry /
/// captured_at) — the machine-specific paths are deliberately absent.
fn wire_creator_settings() -> crate::input_macro::CreatorSettings {
    crate::input_macro::CreatorSettings {
        runner: LayerId::VODKA,
        values: {
            let mut v = std::collections::BTreeMap::new();
            v.insert("display_mode".to_string(), "1".to_string());
            v.insert("hdr".to_string(), "0".to_string());
            v
        },
        registry: crate::run_record::RegistrySource {
            kind: crate::run_record::RegistryKind::Vendored,
            source_url: None,
            fetched_at: None,
        },
        captured_at: "2026-12-10T18:25:00+01:00".to_string(),
    }
}

fn wire_scene_row() -> crate::commands::SceneRow {
    crate::commands::SceneRow {
        on_foot: false,
        needs_heights: false,
        name: "Mayhem".to_string(),
        category: "Mayhem (CPU-heavy, riot+explosives)".to_string(),
        requires_mods: Vec::new(),
        starting_checkpoint: "Downtown apartment".to_string(),
        duration_s: 12.5,
        event_count: 37,
        content_hash: "9f2c1a7e5b04d8c3a6e1f0b2d4c5a6e7f8b9c0d1e2f3a4b5c6d7e8f9a0b1c2d3"
            .to_string(),
        scene_state: Some(wire_scene_state()),
        creator_settings: Some(wire_creator_settings()),
        recorded_at: Some("2026-12-10T18:30:00+01:00".to_string()),
        layer: Some(LayerId::VODKA),
        reference: false,
        waypoint_count: 0,
        waypoints: Vec::new(),
        cam_waypoint_count: 0,
        vehicle_needs_kerosene: true,
    }
}

/// One representative template row (the real "Mayhem" blueprint) — the
/// vectors pin the row's shape, not the whole `SCENE_TEMPLATES` table.
fn wire_template_row() -> crate::commands::TemplateRow {
    crate::commands::TemplateRow {
        name: "Mayhem",
        category: "Mayhem (CPU-heavy, riot+explosives)",
        requires: &["Kerosene"],
        targets: "Simultaneous combat AI, physics (explosions/ragdolls), and particle/lighting load.",
        checklist: &[
            "Teleport to a dense urban bookmark.",
            "Set a fixed weather + time-of-day preset.",
            "Trigger Kerosene's riot mode (Mass world).",
            "Equip explosive or incendiary rounds from the Weapons menu.",
            "60–90s of continuous chaos — fire into the rioting crowd, ideally catching a vehicle or two in it.",
        ],
    }
}

fn wire_runner_options() -> Vec<crate::commands::RunnerOption> {
    LayerId::ALL
        .iter()
        .map(|r| crate::commands::RunnerOption {
            id: *r,
            display_name: r.display_name(),
            blurb: r.blurb(),
        })
        .collect()
}

/// Three real VODKA registry rows covering both `page` tokens and all
/// three `when` kinds — representative rows, not the whole registry.
fn wire_setting_rows() -> Vec<crate::commands::SettingRow> {
    use crate::commands::{ChoiceRow, SettingRow, WhenRow};
    vec![
        SettingRow {
            key: "display_mode".to_string(),
            label: "Window mode".to_string(),
            about: "Borderless: fills the whole monitor with Direct Flip and instant Alt+Tab (default). Windowed: standard movable window with a frame. Alt+Enter toggles while playing.".to_string(),
            page: "picture",
            choices: vec![
                ChoiceRow { text: "borderless".to_string(), value: 1.0 },
                ChoiceRow { text: "windowed".to_string(), value: 0.0 },
            ],
            when: WhenRow {
                kind: "now",
                reason: None,
            },
            env: Some("LARP_DISPLAY_MODE".to_string()),
        },
        SettingRow {
            key: "hdr".to_string(),
            label: "HDR10".to_string(),
            about: "HDR10 output (BT.2020 PQ). Requires Windows HDR turned on for your display; falls back cleanly to SDR otherwise.".to_string(),
            page: "picture",
            choices: vec![
                ChoiceRow { text: "off".to_string(), value: 0.0 },
                ChoiceRow { text: "on".to_string(), value: 1.0 },
            ],
            when: WhenRow {
                kind: "start",
                reason: Some("the title queries HDR capability once at startup".to_string()),
            },
            env: Some("LARP_HDR".to_string()),
        },
        SettingRow {
            key: "directional_shadow_quality".to_string(),
            label: "Sun shadow quality".to_string(),
            about: "Quality of the sun's shadows.".to_string(),
            page: "untested",
            choices: vec![
                ChoiceRow { text: "low".to_string(), value: 0.0 },
                ChoiceRow { text: "medium".to_string(), value: 1.0 },
                ChoiceRow { text: "high".to_string(), value: 2.0 },
                ChoiceRow { text: "ultra".to_string(), value: 3.0 },
            ],
            when: WhenRow {
                kind: "reset",
                reason: None,
            },
            env: None,
        },
    ]
}

fn wire_run_record(ab_tagged: bool) -> crate::run_record::RunRecord {
    crate::run_record::RunRecord {
        id: "2026-12-17_140512_mayhem".to_string(),
        scene_name: "Mayhem".to_string(),
        scene_starting_checkpoint: "Downtown apartment".to_string(),
        scene_requires_mods: Vec::new(),
        scene_macro_hash: "3e8f5a2c9d1b7e04f6a5c4b3d2e1f0a9b8c7d6e5f4a3b2c1d0e9f8a7b6c5d4e3"
            .to_string(),
        scene_fingerprint: "7d4e1b9c2f8a3e6d5c0b9a8f7e6d5c4b3a291807f6e5d4c3b2a1908f7e6d5c4b"
            .to_string(),
        runner: Some(LayerId::VODKA),
        started_at: "2026-12-17T14:05:12+01:00".to_string(),
        duration_s: 120.0,
        frame_source: Some(crate::metrics::FrameSourceKind::PresentMon),
        target_exe: "game_scarlett_master.exe".to_string(),
        build: crate::build_identity::BuildIdentity {
            git_describe: Some("v0.4.0-214-g9f2c1a7".to_string()),
            git_commit: Some("9f2c1a7e5b04d8c3".to_string()),
            git_dirty: false,
            exe_blake3: Some(
                "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2".to_string(),
            ),
            exe_size_bytes: Some(104857600),
            exe_modified: Some("2026-12-01T10:00:00+01:00".to_string()),
            label: Some("v0.4.0 release".to_string()),
        },
        hardware: wire_hardware(),
        driver_version: Some("GeForce 581.29".to_string()),
        settings_snapshot: {
            let mut v = std::collections::BTreeMap::new();
            v.insert("display_mode".to_string(), "1".to_string());
            v.insert("hdr".to_string(), "0".to_string());
            v.insert("hdr_peak_brightness".to_string(), "1000".to_string());
            v
        },
        effective_settings: Some(crate::run_record::EffectiveSettings {
            values: {
                let mut v = std::collections::BTreeMap::new();
                v.insert("display_mode".to_string(), "1".to_string());
                v.insert("hdr".to_string(), "0".to_string());
                v.insert("hdr_peak_brightness".to_string(), "1000".to_string());
                // Launch-only (VODKA Resolution): never read from the file.
                v.insert(
                    "resolution".to_string(),
                    crate::run_record::NO_DEFAULT_TEXT.to_string(),
                );
                v
            },
            settings_ini_path: Some("C:\\VODKA\\data\\settings.ini".to_string()),
            runner_root: Some("C:\\VODKA".to_string()),
            registry: crate::run_record::RegistrySource {
                kind: crate::run_record::RegistryKind::Vendored,
                source_url: None,
                fetched_at: None,
            },
        }),
        ran_with_creator_settings: false,
        launch_summary: Some("series-s · 1920x1080 · dlss default · rt hardware".to_string()),
        ab_test_id: ab_tagged.then(|| "2026-12-17_140512_build-compare".to_string()),
        arm_id: ab_tagged.then(|| "build-b".to_string()),
        matrix_weather: None,
        stats: crate::run_record::Stats {
            sample_count: 7200,
            duration_s: 120.0,
            avg_fps: 87.5,
            min_fps: 61.25,
            max_fps: 102.75,
            low_1pct_fps: 55.5,
            low_0_1pct_fps: 48.25,
            frame_ms_p50: 11.5,
            frame_ms_p95: 16.25,
            frame_ms_p99: 18.75,
            avg_cpu_process_percent: 25.5,
            peak_cpu_process_percent: 42.5,
            avg_cpu_system_percent: 12.75,
            avg_vram_mb: 4096.5,
            peak_vram_mb: 6144.0,
            vram_budget_mb: Some(6144.0),
            vram_available: true,
            avg_ram_process_mb: 2048.5,
            peak_ram_process_mb: 3072.0,
            hitch_count: 3,
            hitch_total_extra_ms: 45.5,
            worst_hitch_ms: 87.25,
            gpu: crate::run_record::GpuStatsSummary::default(),
            bottleneck: crate::run_record::BottleneckSummary::default(),
        },
        contaminated: false,
        background_stats: None,
        low_pct_history: Vec::new(),
    }
}

fn wire_ab_test(
    axis: crate::ab_test::AbAxis,
    target_setting: Option<&str>,
) -> crate::ab_test::AbTest {
    crate::ab_test::AbTest {
        id: "2026-12-17_140512_build-compare".to_string(),
        axis,
        scene_name: "Mayhem".to_string(),
        scene_macro_hash: "3e8f5a2c9d1b7e04f6a5c4b3d2e1f0a9b8c7d6e5f4a3b2c1d0e9f8a7b6c5d4e3"
            .to_string(),
        scene_fingerprint: "7d4e1b9c2f8a3e6d5c0b9a8f7e6d5c4b3a291807f6e5d4c3b2a1908f7e6d5c4b"
            .to_string(),
        scene_starting_checkpoint: "Downtown apartment".to_string(),
        settings_snapshot: {
            let mut v = crate::settings_ini::Values::new();
            v.insert("display_mode".to_string(), "1".to_string());
            v.insert("hdr".to_string(), "0".to_string());
            v
        },
        hardware: wire_hardware(),
        driver_version: Some("GeForce 581.29".to_string()),
        arms: vec![
            crate::ab_test::AbArm {
                arm_id: "build-a".to_string(),
                label: "Build A".to_string(),
                value: None,
            },
            crate::ab_test::AbArm {
                arm_id: "build-b".to_string(),
                label: "Build B".to_string(),
                value: None,
            },
        ],
        control_arm_id: "build-a".to_string(),
        repetitions: 3,
        created_at: "2026-12-17T14:05:12+01:00".to_string(),
        target_setting: target_setting.map(str::to_string),
        weather: None,
    }
}

fn wire_watch() -> crate::watch::Watch {
    crate::watch::Watch {
        id: "2026-12-18_093000_mayhem".to_string(),
        scene_name: "Mayhem".to_string(),
        scene_macro_hash: "3e8f5a2c9d1b7e04f6a5c4b3d2e1f0a9b8c7d6e5f4a3b2c1d0e9f8a7b6c5d4e3"
            .to_string(),
        scene_fingerprint: "7d4e1b9c2f8a3e6d5c0b9a8f7e6d5c4b3a291807f6e5d4c3b2a1908f7e6d5c4b"
            .to_string(),
        baseline_run_id: "2026-12-17_140512_mayhem".to_string(),
        created_at: "2026-12-18T09:30:00+01:00".to_string(),
        note: Some("after driver 581.29".to_string()),
    }
}

/// The drift verdict for [`wire_watch`]: its baseline run is the only run
/// of that scene in the history, so there's nothing to compare against yet.
fn wire_drift_verdict() -> crate::watch::DriftVerdict {
    crate::watch::DriftVerdict {
        watch_id: "2026-12-18_093000_mayhem".to_string(),
        scene_name: "Mayhem".to_string(),
        scene_macro_hash: "3e8f5a2c9d1b7e04f6a5c4b3d2e1f0a9b8c7d6e5f4a3b2c1d0e9f8a7b6c5d4e3"
            .to_string(),
        baseline_run_id: "2026-12-17_140512_mayhem".to_string(),
        baseline_avg_fps: 87.5,
        comparison_run_count: 0,
        excluded_contaminated: 0,
        comparison_avg_fps_median: 0.0,
        avg_fps_delta: 0.0,
        avg_fps_delta_pct: 0.0,
        noise_band: 0.0,
        call: crate::watch::DriftCall::NoComparison,
        summary: "No runs of \"Mayhem\" recorded since the baseline — nothing to compare yet."
            .to_string(),
    }
}

fn wire_onboarding() -> crate::telemetry::OnboardingState {
    crate::telemetry::OnboardingState {
        steps: vec![
            // A card deep-link WITH a row (the Paths card's layer folder row).
            crate::app::OnboardingStep {
                label: "Point VIceBench at your VODKA folder".to_string(),
                done: true,
                tab: "app",
                focus: Some(crate::app::StepFocus {
                    card: "paths",
                    row: Some("vodka"),
                }),
            },
            // No deep-link — the whole tab is the destination.
            crate::app::OnboardingStep {
                label: "Record or install a scene".to_string(),
                done: true,
                tab: "scenes",
                focus: None,
            },
            crate::app::OnboardingStep {
                label: "Run a benchmark".to_string(),
                done: false,
                tab: "dashboard",
                focus: None,
            },
        ],
        next_tab: Some("dashboard".to_string()),
    }
}

/// Every wire case, in file order: (case name, description, serde output).
/// The shared vectors freeze exactly these serializations — see
/// `wire_vectors_match_rust_serialization` and
/// `frontend/src/test-vectors/wire.test.ts`.
fn wire_cases() -> Vec<(&'static str, &'static str, serde_json::Value)> {
    let idle = crate::commands::AppState {
        setup_waiting: false,
        plugin_need: None,
        config: AppConfig::default(),
        hardware: wire_hardware(),
        runner: crate::commands::RunnerInfo {
            pick: None,
            auto: None,
            options: wire_runner_options(),
        },
        scenes: Vec::new(),
        selected_scene: None,
        recording_name: String::new(),
        pending: None,
        selected_template: None,
        templates: vec![wire_template_row()],
        history: Arc::new(Vec::new()),
        history_rev: 0,
        ab_tests: Vec::new(),
        ab_tests_unreadable: 0,
        watches: Vec::new(),
        watches_unreadable: 0,
        drift: Vec::new(),
        active_ab: None,
        settings: crate::commands::SettingsState {
            path: None,
            values: crate::settings_ini::Values::new(),
            pending: crate::settings_ini::Values::new(),
            registry: Vec::new(),
            launch_only: Vec::new(),
            has_registry: false,
        },
        onboarding: None,
        suite: crate::telemetry::SuiteStatus {
            active: false,
            remaining: 0,
            total: 3,
            current_scene: None,
            suite_kind_label: None,
        },
        checkpoint_pending: false,
        auto_apply: None,
        checkpoint_settle_remaining_s: None,
        creator_relaunch: None,
        creator_relaunch_cold_launch: false,
        run: None,
        run_tail: crate::commands::RunTail {
            samples: Vec::new(),
            hitches: Vec::new(),
        },
        recording: crate::telemetry::RecordingStatus {
            active: false,
            elapsed_s: 0.0,
            event_count: 0,
        },
        playing: false,
        attached: false,
        frame_source: None,
        frame_time_column_missing: false,
        hotkey_label: None,
        hud_hotkey_label: None,
        cam_waypoint_hotkey_label: None,
        undo_cam_waypoint_hotkey_label: None,
        cam_waypoint_leg_increase_hotkey_label: None,
        cam_waypoint_leg_decrease_hotkey_label: None,
        freecam_overlay_detail_hotkey_label: None,
        leg_nudge_step_ms: 250,
        min_leg_ms: 500,
        max_leg_ms: 30_000,
        listener_error: None,
        playback_error: None,
        hud_enabled: false,
        build_label: String::new(),
        driver_label: String::new(),
        message: Some(crate::telemetry::Toast {
            text: "Settings saved.".to_string(),
            kind: MessageKind::Info,
        }),
        error_log_count: 0,
    };

    let run_active_config = AppConfig {
        runner: Some(LayerId::VODKA),
        ..AppConfig::default()
    };
    let run_active = crate::commands::AppState {
        setup_waiting: false,
        plugin_need: None,
        config: run_active_config,
        hardware: wire_hardware(),
        runner: crate::commands::RunnerInfo {
            pick: Some(LayerId::VODKA),
            auto: Some(LayerId::VODKA),
            options: wire_runner_options(),
        },
        scenes: vec![wire_scene_row()],
        selected_scene: Some(0),
        recording_name: String::new(),
        pending: None,
        selected_template: Some(1),
        templates: vec![wire_template_row()],
        history: Arc::new(vec![wire_run_record(false)]),
        history_rev: 0,
        ab_tests: Vec::new(),
        ab_tests_unreadable: 0,
        watches: Vec::new(),
        watches_unreadable: 0,
        drift: Vec::new(),
        active_ab: None,
        settings: crate::commands::SettingsState {
            path: Some("C:\\Games\\VODKA\\settings.ini".to_string()),
            values: {
                let mut v = crate::settings_ini::Values::new();
                v.insert("display_mode".to_string(), "1".to_string());
                v.insert("hdr".to_string(), "0".to_string());
                v
            },
            pending: crate::settings_ini::Values::new(),
            registry: wire_setting_rows(),
            has_registry: true,
            launch_only: vec![crate::commands::LaunchOnlyRow {
                label: "Resolution".to_string(),
                about: "Output size the title renders at: its window, its back buffers and the targets sized from the output (the render size is a part of it).".to_string(),
                env: Some("LARP_RESOLUTION".to_string()),
            }],
        },
        onboarding: Some(wire_onboarding()),
        suite: crate::telemetry::SuiteStatus {
            active: false,
            remaining: 0,
            total: 3,
            current_scene: None,
            suite_kind_label: None,
        },
        checkpoint_pending: false,
        auto_apply: None,
        checkpoint_settle_remaining_s: None,
        creator_relaunch: Some(CreatorRunPhase::Running),
        creator_relaunch_cold_launch: false,
        run: Some(crate::telemetry::RunStatus {
            scene_name: "Mayhem".to_string(),
            scene_starting_checkpoint: "Downtown apartment".to_string(),
            scene_requires_mods: Vec::new(),
            elapsed_s: 60.0,
            target_s: 120.0,
            progress: 0.5,
            sample_count: 3600,
            hitch_count: 2,
            low_1pct_fps: 48.2,
            low_0_1pct_fps: 39.6,
        }),
        run_tail: crate::commands::RunTail {
            samples: vec![wire_snapshot(60000)],
            hitches: vec![wire_hitch(45000)],
        },
        recording: crate::telemetry::RecordingStatus {
            active: false,
            elapsed_s: 0.0,
            event_count: 0,
        },
        playing: false,
        attached: true,
        frame_source: Some(crate::metrics::FrameSourceKind::PresentMon),
        frame_time_column_missing: false,
        hotkey_label: Some("F10".to_string()),
        hud_hotkey_label: None,
        cam_waypoint_hotkey_label: None,
        undo_cam_waypoint_hotkey_label: None,
        cam_waypoint_leg_increase_hotkey_label: None,
        cam_waypoint_leg_decrease_hotkey_label: None,
        freecam_overlay_detail_hotkey_label: None,
        leg_nudge_step_ms: 250,
        min_leg_ms: 500,
        max_leg_ms: 30_000,
        listener_error: None,
        playback_error: None,
        hud_enabled: true,
        build_label: "v0.4.0 release (v0.4.0-214-g9f2c1a7)".to_string(),
        driver_label: "GeForce 581.29".to_string(),
        message: Some(crate::telemetry::Toast {
            text: "Benchmark running.".to_string(),
            kind: MessageKind::Warn,
        }),
        error_log_count: 0,
    };

    let suite_active = crate::commands::AppState {
        setup_waiting: false,
        plugin_need: None,
        config: AppConfig::default(),
        hardware: wire_hardware(),
        runner: crate::commands::RunnerInfo {
            pick: None,
            auto: Some(LayerId::LARP_MORE_BETTER),
            options: wire_runner_options(),
        },
        scenes: vec![wire_scene_row()],
        selected_scene: Some(0),
        recording_name: String::new(),
        pending: None,
        selected_template: None,
        templates: vec![wire_template_row()],
        history: Arc::new(Vec::new()),
        history_rev: 0,
        ab_tests: vec![
            wire_ab_test(
                crate::ab_test::AbAxis::Settings,
                Some("hdr_peak_brightness"),
            ),
            wire_ab_test(crate::ab_test::AbAxis::Custom, None),
        ],
        ab_tests_unreadable: 0,
        watches: vec![wire_watch()],
        watches_unreadable: 0,
        drift: vec![wire_drift_verdict()],
        active_ab: Some(crate::ab_test::ActiveAb {
            test_id: "2026-12-17_140512_build-compare".to_string(),
            arm_id: "build-b".to_string(),
        }),
        settings: crate::commands::SettingsState {
            path: Some("C:\\Games\\larp-more-better\\bin\\settings.ini".to_string()),
            values: {
                let mut v = crate::settings_ini::Values::new();
                v.insert("resolution".to_string(), "1920x1080".to_string());
                v
            },
            pending: crate::settings_ini::Values::new(),
            registry: wire_setting_rows(),
            has_registry: true,
            launch_only: Vec::new(),
        },
        onboarding: None,
        suite: crate::telemetry::SuiteStatus {
            active: true,
            remaining: 1,
            total: 3,
            current_scene: Some("Fast Highway Driving".to_string()),
            suite_kind_label: None,
        },
        checkpoint_pending: false,
        auto_apply: None,
        checkpoint_settle_remaining_s: None,
        creator_relaunch: None,
        creator_relaunch_cold_launch: false,
        run: Some(crate::telemetry::RunStatus {
            scene_name: "Fast Highway Driving".to_string(),
            scene_starting_checkpoint: "Highway bookmark".to_string(),
            scene_requires_mods: vec!["Kerosene".to_string()],
            elapsed_s: 30.0,
            target_s: 120.0,
            progress: 0.25,
            sample_count: 1800,
            hitch_count: 0,
            low_1pct_fps: 55.0,
            low_0_1pct_fps: 47.5,
        }),
        run_tail: crate::commands::RunTail {
            samples: vec![wire_snapshot(30000)],
            hitches: Vec::new(),
        },
        recording: crate::telemetry::RecordingStatus {
            active: false,
            elapsed_s: 0.0,
            event_count: 0,
        },
        playing: false,
        attached: true,
        frame_source: Some(crate::metrics::FrameSourceKind::WindowCaption),
        frame_time_column_missing: false,
        hotkey_label: None,
        hud_hotkey_label: None,
        cam_waypoint_hotkey_label: None,
        undo_cam_waypoint_hotkey_label: None,
        cam_waypoint_leg_increase_hotkey_label: None,
        cam_waypoint_leg_decrease_hotkey_label: None,
        freecam_overlay_detail_hotkey_label: None,
        leg_nudge_step_ms: 250,
        min_leg_ms: 500,
        max_leg_ms: 30_000,
        listener_error: None,
        playback_error: None,
        hud_enabled: false,
        build_label: String::new(),
        driver_label: String::new(),
        message: Some(crate::telemetry::Toast {
            text: "Suite scene failed to start.".to_string(),
            kind: MessageKind::Error,
        }),
        error_log_count: 0,
    };

    let telemetry = crate::telemetry::Telemetry {
        attached: true,
        run: None,
        latest: Some(wire_snapshot(60000)),
        new_samples: vec![wire_snapshot(59950)],
        new_hitches: vec![wire_hitch(45000)],
        recording: crate::telemetry::RecordingStatus {
            active: false,
            elapsed_s: 0.0,
            event_count: 0,
        },
        playing: false,
        pending: Some(crate::telemetry::PendingSummary {
            duration_s: 12.5,
            event_count: 37,
            category: "Mayhem (CPU-heavy, riot+explosives)".to_string(),
            requires_mods: Vec::new(),
            starting_checkpoint: "Downtown apartment".to_string(),
            scene_state: Some(wire_scene_state()),
            waypoint_count: 0,
            cam_waypoint_count: 0,
            last_cam_waypoint_leg_ms: None,
            cam_waypoints: Vec::new(),
            waypoints: Vec::new(),
        }),
        toast: Some(crate::telemetry::Toast {
            text: "Recording stopped — name it and save.".to_string(),
            kind: MessageKind::Info,
        }),
        onboarding: Some(wire_onboarding()),
        finished_run_id: Some("2026-12-17_140512_mayhem".to_string()),
        checkpoint_pending: true,
        auto_apply: Some(crate::telemetry::AutoApply {
            applied: false,
            error: Some("vicehook plugin is not responding".to_string()),
        }),
        checkpoint_settle_remaining_s: Some(3.5),
        creator_relaunch: None,
        creator_relaunch_cold_launch: false,
        suite: crate::telemetry::SuiteStatus {
            active: false,
            remaining: 0,
            total: 3,
            current_scene: None,
            suite_kind_label: None,
        },
        graphics: crate::telemetry::GraphicsConfig {
            upscaler: Some("dlss".to_string()),
            upscaler_mode: Some("quality".to_string()),
            frame_generation: Some("2x".to_string()),
            frame_generator: Some("dlss".to_string()),
        },
        error_log_count: 0,
    };

    let hud = serde_json::to_value(vec![
        crate::hud_config::HudConfig {
            corner: crate::hud_config::HudCorner::TopLeft,
            opacity: 1.0,
            scale: 1.0,
            show_graphics: true,
            tiles: crate::hud_config::HudTileId::ALL
                .iter()
                .map(|&id| crate::hud_config::HudTile { id, visible: true })
                .collect(),
        },
        crate::hud_config::HudConfig {
            corner: crate::hud_config::HudCorner::TopRight,
            opacity: 0.8,
            scale: 1.25,
            show_graphics: false,
            tiles: vec![
                crate::hud_config::HudTile {
                    id: crate::hud_config::HudTileId::Cpu,
                    visible: true,
                },
                crate::hud_config::HudTile {
                    id: crate::hud_config::HudTileId::Fps,
                    visible: true,
                },
                crate::hud_config::HudTile {
                    id: crate::hud_config::HudTileId::Frame,
                    visible: true,
                },
                crate::hud_config::HudTile {
                    id: crate::hud_config::HudTileId::Vram,
                    visible: true,
                },
                crate::hud_config::HudTile {
                    id: crate::hud_config::HudTileId::Ram,
                    visible: true,
                },
                crate::hud_config::HudTile {
                    id: crate::hud_config::HudTileId::Hitches,
                    visible: false,
                },
            ],
        },
        crate::hud_config::HudConfig {
            corner: crate::hud_config::HudCorner::BottomLeft,
            opacity: 0.5,
            scale: 0.5,
            show_graphics: true,
            tiles: crate::hud_config::HudTileId::ALL
                .iter()
                .map(|&id| crate::hud_config::HudTile { id, visible: true })
                .collect(),
        },
        crate::hud_config::HudConfig {
            corner: crate::hud_config::HudCorner::BottomRight,
            opacity: 0.2,
            scale: 2.0,
            show_graphics: true,
            tiles: crate::hud_config::HudTileId::ALL
                .iter()
                .map(|&id| crate::hud_config::HudTile { id, visible: true })
                .collect(),
        },
    ])
    .unwrap();

    let run_detail = crate::commands::RunDetail {
        record: wire_run_record(true),
        samples: vec![wire_snapshot(0), wire_snapshot(1000)],
        hitches: vec![wire_hitch(45000)],
        segments: crate::run_record::compute_segments(
            &[wire_snapshot(0), wire_snapshot(1000)],
            &[wire_hitch(45000)],
        ),
        // Phase 5: a representative collector metric summary so the wire shape
        // exercises the collected-metrics field (a probe wrote one metric).
        metrics: vec![crate::collector::MetricSummary {
            metric: "gpu_temp_c".to_string(),
            sample_count: 2,
            min: 61.5,
            max: 62.0,
            avg: 61.75,
            first_ns: 1_734_720_000_000_000,
            last_ns: 1_734_720_100_000_000,
        }],
        metrics_skipped: 0,
    };

    let adapters = serde_json::to_value(vec![
        crate::commands::AdapterRow {
            index: 0,
            name: "NVIDIA GeForce RTX 3080".to_string(),
            dedicated_vram_mb: 10240.0,
        },
        crate::commands::AdapterRow {
            index: 1,
            name: "Microsoft Basic Render Driver".to_string(),
            dedicated_vram_mb: 0.0,
        },
    ])
    .unwrap();

    vec![
        (
            "appstate-idle",
            "First launch: no layer picked, no scenes, no history, nothing running. Pins the empty/None shape of every AppState field.",
            serde_json::to_value(&idle).unwrap(),
        ),
        (
            "appstate-run-active",
            "A benchmark run in progress under a manual VODKA pick with PresentMon frame timing: one recorded scene, one finished run in History, a populated settings registry, and the onboarding checklist showing.",
            serde_json::to_value(&run_active).unwrap(),
        ),
        (
            "appstate-suite-active",
            "Reference suite running under an auto-detected larp-more-better with WindowCaption frame timing, two A/B sessions (Settings + Custom axes) and one arm active.",
            serde_json::to_value(&suite_active).unwrap(),
        ),
        (
            "telemetry",
            "One telemetry batch with everything populated: attached, sticky latest sample, fresh samples/hitches, a just-stopped recording awaiting its name/save, a toast, the onboarding checklist, a finished-run id, and a failed checkpoint auto-apply with its settle countdown.",
            serde_json::to_value(&telemetry).unwrap(),
        ),
        (
            "hud-config",
            "All four HUD corners; TopRight also pins tile reordering and a hidden tile.",
            hud,
        ),
        (
            "run-detail",
            "One finished run's detail — record + samples + hitches — with A/B session stamping.",
            serde_json::to_value(&run_detail).unwrap(),
        ),
        (
            "adapter-row",
            "The adapter rows list_adapters returns, one discrete GPU and one software adapter.",
            adapters,
        ),
    ]
}

/// The shared wire-shape vectors, frozen in
/// `frontend/src/test-vectors/appstate-vectors.json` — the same file
/// `frontend/src/test-vectors/wire.test.ts` asserts against the TS wire
/// types in `frontend/src/lib/api.ts`. If a serde shape changes (a field
/// renamed, an enum token changed, a value's type), this fails until the
/// vectors are deliberately regenerated from `wire_cases()` above.
const WIRE_VECTORS_JSON: &str =
    include_str!("../../../../frontend/src/test-vectors/appstate-vectors.json");

/// The fixture's exact bytes: the `$comment` header, then the cases in
/// file order. Each case keeps its struct field order (serde_json's
/// `to_value` preserves it), so the file matches what the original
/// generator emitted. serde_json pretty (2-space indent, LF) plus the
/// file's final newline — the same shape the registry-snapshot fixture
/// uses.
fn wire_vectors_json() -> String {
    let mut cases = Vec::new();
    for (name, description, serialization) in wire_cases() {
        cases.push(serde_json::json!({
            "name": name,
            "description": description,
            "expected": serialization,
        }));
    }
    let doc = serde_json::json!({
        "$comment": "Shared Rust↔TS wire-shape vectors for the Tauri bridge. Each case's `expected` is exactly what serde_json renders for the Rust struct it documents: src-tauri/src/app.rs (wire_vectors_match_rust_serialization) asserts this file against freshly constructed values, and frontend/src/test-vectors/wire.test.ts asserts the same file's key sets against the TS wire types in frontend/src/lib/api.ts. Drift on either side fails one of the two suites. Values are representative — they pin field names, enum tokens and value shapes, not a full world. Regenerate only after an intentional shape change, from the constructors in app.rs's test module.",
        "cases": cases,
    });
    let mut json = serde_json::to_string_pretty(&doc).expect("the vectors must serialize");
    json.push('\n');
    json
}

#[test]
fn wire_vectors_match_rust_serialization() {
    let doc: serde_json::Value =
        serde_json::from_str(WIRE_VECTORS_JSON).expect("appstate-vectors.json is valid JSON");
    let cases = doc["cases"].as_array().expect("`cases` is an array");
    let expected = wire_cases();
    assert_eq!(
        cases.len(),
        expected.len(),
        "vector case count drifted from the constructors"
    );
    for ((name, description, serialization), case) in expected.iter().zip(cases.iter()) {
        assert_eq!(case["name"], *name, "case name drifted");
        assert_eq!(
            case["description"], *description,
            "case description drifted"
        );
        assert_eq!(
            case["expected"], *serialization,
            "serde output of `{name}` drifted — regenerate the vectors only after an intentional shape change"
        );
    }
}

#[test]
#[ignore = "writes the committed fixture; run deliberately: \
            cargo test write_wire_vectors_fixture -- --ignored"]
fn write_wire_vectors_fixture() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../frontend/src/test-vectors/appstate-vectors.json");
    std::fs::write(path, wire_vectors_json()).unwrap();
}
