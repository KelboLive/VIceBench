#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]

use super::*;
use crate::app::App;
use crate::commands::*;
use std::sync::{Arc, Mutex};

#[test]
fn drive_scene_reports_a_scene_that_is_gone() {
    let app = hermetic_app();
    let state = drive_scene_inner(&app, "No Such Scene".to_string()).unwrap();
    let msg = state
        .message
        .expect("a vanished scene must report a warning");
    assert_eq!(msg.kind, crate::app::MessageKind::Warn);
    assert!(
        msg.text.contains("no longer in your scenes folder"),
        "unexpected message: {}",
        msg.text
    );
}

#[test]
fn drive_scene_refuses_a_scene_with_no_waypoints() {
    let app = hermetic_app();
    add_scene_with_waypoints(&app, "Empty Route", vec![]);
    let state = drive_scene_inner(&app, "Empty Route".to_string()).unwrap();
    let msg = state
        .message
        .expect("a scene without waypoints must report a warning");
    assert_eq!(msg.kind, crate::app::MessageKind::Warn);
    assert!(
        msg.text.contains("no scouted waypoints"),
        "unexpected message: {}",
        msg.text
    );
    assert!(
        !app.lock().unwrap().input.is_playing(),
        "a refused drive must not start"
    );
}

#[test]
fn drive_scene_refuses_when_the_game_is_not_up() {
    let app = hermetic_app();
    add_scene_with_waypoints(&app, "Scouted Route", two_waypoints());
    // The hermetic monitor is detached by default (no matching process), so
    // Drive is refused before it ever reaches the plugin.
    let state = drive_scene_inner(&app, "Scouted Route".to_string()).unwrap();
    let msg = state
        .message
        .expect("a drive with no game up must report a warning");
    assert_eq!(msg.kind, crate::app::MessageKind::Warn);
    assert!(
        msg.text.contains("Launch"),
        "unexpected message: {}",
        msg.text
    );
    assert!(
        !app.lock().unwrap().input.is_playing(),
        "a refused drive must not start"
    );
}

#[test]
fn drive_scene_reports_when_no_plugin_folder_is_configured() {
    let app = hermetic_app();
    add_scene_with_waypoints(&app, "Scouted Route", two_waypoints());
    {
        let mut guard = app.lock().unwrap();
        guard.monitor.set_attached_for_test(true);
    }
    // No plugin dir configured (the hermetic default) → Engine::drive refuses
    // before spawning a thread, so the command surfaces the actionable error.
    let state = drive_scene_inner(&app, "Scouted Route".to_string()).unwrap();
    let msg = state
        .message
        .expect("a drive with no plugin folder must report an error");
    assert_eq!(msg.kind, crate::app::MessageKind::Error);
    assert!(
        msg.text.contains("needs the VIceBench plugin"),
        "unexpected message: {}",
        msg.text
    );
    assert!(
        !app.lock().unwrap().input.is_playing(),
        "a refused drive must not start"
    );
}

#[test]
fn drive_scene_refuses_while_a_replay_is_active() {
    let app = hermetic_app();
    add_scene_with_waypoints(&app, "Scouted Route", two_waypoints());
    app.lock().unwrap().input.set_playback_active_for_test(true);
    let state = drive_scene_inner(&app, "Scouted Route".to_string()).unwrap();
    let msg = state
        .message
        .expect("a drive during a replay must report a warning");
    assert_eq!(msg.kind, crate::app::MessageKind::Warn);
    assert!(
        msg.text.contains("already running"),
        "unexpected message: {}",
        msg.text
    );
}

#[test]
fn drive_scene_refuses_while_a_suite_is_running() {
    let app = hermetic_app();
    add_scene_with_waypoints(&app, "Scouted Route", two_waypoints());
    app.lock().unwrap().suite_active = true;
    let state = drive_scene_inner(&app, "Scouted Route".to_string()).unwrap();
    let msg = state
        .message
        .expect("a drive during a suite must report a warning");
    assert_eq!(msg.kind, crate::app::MessageKind::Warn);
    assert!(
        msg.text.contains("suite"),
        "unexpected message: {}",
        msg.text
    );
}

