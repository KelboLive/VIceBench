#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]

use super::*;
use crate::app::*;
use crate::settings_apply;

/// Cancelling a suite handles each relaunch phase: a WaitGameClose relaunch
/// is dropped (nothing was applied); a WaitAttach one keeps its record so
/// the settings still restore on exit, but the run start is suppressed.
#[test]
fn cancel_suite_handles_each_relaunch_phase() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vodka");
    std::fs::create_dir_all(&root).unwrap();
    let ini = dir.path().join("settings.ini");
    std::fs::write(&ini, "hdr=off\r\n").unwrap();

    // WaitGameClose: nothing applied yet — the record is dropped.
    let mut app = epoch_app();
    let scene = creator_scene(LayerId::VODKA, &[("hdr", "on")]);
    let creator = scene.creator_settings.clone().unwrap();
    app.pending_creator_run = Some(PendingCreatorRun {
        scene,
        runner: LayerId::VODKA,
        root: root.clone(),
        creator: Some(creator),
        phase: CreatorRunPhase::WaitGameClose,
        applied_ini: None,
        data_root: None,
        restore_armed: false,
        watcher_switched: false,
        cold_launch: false,
        cold_launch_settle_until: None,
        launched_at: None,
        setup_done: false,
        explained: false,
    });
    app.cancel_suite();
    assert!(app.pending_creator_run.is_none());

    // WaitAttach: the relaunch already happened — keep the record (restore
    // on exit), but suppress the run start.
    let mut app = epoch_app();
    let scene = creator_scene(LayerId::VODKA, &[("hdr", "on")]);
    let creator = scene.creator_settings.clone().unwrap();
    app.pending_creator_run = Some(PendingCreatorRun {
        scene,
        runner: LayerId::VODKA,
        root: root.clone(),
        creator: Some(creator),
        phase: CreatorRunPhase::WaitAttach,
        applied_ini: Some(ini.clone()),
        data_root: None,
        restore_armed: false,
        watcher_switched: false,
        cold_launch: false,
        cold_launch_settle_until: None,
        launched_at: None,
        setup_done: false,
        explained: false,
    });
    app.cancel_suite();
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::Running);
    assert!(pending.restore_armed);
}

/// Cancelling a WaitGameClose relaunch drops the record — nothing was
/// applied yet, so nothing needs restoring — and Start is unblocked again
/// (its guard reads `pending_creator_run`). The running game is left alone.
#[test]
fn cancel_relaunch_drops_a_wait_game_close_relaunch_and_unblocks_start() {
    crate::launch::capture_spawns_begin();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vodka");
    std::fs::create_dir_all(&root).unwrap();
    let ini = dir.path().join("settings.ini");
    std::fs::write(&ini, "hdr=off\r\n").unwrap();

    let mut app = epoch_app();
    app.config.runner = Some(LayerId::VODKA);
    app.config.set_root(LayerId::VODKA, root.clone());
    app.config.settings_ini_override = Some(ini.clone());
    let scene = creator_scene(LayerId::VODKA, &[("hdr", "on")]);
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);

    // Game running: Start arms WaitGameClose (nothing applied yet).
    app.monitor.set_attached_for_test(true);
    app.start_benchmark();
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::WaitGameClose);

    // Cancel: the record is dropped, the running game untouched.
    app.cancel_relaunch();
    assert!(app.pending_creator_run.is_none());
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Info);
    assert!(text.contains("Relaunch cancelled"), "{text}");
    assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
    assert!(!settings_apply::marker_path(&ini).exists());

    // Start works again: with the game gone, a fresh Start proceeds to the
    // relaunch (WaitAttach) instead of being refused.
    app.monitor.set_attached_for_test(false);
    app.start_benchmark();
    app.poll_creator_relaunch();
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
}

