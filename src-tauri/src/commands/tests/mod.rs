//! Tests for the command surface.
//!
//! Each command is split into an `_inner` function (taking `&SharedApp`) and a
//! thin `#[tauri::command]` wrapper. These tests call the inner functions
//! directly, bypassing the Tauri runtime, and assert the returned [`AppState`]
//! actually reflects the mutation — not merely that the call returned `Ok`.
//!
//! The `App` is built hermetically from `app.rs`'s shared `epoch_app` test
//! builder so no test pays for `App::new`'s startup side effects (config load,
//! hardware/GPU probe, process enumeration) or reads a stale config from a real
//! run. Commands that persist point the config at an isolated temp file (see
//! [`crate::app_config::set_test_config_path`]) so nothing is written next to
//! the test binary.
//!
//! This file is large and the tests are grouped by the command they cover — grep
//! for the behavior you're changing and edit that section rather than reading it
//! all.

#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]

use crate::app::App;
use crate::commands::*;
use std::sync::{Arc, Mutex};

mod catalog;
mod flythrough;
mod history;
mod packs;
mod recording;
mod runs;
mod scenes;
mod state;

/// A hermetic `App` behind the shared-state mutex, built from `app.rs`'s
/// shared `epoch_app` test builder so it skips `App::new`'s startup side
/// effects. The builder is compile-checked against `App`'s fields, so a field
/// added or removed fails the build rather than drifting silently.
pub(crate) fn hermetic_app() -> Arc<Mutex<App>> {
    Arc::new(Mutex::new(crate::app::epoch_app()))
}

