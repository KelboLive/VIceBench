#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]

use super::*;
use crate::app::App;
use crate::commands::*;
use std::sync::{Arc, Mutex};

#[test]
fn get_state_snapshots_the_current_app() {
    let app = hermetic_app();
    // Seed a known field so the snapshot has something to prove it read state.
    app.lock().unwrap().build_label = "seeded".to_string();
    let state = get_state_inner(&app).unwrap();
    assert_eq!(state.build_label, "seeded");
    // A fresh app has no selection, no pending scene, no active A/B tag.
    assert_eq!(state.selected_scene, None);
    assert!(state.pending.is_none());
    assert!(state.active_ab.is_none());
}

/// A panic anywhere while holding the lock (telemetry thread, another
/// command, whatever) must not permanently brick the command surface --
/// `lock_app` recovers poisoning the same way `telemetry.rs` already does,
/// so a later command still succeeds instead of erroring forever with
/// "state lock poisoned".
#[test]
fn commands_survive_a_poisoned_lock() {
    let app = hermetic_app();
    app.lock().unwrap().build_label = "before-panic".to_string();

    // Poison the lock: a thread that panics while holding it.
    let poisoner = Arc::clone(&app);
    let result = std::thread::spawn(move || {
        let _guard = poisoner.lock().unwrap();
        panic!("simulated panic while holding the app lock");
    })
    .join();
    assert!(result.is_err(), "the poisoner thread should have panicked");
    assert!(app.is_poisoned());

    // A subsequent command must still succeed, recovering the state rather
    // than failing with "state lock poisoned".
    let state = get_state_inner(&app).unwrap();
    assert_eq!(state.build_label, "before-panic");
}

/// The phase-split commands (stop/import/settings-save) took the lock
/// directly instead of through [`lock_app`], so a poisoned lock bricked them
/// with "state lock poisoned" while every other command recovered — the
/// exact brick `lock_app` exists to prevent. After the poison, each split
/// phase-1 site must still succeed.
#[test]
fn phase_split_commands_survive_a_poisoned_lock() {
    let app = hermetic_app();
    app.lock().unwrap().build_label = "before-panic".to_string();

    // Poison the lock: a thread that panics while holding it.
    let poisoner = Arc::clone(&app);
    let result = std::thread::spawn(move || {
        let _guard = poisoner.lock().unwrap();
        panic!("simulated panic while holding the app lock");
    })
    .join();
    assert!(result.is_err(), "the poisoner thread should have panicked");
    assert!(app.is_poisoned());

    // `stop_benchmark_inner`'s phase-1 lock must recover, not error. No run
    // is active, so it takes the snapshot-only path and still returns Ok.
    let state = stop_benchmark_inner(&app).unwrap();
    assert_eq!(state.build_label, "before-panic");

    // `save_settings_inner`'s phase-1 lock must recover too. No settings.ini
    // is configured, so it warns and returns Ok with the snapshot.
    let state = save_settings_inner(&app).unwrap();
    assert_eq!(state.build_label, "before-panic");
}

// ── Labels ───────────────────────────────────────────────────────────────

#[test]
fn set_build_label_stamps_the_label() {
    let app = hermetic_app();
    let state = set_build_label_inner(&app, "test-build".to_string()).unwrap();
    assert_eq!(state.build_label, "test-build");
    assert_eq!(app.lock().unwrap().build_label, "test-build");
}

#[test]
fn set_driver_label_stamps_the_label() {
    let app = hermetic_app();
    let state = set_driver_label_inner(&app, "test-driver".to_string()).unwrap();
    assert_eq!(state.driver_label, "test-driver");
    assert_eq!(app.lock().unwrap().driver_label, "test-driver");
}

/// `set_driver_label` also marks the label manual, so a later hardware
/// re-probe (adapter switch) must not clobber it — see
/// `refresh_hardware_does_not_overwrite_a_manual_driver_label` below.
#[test]
fn set_driver_label_marks_the_label_manual() {
    let app = hermetic_app();
    set_driver_label_inner(&app, "test-driver".to_string()).unwrap();
    assert!(app.lock().unwrap().driver_label_is_manual);
}

// ── Driver label: re-probed on refresh, unless manually overridden ───────