/// A WaitAttach relaunch that never attaches (a failed or abandoned
/// launch) would otherwise wedge the app. Cancelling suppresses the run
/// start and arms the restore: the next poll puts the runner's settings
/// back and clears the record, so Start works again.
#[test]
fn cancel_relaunch_escapes_a_wait_attach_relaunch_that_never_attaches() {
    crate::launch::capture_spawns_begin();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vodka");
    std::fs::create_dir_all(&root).unwrap();
    let ini = dir.path().join("settings.ini");
    std::fs::write(&ini, "hdr=off\r\nframe_rate=30\r\n").unwrap();

    let mut app = epoch_app();
    app.config.runner = Some(LayerId::VODKA);
    app.config.set_root(LayerId::VODKA, root.clone());
    app.config.settings_ini_override = Some(ini.clone());
    let scene = creator_scene(LayerId::VODKA, &[("hdr", "on"), ("frame_rate", "60")]);
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);

    // Game closed: the picture is applied and the layer relaunched — now
    // waiting on an attach that never comes.
    app.start_benchmark();
    app.poll_creator_relaunch();
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
    assert_eq!(
        std::fs::read_to_string(&ini).unwrap(),
        "hdr=on\r\nframe_rate=60\r\n"
    );

    // Cancel: the start is suppressed, the record stays for the restore.
    app.cancel_relaunch();
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::Running);
    assert!(pending.restore_armed);

    // The game never attaches: the next poll restores the runner's
    // settings and clears the record — the wedge is gone.
    app.monitor.set_attached_for_test(false);
    app.poll_creator_relaunch();
    assert!(app.pending_creator_run.is_none());
    assert_eq!(
        std::fs::read_to_string(&ini).unwrap(),
        "hdr=off\r\nframe_rate=30\r\n"
    );
    assert!(!settings_apply::marker_path(&ini).exists());
    assert!(!settings_apply::backup_path(&ini).exists());
}

/// Cancelling a WaitAttach relaunch suppresses the start even when the
/// game attaches later (a slow launch): the record waits in Running with
/// the restore armed, and the runner's settings come back on exit.
#[test]
fn cancel_relaunch_suppresses_the_start_when_a_cancelled_relaunch_still_attaches() {
    crate::launch::capture_spawns_begin();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vodka");
    std::fs::create_dir_all(&root).unwrap();
    let ini = dir.path().join("settings.ini");
    std::fs::write(&ini, "hdr=off\r\n").unwrap();

    let mut app = epoch_app();
    app.config.runner = Some(LayerId::VODKA);
    app.config.set_root(LayerId::VODKA, root.clone());
    app.config.settings_ini_override = Some(ini.clone());
    let scene = creator_scene(LayerId::VODKA, &[("hdr", "on")]);
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);

    app.start_benchmark();
    app.poll_creator_relaunch(); // game already closed: relaunches straight to WaitAttach
    app.cancel_relaunch();

    // The game attaches late: no run starts (the start is suppressed).
    app.monitor.set_attached_for_test(true);
    app.poll_creator_relaunch();
    assert!(app.active_run.is_none());
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::Running);

    // The game exits: the runner's settings come back.
    app.monitor.set_attached_for_test(false);
    app.poll_creator_relaunch();
    assert!(app.pending_creator_run.is_none());
    assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
}

/// Cancelling with no relaunch in flight is a no-op that says so.
#[test]
fn cancel_relaunch_with_no_pending_relaunch_says_so() {
    let mut app = epoch_app();
    app.cancel_relaunch();
    assert!(app.pending_creator_run.is_none());
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Warn);
    assert!(text.contains("No relaunch"), "{text}");
}