/// Point the config (and the location-confirmations store) at isolated temp
/// files for commands that persist, so the write lands outside the test
/// binary's directory. Set once per test binary (the first caller's path
/// wins); every persisting test shares those files.
pub(crate) fn isolated_config() {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("vicebench-cmd-tests-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    crate::app_config::set_test_config_path(dir.join("vicebench-config.json"));
    crate::location_confirmations::set_test_store_path(
        dir.join("vicebench-confirmed-locations.json"),
    );
}

// ── Selection ────────────────────────────────────────────────────────────

pub(crate) fn plan(name: &str, kind: crate::scene_plan::PlanKind) -> crate::scene_plan::ScenePlan {
    use crate::scene_plan::PlanPoint;
    crate::scene_plan::ScenePlan {
        name: name.to_string(),
        kind,
        path: vec![PlanPoint { x: 0.0, y: 0.0 }, PlanPoint { x: 0.0, y: 100.0 }],
        speed: 10.0,
        style: Default::default(),
        vehicle: Some(crate::vehicle_catalog::all()[0].name.clone()),
        height: 20.0,
        tilt: 0.0,
        weather: "am_rain".to_string(),
        look: Default::default(),
        spot: None,
        end_height: None,
        lean: false,
    }
}

/// A session saved to disk and pinned as the active A/B tag, with a scene
/// carrying a starting checkpoint so the queued suite's first advance arms the
/// gate (the monitor is never attached in a test binary) instead of starting
/// blind. Returns the session id and the store's tempdir — the caller must keep
/// the tempdir alive for the session to stay on disk.
pub(crate) fn seed_ab_session(
    app: &Arc<Mutex<App>>,
    repetitions: u32,
) -> (String, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let test = crate::ab_test::AbTest {
        id: "2026-12-17_140512_build-compare".to_string(),
        axis: crate::ab_test::AbAxis::Custom,
        scene_name: "Downtown Drive".to_string(),
        scene_macro_hash: "9f2c7ab1".to_string(),
        scene_fingerprint: String::new(),
        scene_starting_checkpoint: "Downtown bookmark".to_string(),
        settings_snapshot: Default::default(),
        hardware: crate::hardware::HardwareInfo {
            cpu_name: String::new(),
            logical_cores: 0,
            physical_cores: 0,
            ram_total_mb: 0.0,
            os: String::new(),
            gpu_name: String::new(),
            gpu_vram_total_mb: 0.0,
            tool_version: String::new(),
        },
        driver_version: None,
        arms: vec![crate::ab_test::AbArm {
            arm_id: "a".to_string(),
            label: "Build A".to_string(),
            value: None,
        }],
        control_arm_id: "a".to_string(),
        repetitions,
        created_at: "2026-12-17T12:00:00-05:00".to_string(),
        target_setting: None,
        weather: None,
    };
    {
        let mut guard = app.lock().unwrap();
        guard.ab_store = crate::ab_test::AbTestStore::new(dir.path().to_path_buf());
        guard.ab_store.save(&test).unwrap();
        guard.active_ab = Some(crate::ab_test::ActiveAb {
            test_id: test.id.clone(),
            arm_id: "a".to_string(),
        });
        guard.scenes = vec![(
            std::path::PathBuf::from("scene.vmacro.json"),
            crate::input_macro::Macro {
                name: "Downtown Drive".to_string(),
                starting_checkpoint: "Downtown bookmark".to_string(),
                ..Default::default()
            },
        )];
    }
    (test.id, dir)
}

/// Builds a scene with a catalog-picked location and selects it, mirroring
/// `app::checkpointed_epoch_app` but for this file's `hermetic_app` builder
/// (that one lives in `app.rs` behind `#[cfg(test)]` and isn't reachable
/// from here as an integration point — `App`'s fields are, so this just sets
/// them directly, compile-checked against `App` like every other literal
/// here).
pub(crate) fn select_scene_with_catalog_location(app: &Arc<Mutex<App>>, source_id: &str) {
    use crate::input_macro::{Macro, SceneState};
    let mut guard = app.lock().unwrap();
    guard.scenes = vec![(
        std::path::PathBuf::from("scene.vmacro.json"),
        Macro {
            scene_state: Some(SceneState {
                location_catalog_id: Some(source_id.to_string()),
                ..Default::default()
            }),
            ..Default::default()
        },
    )];
    guard.selected_scene = Some(0);
}

/// A minimal-but-valid [`crate::run_record::RunRecord`], enough for its
/// `run.json` to parse back in a History rescan. Every field the struct
/// requires (no `#[serde(default)]`) is filled; the optional ones are `None`.
pub(crate) fn minimal_record(id: &str) -> crate::run_record::RunRecord {
    crate::run_record::RunRecord {
        id: id.to_string(),
        scene_name: "Test Scene".to_string(),
        scene_starting_checkpoint: String::new(),
        scene_requires_mods: Vec::new(),
        scene_macro_hash: String::new(),
        scene_fingerprint: String::new(),
        runner: None,
        started_at: "2026-12-16T19:30:45-05:00".to_string(),
        duration_s: 1.0,
        frame_source: None,
        target_exe: "test.exe".to_string(),
        build: crate::build_identity::BuildIdentity {
            git_describe: None,
            git_commit: None,
            git_dirty: false,
            exe_blake3: None,
            exe_size_bytes: None,
            exe_modified: None,
            label: None,
        },
        hardware: crate::hardware::HardwareInfo {
            cpu_name: String::new(),
            logical_cores: 0,
            physical_cores: 0,
            ram_total_mb: 0.0,
            os: String::new(),
            gpu_name: String::new(),
            gpu_vram_total_mb: 0.0,
            tool_version: String::new(),
        },
        driver_version: None,
        settings_snapshot: std::collections::BTreeMap::new(),
        effective_settings: None,
        ran_with_creator_settings: false,
        launch_summary: None,
        ab_test_id: None,
        arm_id: None,
        matrix_weather: None,
        stats: crate::run_record::Stats {
            sample_count: 0,
            duration_s: 0.0,
            avg_fps: 0.0,
            min_fps: 0.0,
            max_fps: 0.0,
            low_1pct_fps: 0.0,
            low_0_1pct_fps: 0.0,
            frame_ms_p50: 0.0,
            frame_ms_p95: 0.0,
            frame_ms_p99: 0.0,
            avg_cpu_process_percent: 0.0,
            peak_cpu_process_percent: 0.0,
            avg_cpu_system_percent: 0.0,
            avg_vram_mb: 0.0,
            peak_vram_mb: 0.0,
            vram_budget_mb: Some(0.0),
            vram_available: true,
            avg_ram_process_mb: 0.0,
            peak_ram_process_mb: 0.0,
            hitch_count: 0,
            hitch_total_extra_ms: 0.0,
            worst_hitch_ms: 0.0,
            gpu: crate::run_record::GpuStatsSummary::default(),
            bottleneck: crate::run_record::BottleneckSummary::default(),
        },
        contaminated: false,
        background_stats: None,
        low_pct_history: Vec::new(),
    }
}

/// Writes one run folder (`root/<id>/run.json`) from a serialized template,
/// substituting the id. Used to seed many runs so a History rescan has real
/// O(n) work to do.
pub(crate) fn write_run_folder(root: &std::path::Path, id: &str, template: &str) {
    let dir = root.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("run.json"), template.replace("__ID__", id)).unwrap();
}