// ── Run matrix (Phase 3c) ────────────────────────────────────────────────

/// The busy gate: a replay in flight means the queue's first entry would start
/// on top of whatever is already injecting input.
#[test]
fn queue_custom_suite_refuses_while_a_replay_is_active() {
    let app = hermetic_app();
    add_scene_with_checkpoint(&app, "Queue Scene");
    app.lock().unwrap().input.set_playback_active_for_test(true);
    let err = match queue_custom_suite_inner(&app, vec!["Queue Scene".to_string()], vec![2]) {
        Err(e) => e,
        Ok(_) => panic!("expected a busy-gate refusal"),
    };
    assert!(err.contains("already running"), "{err}");
    assert!(
        !app.lock().unwrap().suite_active,
        "a refused queue must not activate a suite"
    );
}

/// The checkpoint gate: a scene still being set up (the unlocked plugin
/// round-trip in flight) must finish before a queue is started on top of it.
#[test]
fn queue_custom_suite_refuses_while_a_checkpoint_is_in_flight() {
    let app = hermetic_app();
    add_scene_with_checkpoint(&app, "Queue Scene");
    app.lock().unwrap().checkpoint_apply_in_flight = true;
    let err = match queue_custom_suite_inner(&app, vec!["Queue Scene".to_string()], vec![2]) {
        Err(e) => e,
        Ok(_) => panic!("expected a checkpoint-gate refusal"),
    };
    assert!(err.contains("checkpoint"), "{err}");
    assert!(!app.lock().unwrap().suite_active);
}

/// A suite already running: starting a queue on top of it would interleave two
/// queues. The command refuses and says to finish or cancel the first.
#[test]
fn queue_custom_suite_refuses_while_a_suite_is_active() {
    let app = hermetic_app();
    add_scene_with_checkpoint(&app, "Queue Scene");
    app.lock().unwrap().suite_active = true;
    let err = match queue_custom_suite_inner(&app, vec!["Queue Scene".to_string()], vec![2]) {
        Err(e) => e,
        Ok(_) => panic!("expected a suite-active refusal"),
    };
    assert!(err.contains("suite"), "{err}");
}

/// A mismatched pair of arrays (one repetition count per scene) is refused
/// rather than silently zipping to the shorter length.
#[test]
fn queue_custom_suite_refuses_mismatched_lengths() {
    let app = hermetic_app();
    add_scene_with_checkpoint(&app, "Queue Scene");
    let err = match queue_custom_suite_inner(
        &app,
        vec!["Queue Scene".to_string(), "Other Scene".to_string()],
        vec![2],
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a mismatched-length refusal"),
    };
    assert!(err.contains("exactly one repetition"), "{err}");
}

/// An empty queue (nothing added in the builder) is refused rather than
/// starting a suite that runs nothing.
#[test]
fn queue_custom_suite_refuses_an_empty_queue() {
    let app = hermetic_app();
    let err = match queue_custom_suite_inner(&app, vec![], vec![]) {
        Err(e) => e,
        Ok(_) => panic!("expected an empty-queue refusal"),
    };
    assert!(err.contains("empty"), "{err}");
}

/// A scene that's gone (deleted out from under the request, or never
/// recorded) can't be queued.
#[test]
fn queue_custom_suite_refuses_a_scene_that_is_gone() {
    let app = hermetic_app();
    let err = match queue_custom_suite_inner(&app, vec!["No Such Scene".to_string()], vec![1]) {
        Err(e) => e,
        Ok(_) => panic!("expected a missing-scene refusal"),
    };
    assert!(err.contains("not found"), "{err}");
}

/// A zero repetition count for a scene is refused — it would queue nothing
/// for that entry and silently shrink the suite.
#[test]
fn queue_custom_suite_refuses_a_zero_repetition_count() {
    let app = hermetic_app();
    add_scene_with_checkpoint(&app, "Queue Scene");
    let err = match queue_custom_suite_inner(&app, vec!["Queue Scene".to_string()], vec![0]) {
        Err(e) => e,
        Ok(_) => panic!("expected a zero-repetition refusal"),
    };
    assert!(err.contains("at least 1 repetition"), "{err}");
}