/// A creator-settings start doesn't produce a run immediately — the relaunch
/// is in flight — so a pending record means the Start is still progressing,
/// not failed, and the suite must not be cleared.
#[test]
fn fail_suite_if_start_failed_keeps_the_suite_when_a_relaunch_is_pending() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vodka");
    std::fs::create_dir_all(&root).unwrap();

    let mut app = epoch_app();
    app.suite_active = true;
    app.suite_queue = [SuiteEntry::plain("Scene B")].into();
    let scene = creator_scene(LayerId::VODKA, &[("hdr", "on")]);
    let creator = scene.creator_settings.clone().unwrap();
    app.pending_creator_run = Some(PendingCreatorRun {
        scene,
        runner: LayerId::VODKA,
        root,
        creator: Some(creator),
        phase: CreatorRunPhase::WaitGameClose,
        applied_ini: None,
        data_root: None,
        restore_armed: false,
        watcher_switched: false,
        cold_launch: false,
        cold_launch_settle_until: None,
        launched_at: None,
        setup_done: false,
        explained: false,
    });

    app.fail_suite_if_start_failed();
    assert!(app.suite_active);
    assert_eq!(app.suite_queue.len(), 1);
}

// ── A/B suite bookkeeping ("Run N×") ──────────────────────────────────

/// `queue_ab_suite` queues the session's repetitions of its pinned scene and
/// marks the suite as an A/B suite (`SuiteKind::AbTest`) so the completion
/// line is the verdict. The pinned scene carries a starting checkpoint, so
/// the first advance arms the gate instead of starting blind (the monitor is
/// never attached in a test binary) and the suite stays active.
#[test]
fn queue_ab_suite_queues_the_repetitions_and_marks_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = epoch_app();
    app.monitor.set_attached_for_test(true);
    app.ab_store = crate::ab_test::AbTestStore::new(dir.path().join("ab"));
    let scene = crate::input_macro::Macro {
        name: "Downtown Drive".to_string(),
        starting_checkpoint: "Downtown bookmark".to_string(),
        ..Default::default()
    };
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    let test = verdict_session(3);

    app.queue_ab_suite(&test);

    assert!(
        app.suite_active,
        "the suite stays active — the checkpointed first scene armed the gate"
    );
    assert_eq!(app.suite_total, 3, "suite_total tracks the repetitions");
    assert_eq!(
        app.suite_kind,
        Some(SuiteKind::AbTest(
            "2026-12-17_140512_build-compare".to_string()
        )),
        "the session id marks this as an A/B suite"
    );
    // The first scene was popped and advanced; the remaining queue holds N-1.
    assert_eq!(app.suite_queue.len(), 2);
    assert!(
        app.checkpoint_confirm_pending,
        "the checkpointed first scene arms the gate"
    );
}

/// An A/B suite's completion notifies the session's verdict, not the
/// reference-suite line. With enough runs per arm (the call needs
/// `max(repetitions, 3)`), the verdict is ready and its summary goes out as
/// an Info toast.
#[test]
fn an_ab_suite_completion_notifies_the_verdict_not_the_reference_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = epoch_app();
    app.ab_store = crate::ab_test::AbTestStore::new(dir.path().join("ab"));
    let test = verdict_session(2);
    app.ab_store.save(&test).unwrap();
    // need = max(2, 3) = 3 → give each arm 3 runs so the verdict is ready.
    let mut runs = Vec::new();
    for i in 0..3 {
        runs.push(verdict_run(&test, "a", 80.0, &format!("run-a-{i}")));
        runs.push(verdict_run(&test, "b", 80.0, &format!("run-b-{i}")));
    }
    app.publish_history(runs, 0);

    // Drive the completion branch: empty queue + active suite + A/B id.
    app.suite_active = true;
    app.suite_queue = std::collections::VecDeque::new();
    app.suite_kind = Some(SuiteKind::AbTest(test.id.clone()));
    app.advance_suite_if_active();

    assert!(!app.suite_active);
    assert_eq!(app.suite_total, 0);
    assert!(
        app.suite_kind.is_none(),
        "the A/B id is taken on completion"
    );
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Info);
    assert_ne!(
        text, "The reference scenes are done. Every run is in History.",
        "an A/B suite must not report the reference-suite line"
    );
    // Identical avg-FPS on both arms → within noise.
    assert!(text.contains("noise"), "{text}");
}

