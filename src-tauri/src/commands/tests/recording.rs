#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]

use super::*;
use crate::app::App;
use crate::commands::*;
use std::sync::{Arc, Mutex};

#[test]
fn discard_pending_drops_the_captured_scene() {
    let app = hermetic_app();
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro::default());
    let state = discard_pending_inner(&app).unwrap();
    assert!(state.pending.is_none());
    assert!(app.lock().unwrap().pending_macro.is_none());
}

// ── Recording vs. a live benchmark/replay ────────────────────────────────

/// A benchmark/replay injects synthetic input through the exact same
/// global hook a recording captures from -- starting a recording while one
/// is live would silently capture the replay's own injected keys mixed
/// into the new recording. `start_recording_inner` must refuse instead.
#[test]
fn start_recording_refuses_while_a_replay_is_active() {
    let app = hermetic_app();
    app.lock().unwrap().input.set_playback_active_for_test(true);

    let state = start_recording_inner(&app).unwrap();

    assert!(
        !app.lock().unwrap().input.is_recording(),
        "recording must not have started while a replay was active"
    );
    assert!(
        state
            .message
            .is_some_and(|toast| toast.text.contains("already running")),
        "expected a busy-gate warning"
    );
}

#[test]
fn start_recording_succeeds_once_no_replay_is_active() {
    let app = hermetic_app();
    app.lock()
        .unwrap()
        .input
        .set_playback_active_for_test(false);

    start_recording_inner(&app).unwrap();

    assert!(app.lock().unwrap().input.is_recording());
}

/// Stopping a recording auto-stamps the starting position from the position
/// sampler's first waypoint, so a fresh recording carries where the player
/// began without a manual "Capture position" step. The seam feeds one sample
/// as if the plugin had answered; the stop path must carry it into the
/// pending scene's `scene_state` (position only — the rest stay default).
#[test]
fn stop_recording_auto_stamps_the_starting_position() {
    let app = hermetic_app();
    start_recording_inner(&app).unwrap();
    app.lock().unwrap().input.push_recorded_event_for_test();
    app.lock()
        .unwrap()
        .input
        .push_scout_sample_for_test(1.0, 2.0, 3.0, 0.5);

    stop_recording_inner(&app).unwrap();

    let pending = app
        .lock()
        .unwrap()
        .pending_macro
        .clone()
        .expect("stop must leave a pending scene");
    let state = pending
        .scene_state
        .expect("the first waypoint must stamp a start state");
    assert_eq!(state.x, 1.0);
    assert_eq!(state.y, 2.0);
    assert_eq!(state.z, 3.0);
    assert_eq!(state.heading, 0.5);
    // Only position is stamped — weather/vehicle/weapon stay at their defaults.
    assert_eq!(state.weather, "");
    assert!(state.vehicle_model_key.is_none());
    assert!(state.weapon_hash.is_none());
}

/// With no plugin dir there are no waypoints, so the auto-stamp is a no-op and
/// the recording stays position-less exactly as before — the manual "Capture
/// position" remains the only way to set a start state.
#[test]
fn stop_recording_without_waypoints_leaves_the_scene_positionless() {
    let app = hermetic_app();
    start_recording_inner(&app).unwrap();
    app.lock().unwrap().input.push_recorded_event_for_test();

    stop_recording_inner(&app).unwrap();

    let pending = app
        .lock()
        .unwrap()
        .pending_macro
        .clone()
        .expect("stop must leave a pending scene");
    assert!(
        pending.scene_state.is_none(),
        "no waypoints must not fabricate a start state"
    );
}

// ── Plugin install in-flight gate ────────────────────────────────────────

