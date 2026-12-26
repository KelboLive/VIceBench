//! The rehearsal harness: drives the full benchmark pipeline — detect →
//! run → save → history → A/B — end-to-end against the stub layer
//! (`tools/stub-layer/`), with no game installed.
//!
//! Why this exists: every external contract ViceBench depends on (process
//! name, window-caption marker, plugin file protocol, settings.ini layout)
//! is a pinned guess until the real game ships. A contract drift makes the
//! app fail *silently* — a process never found, a caption never matched, a
//! settings file never resolved. This test stands up a fake VODKA install
//! folder, a fake plugin/addon folder, and a stub process that satisfies
//! every contract, then runs the real `App` state machine against them and
//! asserts the run actually lands in the store with sane numbers.
//!
//! The stub's own logic (frame curve, caption format, protocol answers) is
//! unit-tested in `tools/stub-layer/src/lib.rs`; this test is the other
//! half — the app-side contracts, exercised through the real code paths.
//! When a contract changes, one of the two fails first.
//!
//! Run it like any other test: `cargo test --test rehearsal` (it builds the
//! stub itself if it isn't built yet). Windows-only, like everything here.

#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use tempfile::TempDir;
use vicebench::app::App;
use vicebench::app_config::AppConfig;
use vicebench::hardware::HardwareInfo;
use vicebench::input_macro::{Engine, Macro, SceneState};
use vicebench::location_confirmations::ConfirmedLocations;
use vicebench::metrics::Monitor;
use vicebench::run_record::{RunStore, Stats};
use vicebench::runner::LayerId;
use vicebench::settings_ini;
use vicebench::{ab_test, kerosene_addon_plugin, vicehook_plugin};

/// The stub's stable answers, mirrored from `tools/stub-layer/src/lib.rs`
/// (`STUB_WEAPON_HASH` / `STUB_VEHICLE_MODEL_KEY`). Hard-coded here because
/// the stub crate is not a dependency of this one — if the stub's constants
/// change, this test is the app-side place that notices. The weapon hash is
/// typed `u32` here because that's what the app's `get_weapon` client
/// returns; the stub stores it as u64 and the protocol carries it as a JSON
/// number, so both sides agree on the value.
const STUB_WEAPON_HASH: u32 = 2_725_123_939;
const STUB_VEHICLE_MODEL_KEY: u64 = 3_054_228_899;

/// How long the whole rehearsal may take before it is declared stuck. The
/// run itself is ~4 s; the rest is attach, plugin round-trips, and slack.
const REHEARSAL_TIMEOUT: Duration = Duration::from_secs(90);

/// The repo root, derived from this crate's manifest dir at compile time
/// (`src-tauri/` → repo root). The stub crate lives beside `src-tauri/`.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("CARGO_MANIFEST_DIR must sit inside the repo")
        .to_path_buf()
}

/// Builds the stub layer if it isn't built yet, and returns its exe path.
/// Building inside the test (rather than requiring a pre-built stub) keeps
/// `cargo test` self-contained: a missing stub is a loud failure, never a
/// silently skipped rehearsal.
fn build_stub() -> PathBuf {
    let manifest = repo_root().join("tools").join("stub-layer");
    let exe = manifest.join("target").join("debug").join("stub-layer.exe");
    if !exe.is_file() {
        let status = Command::new("cargo")
            .args(["build"])
            .current_dir(&manifest)
            .status()
            .expect("`cargo build` must run to build the stub layer");
        assert!(status.success(), "building the stub layer failed: {status}");
    }
    assert!(
        exe.is_file(),
        "the stub layer exe is missing after build: {}",
        exe.display()
    );
    exe
}

