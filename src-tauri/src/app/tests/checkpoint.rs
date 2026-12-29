#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]

use super::*;
use crate::app::*;
use crate::settings_apply;

/// The happy path: with the epoch current, the outcome of the unlocked
/// plugin round-trip is recorded for the confirm row — and a verified
/// landing arms the settle window (auto-confirm) instead of waiting on a
/// manual click.
#[test]
fn checkpoint_finish_records_the_result_while_the_epoch_is_current() {
    let mut app = checkpointed_epoch_app();
    let apply = app.checkpoint_prepare().unwrap();
    assert!(app.checkpoint_confirm_pending);
    app.checkpoint_finish(apply.epoch, Ok(()));
    assert!(matches!(app.scene_state_auto_apply_result, Some(Ok(()))));
    // Auto-confirm: the gate stays armed but a settle window is pending,
    // which the telemetry thread will expire into a start.
    assert!(app.checkpoint_confirm_pending);
    assert!(app.checkpoint_settle_until.is_some());
}

/// The onboarding checklist reads in the order the user meets the steps: the
/// game's folder first, because the plugins go into it. The layer's name depends
/// on the environment (autodetect), so only what's around it is asserted.
#[test]
fn onboarding_steps_read_in_encounter_order() {
    let app = epoch_app();
    let steps = app.onboarding_steps();
    let labels: Vec<&str> = steps.iter().map(|s| s.label.as_str()).collect();
    assert_eq!(labels.len(), 4);
    assert!(
        labels[0].starts_with("Find your ") && labels[0].ends_with(" folder"),
        "the folder comes first, got {:?}",
        labels[0]
    );
    assert_eq!(labels[1], "Install both companion plugins");
    assert_eq!(labels[2], "Record or install the first scene");
    assert_eq!(labels[3], "Run the first benchmark");
}

/// A failed apply leaves the MANUAL gate armed (no settle window), so the
/// person can set the scene up by hand and confirm — the auto-start path
/// only fires when the landing actually verified.
#[test]
fn checkpoint_finish_leaves_the_manual_gate_when_the_apply_failed() {
    let mut app = checkpointed_epoch_app();
    let apply = app.checkpoint_prepare().unwrap();
    app.checkpoint_finish(apply.epoch, Err("plugin unreachable".into()));
    assert!(matches!(app.scene_state_auto_apply_result, Some(Err(_))));
    assert!(app.checkpoint_confirm_pending);
    assert!(app.checkpoint_settle_until.is_none());
    assert!(!app.checkpoint_settle_due());
}

/// The question left over from the scene before would otherwise stay up during
/// the run, and start another one when it's answered.
#[test]
fn starting_a_scene_that_needs_no_setup_drops_the_last_ones_question() {
    let mut app = checkpointed_epoch_app();
    let apply = app.checkpoint_prepare().unwrap();
    app.checkpoint_finish(apply.epoch, Err("plugin unreachable".into()));
    assert!(app.checkpoint_confirm_pending);
    app.selected_scene = None;
    assert!(app.begin_start(None).is_none());
    assert!(!app.checkpoint_confirm_pending);
}

/// With the global auto-confirm toggle on, a failed apply no longer waits
/// on the manual gate: the settle window runs and the telemetry thread
/// starts the run on its own once it expires (the person opted into
/// skipping the gate).
#[test]
fn checkpoint_finish_arms_settle_on_a_failed_apply_when_auto_confirm_is_on() {
    let mut app = checkpointed_epoch_app();
    app.config.auto_confirm_checkpoint = true;
    let apply = app.checkpoint_prepare().unwrap();
    app.checkpoint_finish(apply.epoch, Err("plugin unreachable".into()));
    assert!(matches!(app.scene_state_auto_apply_result, Some(Err(_))));
    assert!(app.checkpoint_confirm_pending);
    assert!(app.checkpoint_settle_until.is_some());
}

/// The toggle also converges both nothing-to-attempt prepare paths onto
/// the settle window: no captured scene state at all, and a captured state
/// with no plugin folder configured to act on it. Either way the gate stays
/// armed and the telemetry thread starts the run on its own.
#[test]
fn checkpoint_prepare_arms_settle_on_the_nothing_to_attempt_paths_when_auto_confirm_is_on() {
    // No captured scene state at all.
    let mut app = epoch_app();
    app.config.auto_confirm_checkpoint = true;
    let scene = crate::input_macro::Macro {
        starting_checkpoint: "Downtown".to_string(),
        ..Default::default()
    };
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);
    assert!(app.checkpoint_prepare().is_none());
    assert!(app.checkpoint_confirm_pending);
    assert!(app.checkpoint_settle_until.is_some());

    // A captured state but no plugin folder configured to act on it.
    let mut app = checkpointed_epoch_app();
    app.config.auto_confirm_checkpoint = true;
    app.config.vicehook_plugin_dir = None;
    assert!(app.checkpoint_prepare().is_none());
    assert!(app.checkpoint_confirm_pending);
    assert!(app.checkpoint_settle_until.is_some());
}