/// Start is pressed on the window's thread: with a plugin that never answers, it
/// still comes back at once, and it's the scene's setup that fails later.
#[test]
fn start_doesnt_wait_for_a_plugin_that_never_answers() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    {
        let mut a = app.lock().unwrap();
        a.config.vicehook_plugin_dir = Some(dir.path().to_path_buf());
        let mut scene = crate::input_macro::Macro {
            name: "Pier".to_string(),
            ..Default::default()
        };
        a.monitor.set_attached_for_test(true);
        scene.starting_checkpoint = "The pier".to_string();
        scene.scene_state = Some(crate::input_macro::SceneState {
            weather: String::new(),
            ..Default::default()
        });
        a.scenes = vec![(dir.path().join("pier.json"), scene)];
        a.selected_scene = Some(0);
    }
    let started = std::time::Instant::now();
    request_start_benchmark_inner(&app).unwrap();
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    let mut a = app.lock().unwrap();
    assert!(a.checkpoint_apply_in_flight, "it's being set up meanwhile");
    assert!(a.active_run.is_none());
    a.drop_setup();
}

/// A companion-plugin install writes its `.asi` files and config OFF the lock,
/// so the lock alone can't stop a benchmark from starting mid-install. The
/// `plugin_install_in_flight` flag is what marks that window: Start must refuse
/// while it's set, so a run can't be scored against a half-installed layer.
#[test]
fn request_start_benchmark_refuses_while_a_plugin_install_is_in_flight() {
    let app = hermetic_app();
    app.lock().unwrap().plugin_install_in_flight = true;

    let state = request_start_benchmark_inner(&app).unwrap();

    assert!(
        app.lock().unwrap().active_run.is_none(),
        "a benchmark must not start while a plugin install is in flight"
    );
    assert!(
        state
            .message
            .is_some_and(|toast| toast.text.contains("plugin install")),
        "the refused Start should explain the in-flight install"
    );
}

/// The "Yes, Start" half of a checkpointed Start honours the same in-flight
/// guard, and must leave the confirm gate armed so the user can confirm again
/// once the install finishes.
#[test]
fn confirm_checkpoint_refuses_while_a_plugin_install_is_in_flight() {
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.checkpoint_confirm_pending = true;
        guard.plugin_install_in_flight = true;
    }

    confirm_checkpoint_inner(&app).unwrap();

    let guard = app.lock().unwrap();
    assert!(
        guard.active_run.is_none(),
        "a benchmark must not start while a plugin install is in flight"
    );
    assert!(
        guard.checkpoint_confirm_pending,
        "the confirm gate must stay armed so it can be retried once the install ends"
    );
}

// ── Location promotion (the manual-confirm half of the two-condition rule —
// see `crate::location_confirmations`'s module docs) ────────────────────────

/// The full promotion rule's manual-confirm half: a landed-verified apply
/// (`scene_state_auto_apply_result == Some(Ok(()))`) whose confirm goes
/// through `confirm_checkpoint` (never the auto-confirm settle path) promotes
/// the scene's catalog location.
#[test]
fn confirm_checkpoint_promotes_a_landed_catalog_location() {
    let app = hermetic_app();
    select_scene_with_catalog_location(&app, "gtadb:L1");
    {
        let mut guard = app.lock().unwrap();
        guard.checkpoint_confirm_pending = true;
        guard.scene_state_auto_apply_result = Some(Ok(()));
    }
    isolated_config();

    confirm_checkpoint_inner(&app).unwrap();

    let guard = app.lock().unwrap();
    assert!(
        guard.location_confirmations.is_confirmed("gtadb:L1"),
        "a landed, manually-confirmed run must promote the scene's catalog location"
    );
}

/// The other half of the same rule: a FAILED landing verification
/// (`scene_state_auto_apply_result == Some(Err(_))`) must not promote the
/// location, even though the confirm still goes through the manual gate.
#[test]
fn confirm_checkpoint_does_not_promote_a_failed_landing() {
    let app = hermetic_app();
    select_scene_with_catalog_location(&app, "gtadb:L1");
    {
        let mut guard = app.lock().unwrap();
        guard.checkpoint_confirm_pending = true;
        guard.scene_state_auto_apply_result = Some(Err("didn't land".to_string()));
    }
    isolated_config();

    confirm_checkpoint_inner(&app).unwrap();

    let guard = app.lock().unwrap();
    assert!(
        !guard.location_confirmations.is_confirmed("gtadb:L1"),
        "a failed landing must never promote the location, manual confirm or not"
    );
}