/// A fake VODKA install folder: the root marker, the launcher config that
/// owns `dataDir`, and the settings.ini under `dataDir\7952987A\`. Every
/// file here exists only to satisfy a contract — none of it is a real game.
fn fake_vodka_root(dir: &Path) -> PathBuf {
    let root = dir.join("fake-vodka");
    std::fs::create_dir_all(&root).expect("creating the fake VODKA root");
    // Root marker: either executable identifies the folder.
    std::fs::write(root.join("vodka.exe"), b"").expect("writing the root marker");
    // The launcher config the settings path is derived from. `dataDir` is
    // absolute so the fake tree is self-contained.
    let data_dir = root.join("data");
    std::fs::write(
        root.join("launcher-config.json"),
        serde_json::to_string_pretty(&json!({
            "paths": { "dataDir": data_dir, "gameDir": root },
            "launch": { "console": "series-s", "resolution": "1920x1080" },
        }))
        .expect("serializing the fake launcher config"),
    )
    .expect("writing the fake launcher config");
    // The settings file under the title-id subfolder. Its content is
    // deliberately unrecognizable: `settings_ini::load` skips unknown keys,
    // so this proves path resolution, not the registry.
    let settings_dir = data_dir.join(vicebench::config_snapshot::SETTINGS_SUBDIR);
    std::fs::create_dir_all(&settings_dir).expect("creating the settings folder");
    std::fs::write(
        settings_dir.join("settings.ini"),
        "[Rehearsal]\nNotARealSetting = 1\n",
    )
    .expect("writing the fake settings.ini");
    root
}

/// A minimal `App` wired to the rehearsal's fake install, plugin folders,
/// and temp output/scenes dirs — the same shape `App::new` builds, minus the
/// startup side effects (config load from disk, GPU probe) that would make
/// the test depend on the machine it runs on.
///
/// This is the one `App` literal that can't reuse `app.rs`'s shared
/// `epoch_app` builder: this file is an integration test (a separate crate),
/// where `#[cfg(test)]` items don't exist. It stays field-by-field and is
/// compile-checked against `App`, so a new field fails the build here rather
/// than drifting silently.
fn rehearsal_app(
    config: AppConfig,
    settings_values: settings_ini::Values,
    settings_path: Option<PathBuf>,
) -> App {
    App {
        location_confirmations: ConfirmedLocations::default(),
        monitor: Monitor::new(
            config.target_exe.clone(),
            config
                .active_runner()
                .map(LayerId::caption_marker)
                .unwrap_or(LayerId::VODKA.caption_marker()),
        ),
        input: Engine::new(),
        hardware: HardwareInfo {
            cpu_name: "rehearsal".into(),
            logical_cores: 0,
            physical_cores: 0,
            ram_total_mb: 0.0,
            os: String::new(),
            gpu_name: "rehearsal".into(),
            gpu_vram_total_mb: 0.0,
            tool_version: String::new(),
        },
        run_store: RunStore::new(config.output_dir_abs()),
        ab_store: vicebench::ab_test::AbTestStore::new(config.output_dir_abs().join("ab-tests")),
        watch_store: vicebench::watch::WatchStore::new(config.output_dir_abs().join("watches")),
        active_run: None,
        pending_creator_run: None,
        relaunch_transition_in_flight: false,
        startup_swap_recovered: false,
        last_finished_run: None,
        active_ab: None,
        scenes: Vec::new(),
        selected_scene: None,
        recording_name: String::new(),
        pending_macro: None,
        selected_template: None,
        checkpoint_confirm_pending: false,
        scene_state_auto_apply_result: None,
        pending_checkpoint_apply: None,
        checkpoint_gen: 0,
        checkpoint_apply_in_flight: false,
        checkpoint_apply_epoch: None,
        checkpoint_settle_until: None,
        suite_queue: std::collections::VecDeque::new(),
        suite_active: false,
        suite_total: 0,
        suite_kind: None,
        sweep_pass: None,
        suite_close_by: None,
        settings_seen: None,
        settings_looked_at: None,
        settings_changed: false,
        settings_saved_in_game: false,
        suite_waiting: false,
        suite_advance_due: false,
        pending_matrix_weather: None,
        pending_counts_for: None,
        hud_enabled: false,
        plugin_install_in_flight: false,
        setup_waiting: false,
        plugin_need: None,
        build_label: String::new(),
        driver_label: String::new(),
        driver_label_is_manual: false,
        history: Arc::new(Vec::new()),
        ab_tests: Vec::new(),
        ab_tests_unreadable: 0,
        watches: Vec::new(),
        watches_unreadable: 0,
        settings_values: settings_values.clone(),
        settings_pending: settings_values,
        settings_path,
        game_scan: None,
        onboarding_reopened: false,
        message: None,
        config,
    }
}