/// The happy path: an ordered list of (scene, repetitions) pairs queues as one
/// tracked suite, strictly sequential and marked custom (not matrix, not A/B).
/// The first entry is popped and arms the checkpoint gate.
#[test]
fn queue_custom_suite_queues_scenes_in_order_with_repetitions() {
    let app = hermetic_app();
    app.lock().unwrap().monitor.set_attached_for_test(true);
    add_scene_with_checkpoint(&app, "Scene A");
    add_scene_with_checkpoint(&app, "Scene B");
    queue_custom_suite_inner(
        &app,
        vec!["Scene A".to_string(), "Scene B".to_string()],
        vec![2, 1],
    )
    .unwrap();
    let guard = app.lock().unwrap();
    assert!(guard.suite_active, "the queue must activate a suite");
    assert_eq!(
        guard.suite_kind,
        Some(crate::app::SuiteKind::Custom),
        "the suite must be marked as a custom run queue"
    );
    assert_eq!(guard.suite_total, 3, "2 reps of A + 1 rep of B = 3 runs");
    // The first entry is popped and advanced; the remaining queue holds the
    // other 2 (one more A, then B) in order.
    assert_eq!(guard.suite_queue.len(), 2);
    assert_eq!(guard.suite_queue[0].scene_name, "Scene A");
    assert_eq!(guard.suite_queue[1].scene_name, "Scene B");
    assert!(
        guard.checkpoint_confirm_pending,
        "the first entry arms the checkpoint gate"
    );
}

/// Same flagged-not-fixed observation as `queue_matrix_suite`: no upper bound
/// on a queued scene's repetition count. Pinned at a large-but-safe scale.
#[test]
fn queue_custom_suite_accepts_a_large_repetition_count_without_overflowing() {
    let app = hermetic_app();
    add_scene_with_checkpoint(&app, "Queue Scene");
    queue_custom_suite_inner(&app, vec!["Queue Scene".to_string()], vec![20_000]).unwrap();
    let guard = app.lock().unwrap();
    assert_eq!(guard.suite_total, 20_000);
    assert_eq!(guard.suite_queue.len(), 19_999);
}

// ── Settings sweep ────────────────────────────────────────────────────────

#[test]
fn a_test_is_refused_with_what_is_missing() {
    let (app, _dir) = app_for_tests();
    let why = |setting, values: &[&str], weathers: &[&str]| {
        start(&app, setting, values, weathers)
            .err()
            .expect("it should be refused")
    };
    let mode = Some("display_mode");
    assert!(why(mode, &["windowed"], &[]).contains("at least two"));
    assert!(why(mode, &["windowed", "windowed"], &[]).contains("at least two"));
    assert!(why(None, &[], &["am_rain"]).contains("at least two"));
    assert!(why(Some("nope"), &["a", "b"], &[]).contains("no setting"));
    assert!(why(mode, &["windowed", "nope"], &[]).contains("isn't one of"));

    app.lock().unwrap().suite_active = true;
    assert!(why(mode, &["windowed", "borderless"], &[]).contains("already running"));
    app.lock().unwrap().suite_active = false;
    app.lock().unwrap().input.set_playback_active_for_test(true);
    assert!(why(mode, &["windowed", "borderless"], &[]).contains("already running"));
    app.lock()
        .unwrap()
        .input
        .set_playback_active_for_test(false);

    // Weather takes the plugin and a scene that knows where it starts.
    app.lock().unwrap().config.vicehook_plugin_dir = None;
    assert!(why(None, &[], &["am_rain", "am_clear"]).contains("Install it in App settings."));
    set_plugin_dir(&app);
    app.lock().unwrap().scenes[0].1.scene_state = None;
    assert!(why(None, &[], &["am_rain", "am_clear"]).contains("without where it starts"));
    app.lock().unwrap().scenes.clear();
    assert!(why(None, &[], &["am_rain", "am_clear"]).contains("no scene called"));
    assert!(
        app.lock().unwrap().ab_tests.is_empty(),
        "nothing refused is saved"
    );
}