/// When the verdict isn't ready yet (an arm is short of runs), the completion
/// line warns and names the arms still missing runs, instead of pretending a
/// call exists.
#[test]
fn an_ab_suite_completion_warns_which_arms_are_short_of_runs() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = epoch_app();
    app.ab_store = crate::ab_test::AbTestStore::new(dir.path().join("ab"));
    let test = verdict_session(3);
    app.ab_store.save(&test).unwrap();
    // Only the control arm has runs; arm "b" has none → InsufficientData.
    let mut runs = Vec::new();
    for i in 0..3 {
        runs.push(verdict_run(&test, "a", 80.0, &format!("run-a-{i}")));
    }
    app.publish_history(runs, 0);

    app.suite_active = true;
    app.suite_queue = std::collections::VecDeque::new();
    app.suite_kind = Some(SuiteKind::AbTest(test.id.clone()));
    app.advance_suite_if_active();

    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Warn);
    assert!(text.contains("Still missing"), "{text}");
    // Arm "b" is short of runs and listed with its count (0 of 3).
    assert!(text.contains("Build B (0/3)"), "{text}");
}

/// Arm-aware progression: when the suite finishes with an arm still short of
/// runs and the active tag points at this session, the tag moves to the first
/// arm that needs runs — so the next "Run N×" click is already tagged with
/// the right option, and the completion line names it.
#[test]
fn an_ab_suite_completion_moves_the_tag_to_the_next_arm_short_of_runs() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = epoch_app();
    app.ab_store = crate::ab_test::AbTestStore::new(dir.path().join("ab"));
    let test = verdict_session(3);
    app.ab_store.save(&test).unwrap();
    // Tagged with arm "a"; arm "a" has its 3 runs, arm "b" has none.
    app.active_ab = Some(crate::ab_test::ActiveAb {
        test_id: test.id.clone(),
        arm_id: "a".to_string(),
    });
    let mut runs = Vec::new();
    for i in 0..3 {
        runs.push(verdict_run(&test, "a", 80.0, &format!("run-a-{i}")));
    }
    app.publish_history(runs, 0);

    app.suite_active = true;
    app.suite_queue = std::collections::VecDeque::new();
    app.suite_kind = Some(SuiteKind::AbTest(test.id.clone()));
    app.advance_suite_if_active();

    let ab = app
        .active_ab
        .as_ref()
        .expect("the tag stays on this session");
    assert_eq!(
        ab.arm_id, "b",
        "the tag moved to the arm still short of runs"
    );
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Warn);
    assert!(text.contains("Still missing"), "{text}");
    assert!(text.contains("Next is Build B"), "{text}");
}

/// The tag is left alone when it points at a different session — the
/// completion line must not re-tag runs of another session.
#[test]
fn an_ab_suite_completion_leaves_another_sessions_tag_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = epoch_app();
    app.ab_store = crate::ab_test::AbTestStore::new(dir.path().join("ab"));
    let test = verdict_session(3);
    app.ab_store.save(&test).unwrap();
    app.active_ab = Some(crate::ab_test::ActiveAb {
        test_id: "2026-12-17_140512_other-session".to_string(),
        arm_id: "a".to_string(),
    });
    let mut runs = Vec::new();
    for i in 0..3 {
        runs.push(verdict_run(&test, "a", 80.0, &format!("run-a-{i}")));
    }
    app.publish_history(runs, 0);

    app.suite_active = true;
    app.suite_queue = std::collections::VecDeque::new();
    app.suite_kind = Some(SuiteKind::AbTest(test.id.clone()));
    app.advance_suite_if_active();

    let ab = app.active_ab.as_ref().unwrap();
    assert_eq!(ab.test_id, "2026-12-17_140512_other-session");
    assert_eq!(ab.arm_id, "a", "another session's tag is untouched");
    let (text, _, _) = app.message.as_ref().unwrap();
    assert!(text.contains("Still missing"), "{text}");
    assert!(!text.contains("Next is"), "{text}");
}