/// The whole rehearsal in one scenario, because the pipeline is inherently
/// sequential: the stub must be up before the monitor attaches, the scene
/// must exist before the run starts, and the run must finish before the
/// store can be checked. Splitting it into parallel tests would race on the
/// single watched process name.
#[test]
fn the_full_pipeline_runs_end_to_end_against_the_stub() {
    let tmp = TempDir::new().expect("creating the rehearsal temp dir");
    let root = tmp.path();

    // -- The fake world ----------------------------------------------------
    let vodka_root = fake_vodka_root(root);
    let plugin_dir = root.join("vicehook-plugin");
    let addon_dir = root.join("kerosene-addon");
    let scenes_dir = root.join("scenes");
    let output_dir = root.join("benchmark-runs");
    for dir in [&plugin_dir, &addon_dir, &scenes_dir, &output_dir] {
        std::fs::create_dir_all(dir).expect("creating a rehearsal folder");
    }

    // A scene with no events: playback injects nothing, so the run is pure
    // telemetry — exactly what a headless rehearsal needs.
    let scene = Macro {
        name: "Rehearsal Drive".into(),
        created_at: chrono::Local::now().to_rfc3339(),
        duration_ms: 0,
        events: Vec::new(),
        ..Default::default()
    };
    scene.save(&scenes_dir).expect("saving the rehearsal scene");

    // -- The stub process --------------------------------------------------
    let stub_exe = build_stub();
    // The app matches the process by exe NAME, so the stub must run under
    // the configured target name — a copy, leaving the built artifact intact.
    let stub_path = root.join(LayerId::VODKA.default_target_exe());
    std::fs::copy(&stub_exe, &stub_path).expect("copying the stub under the target name");
    let mut stub = Command::new(&stub_path)
        .args([
            "--plugin-dir",
            &plugin_dir.display().to_string(),
            "--addon-dir",
            &addon_dir.display().to_string(),
            "--fps",
            "60",
            // Long enough to outlive the whole rehearsal; the test kills it.
            "--duration",
            "300",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawning the stub layer");

    // -- The app, wired to the fake world ----------------------------------
    // Everything the rehearsal needs differs from the defaults: the runner,
    // the fake install/plugin folders, a short run, no hotkey, and temp
    // output/scenes dirs. The rest of the config stays at its shipped
    // defaults — the rehearsal should exercise the real config shape.
    let mut config = AppConfig {
        runner: Some(LayerId::VODKA),
        layer_roots: std::collections::BTreeMap::from([(
            LayerId::VODKA.descriptor().id.to_string(),
            vodka_root.clone(),
        )]),
        vicehook_plugin_dir: Some(plugin_dir.clone()),
        kerosene_addon_dir: Some(addon_dir.clone()),
        target_exe: LayerId::VODKA.default_target_exe().to_string(),
        benchmark_duration_s: 3.0,
        pre_roll_s: 0.0,
        checkpoint_settle_s: 0.0,
        output_dir: output_dir.clone(),
        scenes_dir: scenes_dir.clone(),
        recording_hotkey: None, // no global hotkey in a test binary
        onboarding_dismissed: true,
        ..Default::default()
    };
    config.sanitize();

    let settings_path = config
        .resolve_settings_ini_path()
        .expect("the fake launcher config must resolve a settings.ini path");
    assert_eq!(
        settings_path,
        vodka_root
            .join("data")
            .join(vicebench::config_snapshot::SETTINGS_SUBDIR)
            .join("settings.ini"),
        "the settings path must come from the launcher config's dataDir"
    );
    let settings_values =
        settings_ini::load(LayerId::VODKA, &settings_path).expect("loading the fake settings.ini");

    let mut app = rehearsal_app(config, settings_values, Some(settings_path));

    // -- Detect: the monitor must find the stub by process name ------------
    let deadline = Instant::now() + REHEARSAL_TIMEOUT;
    while !app.monitor.is_attached() {
        assert!(
            Instant::now() < deadline,
            "the monitor never attached to the stub process"
        );
        app.poll_monitor();
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        app.monitor.frame_source_kind(),
        Some(vicebench::metrics::FrameSourceKind::WindowCaption),
        "with no PresentMon configured, the caption source must attach to the stub's window"
    );

    // -- The plugin protocol, through the app's own client code ------------
    vicehook_plugin::teleport(&plugin_dir, -1735.0, -638.0, 43.0, Some(1.57))
        .expect("teleport round-trip");
    let (x, y, z, heading) = vicehook_plugin::get_position(&plugin_dir).expect("get_position");
    assert!(
        (x - -1735.0).abs() < 0.01 && (y - -638.0).abs() < 0.01 && (z - 43.0).abs() < 0.01,
        "get_position must read the stub's coordinates back: ({x}, {y}, {z})"
    );
    assert!(heading.is_finite());
    assert_eq!(
        vicehook_plugin::get_weapon(&plugin_dir).expect("get_weapon"),
        STUB_WEAPON_HASH,
        "get_weapon must return the stub's stable weapon hash"
    );
    vicehook_plugin::apply_scene_state(&plugin_dir, &SceneState::default())
        .expect("scene-state auto-apply round-trip");
    assert_eq!(
        kerosene_addon_plugin::capture_vehicle(&addon_dir).expect("capture_vehicle"),
        STUB_VEHICLE_MODEL_KEY,
        "capture must read the stub's last-spawn stamp"
    );

    // -- Run: start, poll to completion, land in the store ------------------
    app.refresh_scenes();
    assert_eq!(
        app.scenes.len(),
        1,
        "the rehearsal scene must be the only scene"
    );
    app.selected_scene = Some(0);
    app.start_benchmark();
    assert!(
        app.active_run.is_some(),
        "start_benchmark must arm a run once the monitor is attached: {:?}",
        app.message
    );

    while app.last_finished_run.is_none() {
        assert!(
            Instant::now() < deadline,
            "the run never finished (target duration {}s): {:?}",
            app.config.benchmark_duration_s,
            app.message
        );
        // Same three-phase handling the telemetry thread uses: poll, complete
        // the auto-stop's pending save off the lock (plus the History rescan),
        // then publish it.
        let (_, run_save) = app.poll_monitor();
        if let Some(run_save) = run_save {
            let store = run_save.store();
            let (record, result) = run_save.save();
            let history = if result.is_ok() {
                Some(store.list_with_failures())
            } else {
                None
            };
            app.publish_run_save(record, result, history);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let record = app.last_finished_run.clone().expect("a finished run");

    assert_eq!(record.scene_name, "Rehearsal Drive");
    assert_eq!(record.runner, Some(LayerId::VODKA));
    assert_eq!(
        record.frame_source,
        Some(vicebench::metrics::FrameSourceKind::WindowCaption)
    );
    assert!(
        record.stats.sample_count >= 5,
        "a 3 s run at ~10 Hz caption cadence must capture samples, got {}",
        record.stats.sample_count
    );
    // The stub's curve is 60 fps ±11% (wave ±8%, jitter ±3%); a hitch spike
    // may or may not land inside a 3 s window, so the average stays near 60.
    assert!(
        (45.0..75.0).contains(&record.stats.avg_fps),
        "avg fps must sit near the stub's 60 fps base, got {}",
        record.stats.avg_fps
    );
    assert!(record.stats.frame_ms_p50 > 0.0);

    // The run must be on disk, not just in memory: the store's own files.
    let run_dir = output_dir.join(&record.id);
    assert!(run_dir.join("run.json").is_file(), "run.json must be saved");
    assert!(
        run_dir.join("samples.csv").is_file(),
        "samples.csv must be saved"
    );
    assert!(
        run_dir.join("hitches.csv").is_file(),
        "hitches.csv must be saved"
    );
    let samples = app
        .run_store
        .load_samples(&record.id)
        .expect("loading samples");
    assert_eq!(
        samples.len(),
        record.stats.sample_count,
        "the saved samples must round-trip"
    );

    // History: the store lists the run, and the app's history reflects it.
    let listed = app.run_store.list();
    assert_eq!(listed.len(), 1, "exactly one run must be in the store");
    assert_eq!(listed[0].id, record.id);
    assert!(
        app.history.iter().any(|r| r.id == record.id),
        "the app's history must include the finished run"
    );

    // -- A/B: a session pins the scene, the run is tagged, the verdict runs --
    let test = ab_test::AbTest {
        id: ab_test::make_ab_id(&record.scene_name),
        axis: ab_test::AbAxis::Custom,
        scene_name: record.scene_name.clone(),
        scene_macro_hash: scene.content_hash(),
        scene_fingerprint: scene.scene_fingerprint(),
        scene_starting_checkpoint: String::new(),
        settings_snapshot: settings_ini::Values::new(),
        hardware: app.hardware.clone(),
        driver_version: None,
        arms: vec![
            ab_test::AbArm {
                arm_id: "control".into(),
                label: "Control".into(),
                value: None,
            },
            ab_test::AbArm {
                arm_id: "candidate".into(),
                label: "Candidate".into(),
                value: None,
            },
        ],
        control_arm_id: "control".into(),
        repetitions: 3,
        created_at: chrono::Local::now().to_rfc3339(),
        target_setting: None,
        weather: None,
    };
    app.ab_store.save(&test).expect("saving the A/B session");
    assert!(
        app.ab_store.load(&test.id).is_some(),
        "the session must load back"
    );

    // Tag the *next* run with the session, exactly as the frontend does.
    app.active_ab = Some(ab_test::ActiveAb {
        test_id: test.id.clone(),
        arm_id: "control".into(),
    });
    app.start_benchmark();
    assert!(
        app.active_run.is_some(),
        "a tagged run must start under the session"
    );
    while app
        .last_finished_run
        .as_ref()
        .is_none_or(|r| r.ab_test_id.is_none())
    {
        assert!(Instant::now() < deadline, "the tagged run never finished");
        let (_, run_save) = app.poll_monitor();
        if let Some(run_save) = run_save {
            let store = run_save.store();
            let (record, result) = run_save.save();
            let history = if result.is_ok() {
                Some(store.list_with_failures())
            } else {
                None
            };
            app.publish_run_save(record, result, history);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let tagged = app.last_finished_run.clone().expect("the tagged run");
    assert_eq!(tagged.ab_test_id.as_deref(), Some(test.id.as_str()));
    assert_eq!(tagged.arm_id.as_deref(), Some("control"));

    // The verdict over the real tagged run: one run per arm is below the
    // minimum for a noise-band call, so the call must be InsufficientData —
    // not a crash, not a fake "LikelyReal".
    let runs = app.run_store.list();
    let verdict = ab_test::compute_verdict(&test, &runs);
    assert_eq!(verdict.test_id, test.id);
    let control = verdict
        .deltas
        .iter()
        .find(|d| d.is_control)
        .expect("the control arm must appear in the verdict");
    assert_eq!(control.call, ab_test::VerdictCall::Control);
    let candidate = verdict
        .deltas
        .iter()
        .find(|d| d.arm_id == "candidate")
        .expect("the candidate arm must appear in the verdict");
    assert_eq!(
        candidate.call,
        ab_test::VerdictCall::InsufficientData,
        "one run cannot justify a noise-band call"
    );

    // -- Cleanup -------------------------------------------------------------
    let _ = stub.kill();
    let _ = stub.wait();
    // The temp dir is removed by TempDir's Drop; nothing else may linger.
}

/// The stub's self-termination path, exercised directly: `--duration` must
/// end the process on its own, so a rehearsal that forgets to kill the stub
/// still cleans up. Also proves the stub survives long enough to be killed
/// by the test when the duration is generous.
#[test]
fn the_stub_self_terminates_on_its_duration() {
    let tmp = TempDir::new().expect("creating the temp dir");
    let stub_exe = build_stub();
    let stub_path = tmp.path().join(LayerId::VODKA.default_target_exe());
    std::fs::copy(&stub_exe, &stub_path).expect("copying the stub");

    let started = Instant::now();
    let mut stub = Command::new(&stub_path)
        .args(["--duration", "1", "--fps", "60"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawning the stub");
    let status = stub.wait().expect("waiting for the stub to exit");
    assert!(
        status.success(),
        "the stub must exit cleanly after --duration"
    );
    assert!(
        started.elapsed() < Duration::from_secs(30),
        "the stub must exit on its own, not hang"
    );
}

/// The stats the rehearsal run produces must be the real computation, not a
/// placeholder: a known sample set must yield the harmonic-mean avg fps and
/// the percentiles `Stats::compute` documents. This pins the numbers the
/// rehearsal asserts above to the same math the app ships.
#[test]
fn the_run_stats_match_the_documented_math() {
    let samples = vec![
        vicebench::metrics::Snapshot {
            t_ms: 0,
            fps: 60.0,
            frame_ms: 1000.0 / 60.0,
            cpu_process_percent: 1.0,
            cpu_system_percent: 2.0,
            ram_process_mb: 10.0,
            ram_system_used_mb: 20.0,
            vram_used_mb: 30.0,
            vram_budget_mb: 30.0,
            vram_valid: true,
            gpu: vicebench::gpu_telemetry::GpuTelemetry::default(),
        },
        vicebench::metrics::Snapshot {
            t_ms: 100,
            fps: 60.0,
            frame_ms: 1000.0 / 60.0,
            cpu_process_percent: 1.0,
            cpu_system_percent: 2.0,
            ram_process_mb: 10.0,
            ram_system_used_mb: 20.0,
            vram_used_mb: 30.0,
            vram_budget_mb: 30.0,
            vram_valid: true,
            gpu: vicebench::gpu_telemetry::GpuTelemetry::default(),
        },
        vicebench::metrics::Snapshot {
            t_ms: 200,
            fps: 30.0,
            frame_ms: 1000.0 / 30.0,
            cpu_process_percent: 1.0,
            cpu_system_percent: 2.0,
            ram_process_mb: 10.0,
            ram_system_used_mb: 20.0,
            vram_used_mb: 30.0,
            vram_budget_mb: 30.0,
            vram_valid: true,
            gpu: vicebench::gpu_telemetry::GpuTelemetry::default(),
        },
    ];
    let stats = Stats::compute(&samples, &[]);
    // Harmonic mean: 1000·3 / (16.666… + 16.666… + 33.333…) = 3000/66.666… = 45.
    assert!(
        (stats.avg_fps - 45.0).abs() < 0.01,
        "avg fps is the harmonic mean, got {}",
        stats.avg_fps
    );
    assert_eq!(stats.sample_count, 3);
    assert!((stats.frame_ms_p50 - 1000.0 / 60.0).abs() < 0.01);
    assert!((stats.worst_hitch_ms - 0.0).abs() < 1e-9);
}