// ── Repeatability panel ──────────────────────────────────────────────────

/// A minimal-but-valid [`crate::ab_test::AbTest`] for round-tripping through
/// [`crate::ab_test::AbTestStore`] — mirrors `ab_test.rs`'s own private test
/// helper (`session`), which isn't visible from here.
pub(crate) fn minimal_ab_test(id: &str) -> crate::ab_test::AbTest {
    crate::ab_test::AbTest {
        id: id.to_string(),
        axis: crate::ab_test::AbAxis::Custom,
        scene_name: "Test Scene".to_string(),
        scene_macro_hash: "deadbeef".to_string(),
        scene_fingerprint: String::new(),
        scene_starting_checkpoint: String::new(),
        settings_snapshot: Default::default(),
        hardware: crate::hardware::HardwareInfo {
            cpu_name: String::new(),
            logical_cores: 0,
            physical_cores: 0,
            ram_total_mb: 0.0,
            os: String::new(),
            gpu_name: String::new(),
            gpu_vram_total_mb: 0.0,
            tool_version: String::new(),
        },
        driver_version: None,
        arms: vec![crate::ab_test::AbArm {
            arm_id: "a".to_string(),
            label: "Build A".to_string(),
            value: None,
        }],
        control_arm_id: "a".to_string(),
        repetitions: 1,
        created_at: "2026-12-17T12:00:00-05:00".to_string(),
        target_setting: None,
        weather: None,
    }
}

/// A hermetic app with one saved run in History and an empty watch store in a
/// tempdir, for the baseline-watch commands. The tempdir must outlive the test
/// — the watch store writes into it.
pub(crate) fn seed_watch_app(run_id: &str) -> (Arc<Mutex<App>>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    let template = serde_json::to_string(&minimal_record(run_id)).unwrap();
    write_run_folder(dir.path(), run_id, &template);
    {
        let mut guard = app.lock().unwrap();
        guard.run_store = crate::run_record::RunStore::new(dir.path().to_path_buf());
        guard.watch_store = crate::watch::WatchStore::new(dir.path().join("watches"));
        guard.refresh_history();
    }
    (app, dir)
}

/// Adds a scene carrying `waypoints` to the hermetic app's scene list. The
/// drive command resolves scenes by their stable `name` identity, so the list
/// (not the selection) is what it reads.
pub(crate) fn add_scene_with_waypoints(
    app: &Arc<Mutex<App>>,
    name: &str,
    waypoints: Vec<crate::input_macro::Waypoint>,
) {
    app.lock().unwrap().scenes.push((
        std::path::PathBuf::new(),
        crate::input_macro::Macro {
            name: name.to_string(),
            waypoints,
            ..Default::default()
        },
    ));
}

/// Two world-space waypoints — enough for the drive's "has waypoints" gate.
pub(crate) fn two_waypoints() -> Vec<crate::input_macro::Waypoint> {
    vec![
        crate::input_macro::Waypoint {
            t_ms: 0,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            heading: 0.0,
        },
        crate::input_macro::Waypoint {
            t_ms: 1000,
            x: 10.0,
            y: 0.0,
            z: 0.0,
            heading: 0.0,
        },
    ]
}

/// Adds a scene carrying a captured `scene_state` to the hermetic app's scene
/// list. The matrix command needs a captured state — it teleports to the
/// captured position and applies each pass's weather alongside it — so the
/// gates read this list.
pub(crate) fn add_scene_with_state(app: &Arc<Mutex<App>>, name: &str) {
    app.lock().unwrap().scenes.push((
        std::path::PathBuf::new(),
        crate::input_macro::Macro {
            name: name.to_string(),
            scene_state: Some(crate::input_macro::SceneState::default()),
            ..Default::default()
        },
    ));
}