/// A session deleted out from under the suite: the completion line says the
/// session is gone (the runs are saved either way), not a verdict.
#[test]
fn an_ab_suite_completion_warns_when_the_session_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = epoch_app();
    app.ab_store = crate::ab_test::AbTestStore::new(dir.path().join("ab"));
    // No session saved → load_result returns Ok(None).
    app.suite_active = true;
    app.suite_queue = std::collections::VecDeque::new();
    app.suite_kind = Some(SuiteKind::AbTest("2026-12-17_140512_gone".to_string()));
    app.advance_suite_if_active();

    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Warn);
    assert!(text.contains("was deleted"), "{text}");
    assert!(app.suite_kind.is_none());
}

/// A matrix entry carries a weather override: the advance path applies it
/// (frozen) through the checkpoint path before the run, so the pass runs under
/// its own conditions. The saved scene on disk is untouched — the override only
/// affects this one pass.
#[test]
fn a_matrix_entry_applies_its_weather_through_the_checkpoint_path() {
    let mut app = checkpointed_epoch_app();
    app.scenes[0].1.name = "Matrix Scene".to_string();
    app.queue_test(vec![], [in_weather("Matrix Scene", "am_rain")].into());

    // The single pass is popped and arms the checkpoint gate (plugin folder +
    // captured state are present, so the weather override prepares an apply).
    assert!(
        app.suite_active,
        "the gate stays armed until the pass confirms"
    );
    assert!(app.checkpoint_confirm_pending);
    let apply = app
        .pending_checkpoint_apply
        .as_ref()
        .expect("the pass stashes the apply plan");
    assert_eq!(
        apply.scene_state.weather, "am_rain",
        "the pass carries its weather"
    );
    assert!(
        apply.scene_state.weather_frozen,
        "the matrix weather is frozen so it can't drift mid-run"
    );
}

/// A matrix pass that can't apply its weather (no captured scene state) is
/// skipped with a warning, and the suite continues to the next pass rather than
/// running it unvaried and mislabeling the run.
#[test]
fn a_matrix_entry_skips_a_pass_it_cannot_apply_and_continues() {
    let mut app = epoch_app();
    app.monitor.set_attached_for_test(true);
    app.config.vicehook_plugin_dir = Some(std::path::PathBuf::from("vicehook"));
    // First scene has NO captured state → its weather can't be applied.
    app.scenes.push((
        std::path::PathBuf::new(),
        crate::input_macro::Macro {
            name: "No State".to_string(),
            ..Default::default()
        },
    ));
    // Second scene HAS a captured state → its weather applies.
    app.scenes.push((
        std::path::PathBuf::new(),
        crate::input_macro::Macro {
            name: "Has State".to_string(),
            scene_state: Some(crate::input_macro::SceneState::default()),
            ..Default::default()
        },
    ));

    app.queue_test(
        vec![],
        [
            in_weather("No State", "am_clear"),
            in_weather("Has State", "am_rain"),
        ]
        .into(),
    );

    // The first pass was skipped (warn), the second armed the checkpoint gate.
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Warn);
    assert!(text.contains("Skipped"), "{text}");
    assert!(text.contains("No State"), "{text}");
    // The second pass is the one stashed, with its own weather.
    let apply = app
        .pending_checkpoint_apply
        .as_ref()
        .expect("the applicable pass stashes the apply plan");
    assert_eq!(apply.scene_state.weather, "am_rain");
    assert!(
        app.suite_active,
        "the gate stays armed for the applicable pass"
    );
}

/// Cancelling an A/B suite clears its bookkeeping (total + session id) so a
/// later reference suite doesn't inherit the verdict branch.
#[test]
fn cancel_suite_clears_the_ab_suite_bookkeeping() {
    let mut app = epoch_app();
    app.suite_active = true;
    app.suite_total = 3;
    app.suite_kind = Some(SuiteKind::AbTest(
        "2026-12-17_140512_build-compare".to_string(),
    ));
    app.suite_queue = [SuiteEntry::plain("Scene")].into();

    app.cancel_suite();

    assert!(!app.suite_active);
    assert_eq!(app.suite_total, 0);
    assert!(app.suite_kind.is_none());
    assert!(app.suite_queue.is_empty());
}