/// A scene with no `location_catalog_id` (a captured, not catalog-picked,
/// position) has nothing to promote — landed-and-confirmed is a no-op, not
/// an error.
#[test]
fn confirm_checkpoint_is_a_no_op_promotion_without_a_catalog_id() {
    let app = hermetic_app();
    select_scene_with_catalog_location(&app, "gtadb:L1");
    {
        let mut guard = app.lock().unwrap();
        // Overwrite with no catalog id — a captured (not picked) position.
        guard.scenes[0].1.scene_state = Some(crate::input_macro::SceneState::default());
        guard.checkpoint_confirm_pending = true;
        guard.scene_state_auto_apply_result = Some(Ok(()));
    }
    isolated_config();

    confirm_checkpoint_inner(&app).unwrap();

    let guard = app.lock().unwrap();
    assert!(
        !guard.location_confirmations.is_confirmed("gtadb:L1"),
        "a scene with no location_catalog_id has nothing to promote"
    );
}

// ── HUD ──────────────────────────────────────────────────────────────────

#[test]
fn hud_closed_turns_the_flag_off() {
    let app = hermetic_app();
    app.lock().unwrap().hud_enabled = true;
    let state = hud_closed_inner(&app).unwrap();
    assert!(!state.hud_enabled);
    assert!(!app.lock().unwrap().hud_enabled);
}

#[test]
fn toggle_hud_flag_self_heals_when_the_window_was_dismissed() {
    let app = hermetic_app();
    // No HUD window exists → the toggle means "open": the flag flips on and
    // the persisted config comes back for the window builder.
    app.lock().unwrap().hud_enabled = false;
    let (enabled, cfg) = toggle_hud_flag_inner(&app, false).unwrap();
    assert!(enabled);
    assert_eq!(cfg.corner, crate::hud_config::HudCorner::default());
    assert!(app.lock().unwrap().hud_enabled);
    // The window exists → the toggle means "close": the flag flips off even
    // though it was already true (the self-healing rule reads reality, not
    // the flag).
    let (enabled, _) = toggle_hud_flag_inner(&app, true).unwrap();
    assert!(!enabled);
    assert!(!app.lock().unwrap().hud_enabled);
}

#[test]
fn hud_open_failure_rolls_the_flag_back_and_notifies() {
    let app = hermetic_app();
    app.lock().unwrap().hud_enabled = true;
    let state = hud_open_failed_inner(&app, "duplicate window label").unwrap();
    // The flag matches reality: no window exists, so it's off.
    assert!(!state.hud_enabled);
    assert!(!app.lock().unwrap().hud_enabled);
    // The user is told why, so the next toggle retries from a clean state.
    let message = state.message.expect("a failure message was set");
    assert!(message.text.contains("duplicate window label"));
}

#[test]
fn the_in_flight_marker_claims_once_and_releases_on_drop() {
    let marker = HudToggleInFlight::new();
    // First claim succeeds; a second one reports "already in flight" (the
    // double-toggle no-op the re-entry guard exists for).
    assert!(!marker.try_begin());
    assert!(marker.try_begin());
    // The drop guard releases the claim, so the `?` error paths can't leave
    // the marker stuck (which would disable HUD toggling until restart).
    {
        let _in_flight = HudToggleGuard(&marker);
        assert!(marker.try_begin()); // still claimed while the guard lives
    }
    assert!(!marker.try_begin()); // released by Drop
    marker.release(); // idempotent
    assert!(!marker.try_begin());
}

// ── Settings save: file I/O off the lock ─────────────────────────────────