/// Points the hermetic app's config at a companion-plugin folder. The matrix
/// needs the plugin to set each pass's weather (there is no other way to vary
/// conditions), so every happy-path/gate test sets it.
pub(crate) fn set_plugin_dir(app: &Arc<Mutex<App>>) {
    app.lock().unwrap().config.vicehook_plugin_dir =
        Some(std::path::PathBuf::from("C:/plugins/vicehook-plugin"));
}

// ── Run queue (queue-builder UI) ─────────────────────────────────────────

/// Adds a scene carrying a starting checkpoint (but no captured scene state)
/// to the hermetic app's scene list. A checkpoint with no captured state arms
/// the manual confirm gate without attempting an apply (see
/// `checkpoint_prepare`), which is what every queue test needs: the monitor is
/// never attached in a test binary, so a scene with NO checkpoint would hit
/// `start_benchmark`'s "no process found" refusal and the queue would be
/// cleared by `fail_suite_if_start_failed` before the test could observe it.
pub(crate) fn add_scene_with_checkpoint(app: &Arc<Mutex<App>>, name: &str) {
    app.lock().unwrap().scenes.push((
        std::path::PathBuf::new(),
        crate::input_macro::Macro {
            name: name.to_string(),
            starting_checkpoint: format!("{name} bookmark"),
            ..Default::default()
        },
    ));
}

/// Points the hermetic app at a runner + a (nonexistent, which `save`
/// tolerates — it reads "file not found" as an empty file) settings.ini path,
/// so the sweep's live-apply has something to write to. Every gate test that
/// gets past the scene/setting checks needs this; the earlier gates (busy,
/// checkpoint-in-flight, suite-active) don't even reach the apply, so they
/// don't need it.
pub(crate) fn set_sweep_runner(app: &Arc<Mutex<App>>, ini_path: &std::path::Path) {
    let mut guard = app.lock().unwrap();
    guard.config.runner = Some(crate::runner::LayerId::VODKA);
    guard.config.set_root(
        crate::runner::LayerId::VODKA,
        ini_path.parent().unwrap().to_path_buf(),
    );
    guard.settings_path = Some(ini_path.to_path_buf());
}

// ── Tests VIceBench does by itself ───────────────────────────────────────

pub(crate) fn start(
    app: &Arc<Mutex<App>>,
    setting: Option<&str>,
    values: &[&str],
    weathers: &[&str],
) -> Result<AppState, String> {
    let owned = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    start_test_inner(
        app,
        "Test Scene".to_string(),
        setting.map(str::to_string),
        owned(values),
        owned(weathers),
        2,
    )
}

/// An app a test can start in, and where it keeps its tests.
pub(crate) fn app_for_tests() -> (Arc<Mutex<App>>, tempfile::TempDir) {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    add_scene_with_state(&app, "Test Scene");
    set_plugin_dir(&app);
    set_sweep_runner(&app, &dir.path().join("settings.ini"));
    app.lock().unwrap().ab_store = crate::ab_test::AbTestStore::new(dir.path().join("ab"));
    (app, dir)
}

pub(crate) fn cam_waypoint(t_ms: u64, x: f32) -> crate::input_macro::CamWaypoint {
    crate::input_macro::CamWaypoint {
        above_ground: None,
        t_ms,
        x,
        y: 0.0,
        z: 0.0,
        pitch: 0.0,
        yaw: 0.0,
        leg_ms_override: None,
        label: None,
        ..Default::default()
    }
}

/// `x` doubles as a stable identity marker through these tests — distinct
/// from `t_ms`, which `remove_cam_waypoint`/`move_cam_waypoint_*` rewrite on
/// every call — so assertions can tell which stop ended up where without
/// depending on the very field being recomputed.
pub(crate) fn pending_with_waypoints(app: &Arc<Mutex<App>>, xs: &[f32]) {
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro {
        category: "Freecam".to_string(),
        cam_waypoints: xs
            .iter()
            .enumerate()
            .map(|(i, &x)| cam_waypoint(i as u64 * 3_000, x))
            .collect(),
        ..Default::default()
    });
}

pub(crate) const LANDED: &str = r#"{"ok":true,"x":101.5,"y":202.5,"z":63.2,"heading":1.25,"water":false,"message":"teleported"}"#;