/// A suite whose Start failed is cleared along with its A/B bookkeeping — no
/// verdict is notified for a suite that never ran.
#[test]
fn fail_suite_if_start_failed_clears_the_ab_suite_bookkeeping() {
    let mut app = epoch_app();
    app.suite_active = true;
    app.suite_total = 3;
    app.suite_kind = Some(SuiteKind::AbTest(
        "2026-12-17_140512_build-compare".to_string(),
    ));
    app.suite_queue = [SuiteEntry::plain("Scene")].into();
    // No active_run, no pending_creator_run → the start "failed".

    app.fail_suite_if_start_failed();

    assert!(!app.suite_active);
    assert_eq!(app.suite_total, 0);
    assert!(app.suite_kind.is_none());
    assert!(app.suite_queue.is_empty());
}

/// Cancelling a matrix suite clears the matrix marker too, so a later suite
/// isn't mislabeled as a matrix (and reports the wrong completion line).
#[test]
fn cancel_suite_clears_the_matrix_marker() {
    let mut app = epoch_app();
    app.suite_active = true;
    app.suite_total = 4;
    app.suite_kind = Some(SuiteKind::Test(vec!["t".to_string()]));
    app.suite_queue = [in_weather("Scene", "am_rain")].into();

    app.cancel_suite();

    assert!(!app.suite_active);
    assert!(
        app.suite_kind.is_none(),
        "the matrix marker is cleared on cancel"
    );
    assert!(app.suite_queue.is_empty());
}

/// A matrix suite whose Start failed is cleared along with its matrix marker —
/// no matrix completion line is notified for a suite that never ran.
#[test]
fn fail_suite_if_start_failed_clears_the_matrix_marker() {
    let mut app = epoch_app();
    app.suite_active = true;
    app.suite_total = 4;
    app.suite_kind = Some(SuiteKind::Test(vec!["t".to_string()]));
    app.suite_queue = [in_weather("Scene", "am_rain")].into();
    // No active_run, no pending_creator_run → the start "failed".

    app.fail_suite_if_start_failed();

    assert!(!app.suite_active);
    assert!(
        app.suite_kind.is_none(),
        "the matrix marker is cleared on a failed start"
    );
    assert!(app.suite_queue.is_empty());
}

/// Cancelling a custom run queue clears the custom marker too, so a later
/// suite isn't mislabeled as a run queue (and reports the wrong completion
/// line).
#[test]
fn cancel_suite_clears_the_custom_marker() {
    let mut app = epoch_app();
    app.suite_active = true;
    app.suite_total = 3;
    app.suite_kind = Some(SuiteKind::Custom);
    app.suite_queue = [SuiteEntry::plain("Scene")].into();

    app.cancel_suite();

    assert!(!app.suite_active);
    assert!(
        app.suite_kind.is_none(),
        "the custom marker is cleared on cancel"
    );
    assert!(app.suite_queue.is_empty());
}

/// A custom run queue whose Start failed is cleared along with its custom
/// marker — no run-queue completion line is notified for a suite that never
/// ran.
#[test]
fn fail_suite_if_start_failed_clears_the_custom_marker() {
    let mut app = epoch_app();
    app.suite_active = true;
    app.suite_total = 3;
    app.suite_kind = Some(SuiteKind::Custom);
    app.suite_queue = [SuiteEntry::plain("Scene")].into();
    // No active_run, no pending_creator_run → the start "failed".

    app.fail_suite_if_start_failed();

    assert!(!app.suite_active);
    assert!(
        app.suite_kind.is_none(),
        "the custom marker is cleared on a failed start"
    );
    assert!(app.suite_queue.is_empty());
}

/// A custom run queue ends with its own completion line — not the
/// reference-suite line — and clears the custom marker so a later suite isn't
/// mislabeled.
#[test]
fn a_custom_suite_completion_notifies_the_run_queue_line() {
    let mut app = epoch_app();
    // Drive the completion branch: empty queue + active suite + custom marker.
    app.suite_active = true;
    app.suite_queue = std::collections::VecDeque::new();
    app.suite_kind = Some(SuiteKind::Custom);
    app.advance_suite_if_active();

    assert!(!app.suite_active);
    assert_eq!(app.suite_total, 0);
    assert!(
        app.suite_kind.is_none(),
        "the custom marker is taken on completion"
    );
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Info);
    assert!(text.contains("All done"), "{text}");
}