#[test]
fn a_weather_test_is_saved_and_queued() {
    let (app, _dir) = app_for_tests();
    start(&app, None, &[], &["am_rain", "am_clear"]).unwrap();
    let guard = app.lock().unwrap();
    let [test] = guard.ab_tests.as_slice() else {
        panic!("one test");
    };
    assert_eq!(test.axis, crate::ab_test::AbAxis::Weather);
    assert!(test.by_itself());
    let names: Vec<&str> = test.arms.iter().map(|a| a.label.as_str()).collect();
    assert_eq!(names, ["Rain", "Clear"]);
    assert_eq!(guard.suite_total, 4);
    // The first is on its way.
    let next: Vec<_> = guard
        .suite_queue
        .iter()
        .map(|e| {
            (
                e.weather.as_deref().unwrap(),
                e.counts_for.as_ref().unwrap().arm_id.as_str(),
            )
        })
        .collect();
    assert_eq!(
        next,
        [
            ("am_rain", "side-1"),
            ("am_clear", "side-2"),
            ("am_clear", "side-2")
        ]
    );
}

/// One test for each weather, side by side: a value is only launched once.
#[test]
fn a_setting_in_two_weathers_makes_two_tests_and_launches_each_value_once() {
    let (app, _dir) = app_for_tests();
    let _ = start(
        &app,
        Some("display_mode"),
        &["windowed", "borderless"],
        &["am_rain", "am_clear"],
    );
    let guard = app.lock().unwrap();
    assert_eq!(guard.ab_tests.len(), 2);
    let queue = crate::ab_test::passes(&guard.ab_tests, |t, _| t.repetitions as usize);
    let values: Vec<&str> = queue
        .iter()
        .map(|e| e.sweep_setting.as_ref().unwrap().1.as_str())
        .collect();
    assert_eq!(values[..4], ["windowed"; 4]);
    assert_eq!(values[4..], ["borderless"; 4]);
    let ids: std::collections::BTreeSet<_> = queue
        .iter()
        .map(|e| e.counts_for.as_ref().unwrap().test_id.clone())
        .collect();
    assert_eq!(ids.len(), 2);
}

#[test]
fn a_test_carries_on_with_the_runs_it_is_short_of() {
    let (app, _dir) = app_for_tests();
    start(&app, None, &[], &["am_rain", "am_clear"]).unwrap();
    let id = app.lock().unwrap().ab_tests[0].id.clone();
    assert!(
        continue_test_inner(&app, id.clone()).is_err(),
        "it's running"
    );
    app.lock().unwrap().cancel_suite();
    app.lock().unwrap().pending_checkpoint_apply = None;
    continue_test_inner(&app, id.clone()).unwrap();
    assert_eq!(app.lock().unwrap().suite_total, 4);
    app.lock().unwrap().cancel_suite();
    app.lock().unwrap().pending_checkpoint_apply = None;

    assert!(
        continue_test_inner(&app, "gone".to_string())
            .err()
            .unwrap()
            .contains("deleted")
    );
    // Its runs couldn't be compared any more.
    app.lock().unwrap().scenes[0].1.starting_checkpoint = "elsewhere".to_string();
    let why = continue_test_inner(&app, id).err().unwrap();
    assert!(why.contains("was changed since"), "{why}");
}

// ── Raw settings editor ─────────────────────────────────────────────────

/// `read_settings_raw_inner` reads the settings.ini text byte-for-byte. The
/// raw editor's contract: what's in the file is what the user sees and edits.
#[test]
fn read_settings_raw_returns_the_file_text() {
    let dir = tempfile::tempdir().unwrap();
    let ini_path = dir.path().join("settings.ini");
    let content = "[Settings]\r\nhdr=on\r\nunknown=7\r\n";
    std::fs::write(&ini_path, content).unwrap();

    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.runner = Some(crate::runner::LayerId::VODKA);
        guard.settings_path = Some(ini_path);
    }

    let text = read_settings_raw_inner(&app).unwrap();
    assert_eq!(
        text, content,
        "read_settings_raw must return the file text as-is"
    );
}