/// `checkpoint_prepare` resolves a name-authored weapon into the scene
/// state's `weapon_hash` so the bare-plugin scene-state step gives it
/// unchanged — no separate weapon step, no plugin-wire change.
#[test]
fn checkpoint_prepare_resolves_an_authored_weapon_name_into_the_scene_state() {
    let mut app = checkpointed_epoch_app();
    let expected = crate::weapon_catalog::resolve("Duke 1922").unwrap();
    app.scenes[0]
        .1
        .scene_state
        .get_or_insert_with(Default::default)
        .weapon_name = Some("Duke 1922".to_string());
    let apply = app.checkpoint_prepare().unwrap();
    assert_eq!(
        apply.scene_state.weapon_hash,
        Some(expected),
        "the name resolves into the scene state's weapon_hash"
    );
    assert!(apply.weapon_unavailable.is_none());
}

/// An unresolvable weapon name is carried as a reason (not silently
/// skipped), and the scene state's `weapon_hash` stays `None` so nothing is
/// given.
#[test]
fn checkpoint_prepare_reports_an_unresolvable_weapon_name() {
    let mut app = checkpointed_epoch_app();
    app.scenes[0]
        .1
        .scene_state
        .get_or_insert_with(Default::default)
        .weapon_name = Some("not_a_real_weapon_xyz".to_string());
    let apply = app.checkpoint_prepare().unwrap();
    assert!(apply.scene_state.weapon_hash.is_none());
    assert!(
        apply.weapon_unavailable.is_some(),
        "an unresolvable weapon name must be reported, not silently skipped"
    );
}

/// The stale-result close: `cancel_checkpoint` bumps the epoch while the
/// round-trip is in flight, so the attempt landing afterwards carries an
/// epoch that no longer matches and its result is dropped — nothing is
/// recorded for a checkpoint the user backed out of.
#[test]
fn checkpoint_finish_drops_a_result_whose_epoch_a_cancel_moved_past() {
    let mut app = checkpointed_epoch_app();
    let apply = app.checkpoint_prepare().unwrap();
    // Exactly what `cancel_checkpoint` does to the epoch (its other jobs —
    // dropping the pending plan, clearing the gate — don't touch the counter).
    app.checkpoint_gen += 1;
    app.checkpoint_finish(apply.epoch, Ok(()));
    assert!(app.scene_state_auto_apply_result.is_none());
}

/// A double Start (the gate only refuses active runs/replays, and a
/// checkpointed start is neither until confirmed): each prepare carries
/// its own epoch, so even when the two unlocked round-trips complete OUT
/// OF ORDER the superseded attempt's result is dropped — the recorded
/// outcome is the latest attempt's, never the stale one's.
#[test]
fn a_double_start_re_stamps_so_only_the_latest_epoch_can_record() {
    let mut app = checkpointed_epoch_app();
    let apply1 = app.checkpoint_prepare().unwrap();
    let apply2 = app.checkpoint_prepare().unwrap();
    assert_eq!(app.checkpoint_gen, apply2.epoch);
    assert_ne!(apply1.epoch, apply2.epoch);
    // Out-of-order completion: the LATEST attempt lands first...
    app.checkpoint_finish(apply2.epoch, Ok(()));
    assert!(matches!(app.scene_state_auto_apply_result, Some(Ok(()))));
    // ...then the SUPERSEDED one lands second — its stale result is dropped.
    app.checkpoint_finish(apply1.epoch, Err("stale".into()));
    assert!(matches!(app.scene_state_auto_apply_result, Some(Ok(()))));
}

/// The in-flight marker is cleared by `checkpoint_finish` even when the
/// result is stale and dropped: the unlocked round-trip is over, so the
/// Confirm gate may proceed again rather than staying wedged shut.
#[test]
fn checkpoint_finish_clears_the_in_flight_marker_even_on_a_stale_epoch() {
    let mut app = checkpointed_epoch_app();
    let apply = app.checkpoint_prepare().unwrap();
    app.checkpoint_apply_in_flight = true;
    // A cancel moved the epoch past this attempt, so its result is stale.
    app.checkpoint_gen += 1;
    app.checkpoint_finish(apply.epoch, Ok(()));
    assert!(!app.checkpoint_apply_in_flight);
    assert!(app.scene_state_auto_apply_result.is_none());
}

/// The settle window's expiry is what the telemetry thread polls: due once
/// the deadline is past AND the gate is still armed, not before, and never
/// once a confirm/cancel has disarmed the gate.
#[test]
fn checkpoint_settle_due_tracks_the_window_and_the_gate() {
    let mut app = checkpointed_epoch_app();
    let apply = app.checkpoint_prepare().unwrap();
    // No settle armed yet (prepare doesn't set one) — not due.
    assert!(!app.checkpoint_settle_due());

    // A verified landing arms a future window — not due yet.
    app.checkpoint_finish(apply.epoch, Ok(()));
    assert!(app.checkpoint_settle_until.is_some());
    assert!(!app.checkpoint_settle_due());

    // Push the deadline into the past — now due while the gate is armed.
    app.checkpoint_settle_until = Some(Instant::now() - Duration::from_secs(1));
    assert!(app.checkpoint_settle_due());

    // A confirm/cancel disarms the gate — no longer due even past-deadline.
    app.checkpoint_confirm_pending = false;
    assert!(!app.checkpoint_settle_due());
}