/// Queues an ordered list of (scene, repetitions) pairs: each scene repeats
/// back to back, in the order given, before the next scene's reps begin.
#[test]
fn queue_custom_suite_builds_the_queue_in_order_with_repetitions() {
    let mut app = epoch_app();
    app.monitor.set_attached_for_test(true);
    app.scenes = vec![
        (
            std::path::PathBuf::new(),
            crate::input_macro::Macro {
                name: "Scene A".to_string(),
                ..Default::default()
            },
        ),
        (
            std::path::PathBuf::new(),
            crate::input_macro::Macro {
                name: "Scene B".to_string(),
                ..Default::default()
            },
        ),
    ];
    // No monitor attached and no checkpoints on either scene, so the first
    // entry's start fails and `fail_suite_if_start_failed` clears the queue —
    // exercise the queue SHAPE via the gated state right before that happens
    // isn't observable here, so assert through a scene carrying a checkpoint
    // instead (mirrors `custom_queue_app` in `lifecycle_tests`).
    app.scenes[0].1.starting_checkpoint = "A bookmark".to_string();
    app.scenes[1].1.starting_checkpoint = "B bookmark".to_string();

    app.queue_custom_suite(vec![("Scene A".to_string(), 2), ("Scene B".to_string(), 1)]);

    assert!(app.suite_active);
    assert_eq!(app.suite_kind, Some(SuiteKind::Custom));
    assert_eq!(app.suite_total, 3, "2 reps of A + 1 rep of B = 3 runs");
    // The first entry (rep 1 of Scene A) is popped and advanced, arming the
    // checkpoint gate; the remaining queue holds rep 2 of A, then B.
    assert_eq!(app.suite_queue.len(), 2);
    assert_eq!(app.suite_queue[0].scene_name, "Scene A");
    assert_eq!(app.suite_queue[1].scene_name, "Scene B");
    assert!(app.checkpoint_confirm_pending);
}

/// A test that's over says where its result is, or that it's short of runs.
#[test]
fn a_test_that_is_over_says_whether_it_has_all_its_runs() {
    let mut app = epoch_app();
    let mut test = verdict_session(2);
    for arm in &mut test.arms {
        arm.value = Some(arm.label.clone());
    }
    app.ab_tests = vec![test.clone()];
    let over = |app: &mut App| {
        app.suite_active = true;
        app.suite_kind = Some(SuiteKind::Test(vec![test.id.clone()]));
        app.advance_suite_if_active();
        assert!(!app.suite_active && app.suite_kind.is_none());
        app.message.as_ref().unwrap().0.clone()
    };
    let text = over(&mut app);
    assert!(text.contains("4 runs are missing"), "{text}");
    app.ab_tests.clear();
    let text = over(&mut app);
    assert!(text.contains("under Tests"), "{text}");
}

/// A pass knows which side of which test it's for, whatever is being compared by
/// hand. What was, stops.
#[test]
fn a_run_of_a_test_counts_for_its_own_side() {
    let mut app = epoch_app();
    app.monitor.set_attached_for_test(true);
    app.scenes = vec![(
        std::path::PathBuf::new(),
        crate::input_macro::Macro {
            name: "Scene".to_string(),
            ..Default::default()
        },
    )];
    app.active_ab = Some(ActiveAb {
        test_id: "by-hand".to_string(),
        arm_id: "a".to_string(),
    });
    let side = ActiveAb {
        test_id: "t".to_string(),
        arm_id: "side-2".to_string(),
    };
    let mut entry = SuiteEntry::plain("Scene");
    entry.counts_for = Some(side.clone());
    app.queue_test(vec!["t".to_string()], [entry].into());
    assert_eq!(app.active_ab, None);
    assert_eq!(app.active_run.as_ref().unwrap().counts_for, Some(side));
    assert_eq!(app.pending_counts_for, None);
}