/// `read_settings_raw_inner` errors when there's no settings path, mirroring
/// `save_settings_inner`'s guard but as an Err (a query with nothing to return,
/// not a mutation to warn about). The runner guard behind it isn't asserted
/// here: `active_runner()` falls back to autodetecting an installed layer, so
/// "no runner" is machine-dependent — the same reason `save_settings_inner`'s
/// runner guard has no test either.
#[test]
fn read_settings_raw_errors_without_a_path() {
    let app = hermetic_app();
    // No settings_path, no runner.
    let err = read_settings_raw_inner(&app).unwrap_err();
    assert!(
        err.contains("No settings.ini"),
        "missing path must error: {err}"
    );
}

/// `write_settings_raw_inner` writes the text byte-for-byte — no CRLF
/// re-forming, no trailing newline added. The raw editor edits the file as-is.
#[test]
fn write_settings_raw_lands_text_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let ini_path = dir.path().join("settings.ini");

    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.runner = Some(crate::runner::LayerId::VODKA);
        guard.settings_path = Some(ini_path.clone());
    }

    // LF-only text with no trailing newline — write_raw must not re-form.
    let text = "[Settings]\nhdr=on\nunknown=7";
    write_settings_raw_inner(&app, text.to_string()).unwrap();

    let landed = std::fs::read(&ini_path).unwrap();
    assert_eq!(
        landed,
        text.as_bytes(),
        "write_settings_raw must land bytes as-is"
    );
}

/// `write_settings_raw_inner` notifies on success and returns the fresh state,
/// mirroring `save_settings_inner`'s shape.
#[test]
fn write_settings_raw_notifies_on_success() {
    let dir = tempfile::tempdir().unwrap();
    let ini_path = dir.path().join("settings.ini");

    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.runner = Some(crate::runner::LayerId::VODKA);
        guard.settings_path = Some(ini_path);
    }

    let state = write_settings_raw_inner(&app, "[Settings]\nhdr=on\n".to_string()).unwrap();
    // The notification is the success signal (the backend notifies, not the
    // return value — the state carries the message).
    let msg = state.message.as_ref().expect("success must notify");
    assert!(
        msg.text.contains("Saved"),
        "success must notify: {}",
        msg.text
    );
}

/// `write_settings_raw_inner` warns (Ok, not Err) when there's no settings
/// path, mirroring `save_settings_inner`'s shape. The runner guard behind it
/// isn't asserted here for the same machine-dependent reason as the read test.
#[test]
fn write_settings_raw_warns_without_a_path() {
    let app = hermetic_app();
    // No settings_path, no runner — the guard notifies and returns Ok (like
    // save_settings_inner), not Err.
    let state = write_settings_raw_inner(&app, "text".to_string()).unwrap();
    let msg = state.message.as_ref().expect("missing path must warn");
    assert!(
        msg.text.contains("Can't save"),
        "missing path must warn: {}",
        msg.text
    );
}

/// `snapshot` reports `has_registry` from the active runner's registry surface:
/// true for a built-in (non-empty vendored registry), false for a runtime
/// layer with no vendored registry and no override — the flag the frontend
/// keys the raw-editor fallback off.
#[test]
fn snapshot_reports_has_registry_from_the_active_runners_surface() {
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.runner = Some(crate::runner::LayerId::VODKA);
    }
    let state = get_state_inner(&app).unwrap();
    assert!(state.settings.has_registry, "a built-in has a registry");
    assert!(!state.settings.registry.is_empty());

    crate::runtime_registry::inject_standard_test_layers();
    {
        let mut guard = app.lock().unwrap();
        guard.config.runner = Some(serde_json::from_str(r#""runtime_generic""#).unwrap());
    }
    let state = get_state_inner(&app).unwrap();
    assert!(
        !state.settings.has_registry,
        "a registry-less runtime layer has no registry"
    );
    assert!(state.settings.registry.is_empty());
    assert!(state.settings.launch_only.is_empty());
}

// ── Freecam waypoint editing ─────────────────────────────────────────────