/// Regression: before the fix, `wmi::driver_version_label` was only ever
/// called once, in `App::new` — a VRAM adapter switch refreshed
/// `hardware.gpu_name` (and everything else `refresh_hardware_inner` touches)
/// but never re-probed the driver label, so switching to an adapter with a
/// different driver left the dashboard showing the old one. Seeding a label
/// no real WMI driver-version string would ever equal, then calling
/// `refresh_hardware_inner`, pins that it gets re-probed (overwritten) when
/// the label is still auto-detected — same discriminator the content-hash
/// and `ab_tests`-cache regressions use, just checking for a CHANGE instead
/// of a cache hit.
#[test]
fn refresh_hardware_reprobes_the_driver_label_when_auto_detected() {
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.driver_label = "stale-sentinel-driver-version-9999".to_string();
        guard.driver_label_is_manual = false;
    }

    refresh_hardware_inner(&app).unwrap();

    assert_ne!(
        app.lock().unwrap().driver_label,
        "stale-sentinel-driver-version-9999",
        "an auto-detected driver label must be re-probed on a hardware \
         refresh, not left at its stale value (the pre-fix behavior this \
         regression pins)"
    );
}

/// The other half: once `set_driver_label` has stamped a manual label, a
/// hardware refresh must leave it alone.
#[test]
fn refresh_hardware_does_not_overwrite_a_manual_driver_label() {
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.driver_label = "my manual driver label".to_string();
        guard.driver_label_is_manual = true;
    }

    refresh_hardware_inner(&app).unwrap();

    assert_eq!(
        app.lock().unwrap().driver_label,
        "my manual driver label",
        "a manually-set driver label must survive a hardware refresh"
    );
}

// ── Runtime registry updates ──────────────────────────────────────────────

/// `discard_registry_update` clears the active runner's cached pending check,
/// so `registry_update_status`'s `check_pending` flips back to false after a
/// visible Discard — it no longer merely clears local frontend state while
/// the backend keeps reporting a diff the user already dismissed.
#[test]
fn discard_registry_update_clears_the_cached_pending_check() {
    let app = hermetic_app();
    let runner = crate::runner::LayerId::LARP_MORE_BETTER;
    app.lock().unwrap().config.runner = Some(runner);

    crate::registry_update::cache_pending_check(
        runner,
        crate::registry_update::PendingCheck {
            source_url: "https://example.test/settings.rs".to_string(),
            fetched_at: "2026-12-19T00:00:00+00:00".to_string(),
            registry: crate::registry_update::ParsedRegistry {
                settings: Vec::new(),
                renamed_keys: Vec::new(),
            },
        },
    );
    assert!(crate::registry_update::has_pending_check(runner));

    discard_registry_update_inner(&app).unwrap();
    assert!(!crate::registry_update::has_pending_check(runner));
}

/// A no-op (not an error) when no runner is picked and nothing was pending —
/// Discard is idempotent, unlike Apply.
#[test]
fn discard_registry_update_is_a_noop_without_a_runner() {
    let app = hermetic_app();
    assert!(app.lock().unwrap().config.runner.is_none());
    assert!(discard_registry_update_inner(&app).is_ok());
}

// ── Background layer freshness ────────────────────────────────────────────

/// `layer_freshness` reports one row per registered layer in [`LayerId::all`]
/// order — built-ins first, then runtime-registered layers — and a layer the
/// background pass hasn't covered yet reports `never_checked` with no
/// provenance. Runtime layers are injected first so the row count is
/// deterministic even though the store is process-global.
#[test]
fn layer_freshness_reports_one_row_per_registered_layer() {
    crate::runtime_registry::inject_standard_test_layers();
    let _guard = crate::layer_freshness::test_lock();
    // The store is process-global and other tests may have stored layers
    // earlier in the run; start from a guaranteed-empty store so the
    // "nothing stored yet" assertion below is deterministic.
    crate::layer_freshness::clear();

    let rows = layer_freshness().unwrap();
    assert_eq!(
        rows.len(),
        crate::runner::LayerId::all().len(),
        "one row per registered layer"
    );
    // Built-ins first, in `LayerId::ALL` order.
    assert_eq!(rows[0].runner, "vodka");
    assert_eq!(rows[1].runner, "larpmorebetter");
    assert_eq!(rows[2].runner, "larpcity");
    // Runtime layers follow, in `layers.json` order.
    assert_eq!(rows[3].runner, "darner");
    assert_eq!(rows[4].runner, "runtime_generic");
    assert_eq!(rows[5].runner, "runtime_scan");

    // Nothing has been stored yet: every row is `never_checked`, with no
    // provenance and no changes counted.
    for row in &rows {
        assert_eq!(row.status, crate::layer_freshness::STATUS_NEVER_CHECKED);
        assert_eq!(row.checked_at, None);
        assert_eq!(row.source_url, None);
        assert_eq!(row.setting_count, None);
        assert_eq!(row.change_count, 0);
        assert_eq!(row.error, None);
    }
}