/// The layers read settings.ini when they start and not again. So every pass
/// of a sweep gets its own launch with its value, and the person's settings
/// come back in between and after.
#[test]
fn every_pass_of_a_sweep_starts_the_game_with_its_value() {
    force_vendored_registry();
    crate::launch::capture_spawns_begin();
    let dir = tempfile::tempdir().unwrap();
    let ini = dir.path().join("settings.ini");
    let mine = "display_mode=borderless\r\nhdr=off\r\n";
    std::fs::write(&ini, mine).unwrap();
    let mut app = epoch_app();
    app.config.runner = Some(LayerId::VODKA);
    app.config
        .set_root(LayerId::VODKA, dir.path().to_path_buf());
    app.config.settings_ini_override = Some(ini.clone());
    app.config.cold_launch_settle_s = 0.0;
    app.settings_path = Some(ini.clone());
    app.scenes = vec![(
        std::path::PathBuf::new(),
        crate::input_macro::Macro {
            name: "Sweep Scene".to_string(),
            ..Default::default()
        },
    )];

    // The second value is the person's own. It gets a fresh launch all the
    // same, or the two wouldn't compare.
    app.queue_test(
        vec![],
        [with_mode("windowed"), with_mode("borderless")].into(),
    );
    assert_eq!(app.suite_total, 2, "one pass per swept value");
    assert_eq!(app.suite_queue.len(), 1);

    for value in ["windowed", "borderless"] {
        app.poll_creator_relaunch(); // launches it
        let file = std::fs::read_to_string(&ini).unwrap();
        assert!(file.contains(&format!("display_mode={value}")), "{file}");
        assert!(file.contains("hdr=off"), "the rest stays: {file}");
        assert!(app.settings_borrowed());

        app.monitor.set_attached_for_test(true);
        app.poll_creator_relaunch();
        let run = app.active_run.as_ref().expect("the pass runs");
        assert_eq!(
            run.effective_settings.as_ref().unwrap().values["display_mode"],
            value
        );
        assert!(!run.ran_with_creator_settings, "it isn't the scene's");

        app.stop_benchmark(false);
        assert_eq!(app.suite_waiting, value == "windowed");
        app.monitor.set_attached_for_test(false);
        app.poll_creator_relaunch(); // puts the settings back
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), mine);
    }
    assert!(!app.suite_active);
    assert!(app.sweep_pass.is_none());
    assert_eq!(crate::launch::capture_spawns_take().len(), 2);
}

/// Without a folder to launch from, a sweep says what's missing.
#[test]
fn a_sweep_that_cant_launch_the_game_says_so() {
    let mut app = epoch_app();
    app.monitor.set_attached_for_test(true);
    app.config.runner = Some(LayerId::VODKA);
    app.scenes = vec![(
        std::path::PathBuf::new(),
        crate::input_macro::Macro {
            name: "Sweep Scene".to_string(),
            ..Default::default()
        },
    )];
    app.queue_test(vec![], [with_mode("windowed")].into());
    assert!(!app.suite_active);
    assert!(app.active_run.is_none());
    let (text, _, _) = app.message.as_ref().unwrap();
    assert!(text.contains("folder in App settings"), "{text}");
}

/// Settings saved with the game open aren't the ones it's running on, so they
/// can't go into the record as if they were.
#[test]
fn settings_saved_with_the_game_open_arent_recorded_for_it() {
    let mut app = epoch_app();
    app.monitor.set_attached_for_test(true);
    app.config.runner = Some(LayerId::VODKA);
    app.settings_saved_in_game = true;
    app.start_benchmark();
    assert!(
        app.active_run
            .as_ref()
            .unwrap()
            .effective_settings
            .is_none()
    );
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Warn);
    assert!(text.contains("Restart it"), "{text}");
}

// ── Shared wire-shape vectors ─────────────────────────────────────────