/// Saving game settings writes `settings.ini` — real file I/O. That write must
/// run OFF the shared-state lock: holding it across the write freezes the
/// telemetry thread and every other command for as long as the disk takes.
///
/// This pins the invariant by polling the lock from a second thread WHILE the
/// save runs. A large existing `settings.ini` makes the read+parse+rewrite
/// window long enough to observe. The poller only counts an acquisition while
/// the save's staged temp file (`settings_ini::save` writes
/// `<path>.ini.vicebench-tmp` before the atomic rename) exists — that file is
/// the observable "the write is in flight" marker. Gating on it excludes the
/// window before the save even starts (no temp file yet), which a bare
/// lock-free check would count in BOTH versions and let the test pass pre-fix.
///
/// Before the fix the lock is held for the entire save, so the poller can never
/// acquire it while the temp file exists and the count stays 0; the assertion
/// fails. After the fix the lock is free during the ini write, so the poller
/// observes it and the count is >= 1.
#[test]
fn save_settings_releases_the_lock_during_the_ini_write() {
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    let app = hermetic_app();
    // A big existing settings.ini widens the unlocked write window so the
    // poller reliably observes the lock being free mid-save. `settings_ini::save`
    // reads the file, preserves every comment line byte-for-byte, and rewrites
    // the whole thing, so the staged write the poller counts scales with the file
    // size. The margin is deliberate: the suite runs ~300 tests in parallel, and
    // a too-narrow window lets the poller thread get starved of CPU and miss it
    // (a flake, not a real regression). Long lines keep the line count — and the
    // parse cost — manageable for the same byte budget.
    let dir = tempfile::tempdir().unwrap();
    let ini_path = dir.path().join("settings.ini");
    let filler_line = format!("# {}", "0123456789abcdef".repeat(12));
    let mut content = String::with_capacity(30 * 1024 * 1024);
    while content.len() < 30 * 1024 * 1024 {
        content.push_str(&filler_line);
        content.push('\n');
    }
    std::fs::write(&ini_path, content).unwrap();
    // settings_ini::save stages the new content here before the atomic rename;
    // its existence marks "the write is in flight" (same path the save uses).
    let tmp_path = ini_path.with_extension("ini.vicebench-tmp");

    {
        let mut guard = app.lock().unwrap();
        guard.config.runner = Some(crate::runner::LayerId::VODKA);
        guard.settings_path = Some(ini_path);
        // `hdr` is a valid Vodka key and non-default, so it applies on save.
        guard
            .settings_pending
            .insert("hdr".to_string(), "on".to_string());
    }

    let stop = Arc::new(AtomicBool::new(false));
    let count = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(2));
    let (stop2, count2, barrier2, app2) = (
        Arc::clone(&stop),
        Arc::clone(&count),
        Arc::clone(&barrier),
        Arc::clone(&app),
    );
    let poller = std::thread::spawn(move || {
        barrier2.wait();
        while !stop2.load(Ordering::SeqCst) {
            if let Ok(guard) = app2.try_lock() {
                // Count only while the staged write is in flight AND the pending
                // value hasn't been applied yet. The temp-file gate excludes the
                // pre-save window (no temp file yet) that a bare lock-free check
                // would count in both versions.
                if tmp_path.exists() && !guard.settings_values.contains_key("hdr") {
                    count2.fetch_add(1, Ordering::SeqCst);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });

    barrier.wait();
    let result = save_settings_inner(&app);
    stop.store(true, Ordering::SeqCst);
    poller.join().unwrap();

    assert!(result.is_ok(), "save_settings_inner should succeed");
    assert!(
        count.load(Ordering::SeqCst) >= 1,
        "the lock was never observed free while the staged ini write was in \
         flight — it is still held across the whole save (the pre-fix behavior \
         this regression pins)"
    );
    // The save genuinely applied the pending value.
    assert!(app.lock().unwrap().settings_values.contains_key("hdr"));
}

// ── Delete: lock release across the history rescan ──────────────────────