/// A stored freshness result surfaces through the row: the status, provenance
/// and diff size come off the wire unchanged, and the row carries the layer's
/// display name for the badge's label.
#[test]
fn layer_freshness_surfaces_a_stored_result() {
    let _guard = crate::layer_freshness::test_lock();

    crate::layer_freshness::store(
        crate::runner::LayerId::VODKA,
        crate::layer_freshness::LayerFreshness {
            status: crate::layer_freshness::STATUS_UPDATE_AVAILABLE,
            checked_at: "2026-12-21T12:00:00+00:00".to_string(),
            source_url: Some("https://example.test/settings.rs".to_string()),
            setting_count: Some(42),
            change_count: 3,
            error: None,
        },
    );

    let rows = layer_freshness().unwrap();
    let vodka = rows
        .iter()
        .find(|r| r.runner == "vodka")
        .expect("vodka row");
    assert_eq!(
        vodka.status,
        crate::layer_freshness::STATUS_UPDATE_AVAILABLE
    );
    assert_eq!(
        vodka.checked_at.as_deref(),
        Some("2026-12-21T12:00:00+00:00")
    );
    assert_eq!(
        vodka.source_url.as_deref(),
        Some("https://example.test/settings.rs")
    );
    assert_eq!(vodka.setting_count, Some(42));
    assert_eq!(vodka.change_count, 3);
    assert_eq!(vodka.error, None);
    assert_eq!(vodka.display_name, "VODKA Continued");

    // The uncovered layers stay `never_checked` — the stored row doesn't
    // bleed into them.
    let larp = rows
        .iter()
        .find(|r| r.runner == "larpcity")
        .expect("larpcity row");
    assert_eq!(larp.status, crate::layer_freshness::STATUS_NEVER_CHECKED);
    assert_eq!(larp.checked_at, None);
}

// ── Benchmark duration (clamps + persists) ───────────────────────────────

#[test]
fn set_benchmark_duration_clamps_to_the_valid_range() {
    isolated_config();
    let app = hermetic_app();
    // In-range value passes through untouched.
    let state = set_benchmark_duration_inner(&app, 30.0).unwrap();
    assert_eq!(state.config.benchmark_duration_s, 30.0);
    // Below the floor is clamped up to 1s.
    let state = set_benchmark_duration_inner(&app, 0.5).unwrap();
    assert_eq!(state.config.benchmark_duration_s, 1.0);
    // Above the ceiling is clamped down to 86400s.
    let state = set_benchmark_duration_inner(&app, 1_000_000.0).unwrap();
    assert_eq!(state.config.benchmark_duration_s, 86400.0);
    // A non-finite value falls back to the 120s default rather than poisoning
    // the `Duration::from_secs_f64` downstream.
    let state = set_benchmark_duration_inner(&app, f64::NAN).unwrap();
    assert_eq!(state.config.benchmark_duration_s, 120.0);
}

// ── Onboarding (persists the dismissal) ──────────────────────────────────

#[test]
fn dismiss_onboarding_hides_the_banner() {
    isolated_config();
    let app = hermetic_app();
    // A fresh app shows the banner.
    assert!(get_state_inner(&app).unwrap().onboarding.is_some());
    let state = dismiss_onboarding_inner(&app).unwrap();
    assert!(state.config.onboarding_dismissed);
    // The banner is gone from the snapshot once dismissed.
    assert!(state.onboarding.is_none());
}

// ── A/B tag ──────────────────────────────────────────────────────────────

#[test]
fn clear_active_ab_drops_the_tag() {
    let app = hermetic_app();
    app.lock().unwrap().active_ab = Some(crate::ab_test::ActiveAb {
        test_id: "test".to_string(),
        arm_id: "arm".to_string(),
    });
    let state = clear_active_ab_inner(&app).unwrap();
    assert!(state.active_ab.is_none());
    assert!(app.lock().unwrap().active_ab.is_none());
}

#[test]
fn create_ab_test_reports_a_failed_save_and_pins_no_session() {
    let app = hermetic_app();
    app.lock().unwrap().scenes.push((
        std::path::PathBuf::from("scene.vmacro.json"),
        crate::input_macro::Macro {
            name: "Test Scene".to_string(),
            ..Default::default()
        },
    ));
    // Point the ab_store at a regular file. `save` does
    // `create_dir_all(<root>/<id>)`, and an ancestor that is a non-directory
    // makes that fail on every platform, so the save returns Err. The command
    // must surface it as Err — not Ok — so the frontend keeps the create draft
    // instead of resetting it on a "successful" save that never landed.
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("not-a-dir");
    std::fs::write(&blocker, b"").unwrap();
    app.lock().unwrap().ab_store = crate::ab_test::AbTestStore::new(blocker);

    let err = match create_ab_test_inner(
        &app,
        0,
        crate::ab_test::AbAxis::Custom,
        vec![AbArmInput {
            arm_id: "a".to_string(),
            label: "A".to_string(),
        }],
        "a".to_string(),
        1,
        None,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a failed save to report an error, not Ok"),
    };
    assert!(
        err.contains("Couldn't save the test"),
        "unexpected error: {err}"
    );
    // A failed create must not pin an active session either.
    assert!(app.lock().unwrap().active_ab.is_none());
}