/// The auto-confirm start clears the gate and the settle window (so the
/// telemetry thread can't fire it twice) before handing off to
/// `start_benchmark`. In the test binary the monitor isn't attached, so no
/// run is created — but the state transition is what's under test.
#[test]
fn settle_complete_start_clears_the_gate_and_the_settle_window() {
    let mut app = checkpointed_epoch_app();
    let apply = app.checkpoint_prepare().unwrap();
    app.checkpoint_finish(apply.epoch, Ok(()));
    assert!(app.checkpoint_settle_until.is_some());

    app.settle_complete_start();
    assert!(!app.checkpoint_confirm_pending);
    assert!(app.checkpoint_settle_until.is_none());
    assert!(!app.checkpoint_settle_due());
}

/// The OTHER half of the location-promotion rule (see
/// `crate::location_confirmations`'s module docs): a landed-verified apply
/// that goes through the auto-confirm settle path — never the manual
/// `commands::confirm_checkpoint` gate — must NOT promote the scene's
/// catalog location, however many times it succeeds. Only
/// `commands::confirm_checkpoint_inner` calls `promote_selected_scene_location`
/// (see its own tests in `commands::tests`); this pins that
/// `settle_complete_start` genuinely never does.
#[test]
fn settle_complete_start_never_promotes_a_catalog_location() {
    let mut app = checkpointed_epoch_app();
    app.scenes[0].1.scene_state = Some(crate::input_macro::SceneState {
        location_catalog_id: Some("gtadb:L1".to_string()),
        ..Default::default()
    });
    let apply = app.checkpoint_prepare().unwrap();
    app.checkpoint_finish(apply.epoch, Ok(()));

    app.settle_complete_start();

    assert!(
        !app.location_confirmations.is_confirmed("gtadb:L1"),
        "auto-confirm must never promote a catalog location on its own"
    );
}

/// A stale tick (gate already confirmed/cancelled) must not start anything:
/// `settle_complete_start` is a no-op and leaves the settle deadline alone.
#[test]
fn settle_complete_start_is_a_noop_when_the_gate_isnt_armed() {
    let mut app = checkpointed_epoch_app();
    app.checkpoint_confirm_pending = false;
    app.checkpoint_settle_until = Some(Instant::now() - Duration::from_secs(1));
    app.settle_complete_start();
    // Gate stays disarmed and the deadline is untouched (no double-start).
    assert!(!app.checkpoint_confirm_pending);
    assert!(app.checkpoint_settle_until.is_some());
}

// ── Creator-settings relaunch lifecycle ───────────────────────────────

/// With no scene picked, Start measures whatever the person does. Two of those
/// are never the same scene to a comparison.
#[test]
fn start_without_a_scene_is_a_free_drive() {
    let run = || {
        let mut app = epoch_app();
        app.monitor.set_attached_for_test(true);
        assert!(app.begin_start(None).is_none(), "nothing to set up");
        app.active_run.take().expect("a run")
    };
    let (first, second) = (run(), run());
    assert_eq!(first.scene_name, "Free Drive");
    assert!(!first.ends_with_scene);
    assert_ne!(first.scene_macro_hash, second.scene_macro_hash);
    assert_ne!(first.scene_fingerprint, second.scene_fingerprint);
}

/// The game's own menu writes the same file. What it changed shows up here,
/// and a save doesn't undo it. Neither does it lose an edit not saved yet.
#[test]
fn changes_made_in_the_game_are_followed_and_kept() {
    force_vendored_registry();
    let dir = tempfile::tempdir().unwrap();
    let ini = dir.path().join("settings.ini");
    std::fs::write(&ini, "hdr=on\r\ndisplay_mode=windowed\r\n").unwrap();
    let mut app = epoch_app();
    app.config.runner = Some(LayerId::VODKA);
    app.settings_path = Some(ini.clone());
    app.follow_settings_file(true);
    assert_eq!(app.settings_pending["display_mode"], "windowed");

    app.settings_pending.insert("hdr".into(), "off".into()); // being edited
    std::fs::write(&ini, "hdr=on\r\ndisplay_mode=borderless\r\n").unwrap();
    app.settings_seen = None; // file times can be too coarse for a test
    app.settings_changed = false;
    app.follow_settings_file(true);
    assert!(app.settings_changed);
    assert_eq!(app.settings_values["display_mode"], "borderless");
    assert_eq!(app.settings_pending["display_mode"], "borderless");
    assert_eq!(app.settings_pending["hdr"], "off");
}
