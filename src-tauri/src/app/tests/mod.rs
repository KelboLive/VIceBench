//! Single-threaded unit tests for the app state machine.
//!
//! Each transition is pinned in isolation: the checkpoint gate
//! (prepare / confirm / finish / settle), the creator-settings relaunch
//! lifecycle, A/B suite bookkeeping, and the shared wire-shape vectors
//! frozen in `frontend/src/test-vectors/appstate-vectors.json`. The
//! multithreaded races over the same transitions live in the sibling
//! `lifecycle_tests`.
//!
//! This file is large; the tests are grouped by the transition they pin. Grep for
//! the behavior you're changing and edit that section rather than reading it all.

#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]
use super::*;
use crate::settings_apply;

mod checkpoint;
mod creator;
mod suite;
mod wire_vectors;

/// A scene carrying the creator's captured picture for `runner`.
pub(crate) fn creator_scene(runner: LayerId, values: &[(&str, &str)]) -> crate::input_macro::Macro {
    crate::input_macro::Macro {
        name: "Creator Scene".to_string(),
        imported: true,
        creator_settings: Some(crate::input_macro::CreatorSettings {
            runner,
            values: values
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            registry: crate::run_record::RegistrySource {
                kind: crate::run_record::RegistryKind::Vendored,
                source_url: None,
                fetched_at: None,
            },
            captured_at: "2026-12-19T12:00:00-05:00".to_string(),
        }),
        ..Default::default()
    }
}

/// Pins the vendored registry branch for tests that assert
/// `effective_settings` values: `registry_update`'s own disk round-trip
/// test writes a vodka override file, and a lazy load after that file
/// exists would resolve these values against the override instead. No
/// test calls `set_overrides` concurrently, so forcing the empty store is
/// safe.
pub(crate) fn force_vendored_registry() {
    crate::registry_update::set_overrides(crate::registry_update::OverrideStore::new());
}

/// Empty hardware for the A/B-suite tests — the verdict's fairness checks
/// compare the run's hardware against the session's, and both-empty matches.
pub(crate) fn empty_hardware() -> crate::hardware::HardwareInfo {
    crate::hardware::HardwareInfo {
        cpu_name: String::new(),
        logical_cores: 0,
        physical_cores: 0,
        ram_total_mb: 0.0,
        os: String::new(),
        gpu_name: String::new(),
        gpu_vram_total_mb: 0.0,
        tool_version: String::new(),
    }
}

/// A two-arm session (control "a", challenger "b") pinned to a scene, for
/// driving the A/B-suite completion path. `repetitions` sets how many runs
/// per arm the verdict wants (the call needs `max(repetitions, 3)`).
pub(crate) fn in_weather(scene: &str, weather: &str) -> SuiteEntry {
    SuiteEntry {
        weather: Some(weather.to_string()),
        ..SuiteEntry::plain(scene)
    }
}

/// A pass of "Sweep Scene" with one value of a setting.
pub(crate) fn with_mode(value: &str) -> SuiteEntry {
    SuiteEntry {
        sweep_setting: Some(("display_mode".to_string(), value.to_string())),
        ..SuiteEntry::plain("Sweep Scene")
    }
}

pub(crate) fn verdict_session(repetitions: u32) -> AbTest {
    AbTest {
        id: "2026-12-17_140512_build-compare".to_string(),
        axis: AbAxis::Custom,
        scene_name: "Downtown Drive".to_string(),
        scene_macro_hash: "9f2c7ab1".to_string(),
        // Empty: legacy session, so these verdict tests exercise the
        // content-hash fallback path.
        scene_fingerprint: String::new(),
        scene_starting_checkpoint: "Downtown bookmark".to_string(),
        settings_snapshot: Default::default(),
        hardware: empty_hardware(),
        driver_version: None,
        arms: vec![
            crate::ab_test::AbArm {
                arm_id: "a".to_string(),
                label: "Build A".to_string(),
                value: None,
            },
            crate::ab_test::AbArm {
                arm_id: "b".to_string(),
                label: "Build B".to_string(),
                value: None,
            },
        ],
        control_arm_id: "a".to_string(),
        repetitions,
        created_at: "2026-12-17T12:00:00-05:00".to_string(),
        target_setting: None,
        weather: None,
    }
}

/// A run tagged with the session and arm, replaying the session's pinned
/// scene with the given avg-FPS — enough for `compute_verdict` to aggregate
/// it. Hardware/driver/settings mirror the session so the fairness checks
/// pass and only the run-count gate matters.
pub(crate) fn verdict_run(test: &AbTest, arm_id: &str, avg_fps: f64, id: &str) -> RunRecord {
    RunRecord {
        id: id.to_string(),
        scene_name: test.scene_name.clone(),
        scene_starting_checkpoint: test.scene_starting_checkpoint.clone(),
        scene_requires_mods: Vec::new(),
        scene_macro_hash: test.scene_macro_hash.clone(),
        scene_fingerprint: test.scene_fingerprint.clone(),
        runner: None,
        started_at: "2026-12-17T12:00:00-05:00".to_string(),
        duration_s: 60.0,
        frame_source: None,
        target_exe: "test.exe".to_string(),
        build: BuildIdentity {
            git_describe: None,
            git_commit: None,
            git_dirty: false,
            exe_blake3: None,
            exe_size_bytes: None,
            exe_modified: None,
            label: None,
        },
        hardware: empty_hardware(),
        driver_version: None,
        settings_snapshot: test.settings_snapshot.clone(),
        effective_settings: None,
        ran_with_creator_settings: false,
        launch_summary: None,
        ab_test_id: Some(test.id.clone()),
        arm_id: Some(arm_id.to_string()),
        matrix_weather: None,
        stats: Stats {
            sample_count: 600,
            duration_s: 60.0,
            avg_fps,
            min_fps: avg_fps,
            max_fps: avg_fps,
            low_1pct_fps: avg_fps * 0.7,
            low_0_1pct_fps: avg_fps * 0.6,
            frame_ms_p50: 1000.0 / avg_fps,
            frame_ms_p95: 1000.0 / avg_fps * 1.4,
            frame_ms_p99: 1000.0 / avg_fps * 1.6,
            avg_cpu_process_percent: 30.0,
            peak_cpu_process_percent: 55.0,
            avg_cpu_system_percent: 10.0,
            avg_vram_mb: 8000.0,
            peak_vram_mb: 9000.0,
            vram_budget_mb: Some(9000.0),
            vram_available: true,
            avg_ram_process_mb: 4000.0,
            peak_ram_process_mb: 5000.0,
            hitch_count: 2,
            hitch_total_extra_ms: 30.0,
            worst_hitch_ms: 15.0,
            gpu: crate::run_record::GpuStatsSummary::default(),
            bottleneck: crate::run_record::BottleneckSummary::default(),
        },
        contaminated: false,
        background_stats: None,
        low_pct_history: Vec::new(),
    }
}