// ── Run N× (A/B suite) ───────────────────────────────────────────────────

/// The busy gate: a replay in flight means the suite's first scene would start
/// on top of whatever is already injecting input. Refused before anything is
/// queued.
#[test]
fn run_ab_session_refuses_while_a_replay_is_active() {
    let app = hermetic_app();
    app.lock().unwrap().input.set_playback_active_for_test(true);
    let err = match run_ab_session_inner(&app) {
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
/// round-trip in flight) must finish before a suite is queued on top of it.
#[test]
fn run_ab_session_refuses_while_a_checkpoint_is_in_flight() {
    let app = hermetic_app();
    app.lock().unwrap().checkpoint_apply_in_flight = true;
    let err = match run_ab_session_inner(&app) {
        Err(e) => e,
        Ok(_) => panic!("expected a checkpoint-gate refusal"),
    };
    assert!(err.contains("checkpoint"), "{err}");
    assert!(!app.lock().unwrap().suite_active);
}

/// No active A/B tag: the runs need an arm to be tagged with, so the command
/// refuses and points the person at the A/B tab.
#[test]
fn run_ab_session_refuses_without_an_active_ab_tag() {
    let app = hermetic_app();
    // active_ab is None by default.
    let err = match run_ab_session_inner(&app) {
        Err(e) => e,
        Ok(_) => panic!("expected a no-active-ab refusal"),
    };
    assert!(err.contains("Pick a side first"), "{err}");
    assert!(!app.lock().unwrap().suite_active);
}

/// The tagged session was deleted out from under the tag: the command reports
/// it doesn't exist rather than queueing a suite against a missing session.
#[test]
fn run_ab_session_refuses_when_the_tagged_session_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.ab_store = crate::ab_test::AbTestStore::new(dir.path().to_path_buf());
        guard.active_ab = Some(crate::ab_test::ActiveAb {
            test_id: "2026-12-17_140512_gone".to_string(),
            arm_id: "a".to_string(),
        });
    }
    let err = match run_ab_session_inner(&app) {
        Err(e) => e,
        Ok(_) => panic!("expected a missing-session refusal"),
    };
    assert!(err.contains("doesn't exist anymore"), "{err}");
    assert!(!app.lock().unwrap().suite_active);
}

/// A suite already running: queueing another would interleave two queues. The
/// command refuses and says to finish or cancel the first.
#[test]
fn run_ab_session_refuses_while_a_suite_is_active() {
    let app = hermetic_app();
    let (_id, _dir) = seed_ab_session(&app, 3);
    // Mark the suite active directly — the gate is what's under test, not the
    // queueing path (covered by the happy-path test below).
    app.lock().unwrap().suite_active = true;
    let err = match run_ab_session_inner(&app) {
        Err(e) => e,
        Ok(_) => panic!("expected a suite-active refusal"),
    };
    assert!(err.contains("already running"), "{err}");
}

/// The happy path: with a saved session and an active tag, the command queues
/// the session's repetitions as a tracked A/B suite and marks it as such.
#[test]
fn run_ab_session_queues_the_repetitions_as_an_ab_suite() {
    let app = hermetic_app();
    app.lock().unwrap().monitor.set_attached_for_test(true);
    let (id, _dir) = seed_ab_session(&app, 3);
    let state = run_ab_session_inner(&app).unwrap();
    {
        let guard = app.lock().unwrap();
        assert!(
            guard.suite_active,
            "the suite must be active after queueing"
        );
        assert_eq!(guard.suite_total, 3, "suite_total tracks the repetitions");
        assert_eq!(
            guard.suite_kind,
            Some(crate::app::SuiteKind::AbTest(id.clone()))
        );
        // The first scene was popped and advanced (gate armed); N-1 remain.
        assert_eq!(guard.suite_queue.len(), 2);
        assert!(guard.checkpoint_confirm_pending);
    }
    // The snapshot's suite status reflects the queued total.
    assert_eq!(state.suite.total, 3);
    assert!(state.suite.active);
}

// ── Pending scene ────────────────────────────────────────────────────────
