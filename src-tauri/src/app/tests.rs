//! Single-threaded unit tests for the app state machine.
//!
//! Each transition is pinned in isolation: the checkpoint gate
//! (prepare / confirm / finish / settle), the creator-settings relaunch
//! lifecycle, A/B suite bookkeeping, and the shared wire-shape vectors
//! frozen in `frontend/src/test-vectors/appstate-vectors.json`. The
//! multithreaded races over the same transitions live in the sibling
//! `lifecycle_tests`.

#![allow(clippy::unwrap_used)]
use super::*;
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

/// A scene carrying the creator's captured picture for `runner`.
fn creator_scene(runner: LayerId, values: &[(&str, &str)]) -> crate::input_macro::Macro {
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
fn force_vendored_registry() {
    crate::registry_update::set_overrides(crate::registry_update::OverrideStore::new());
}

/// The full VODKA lifecycle with the game already closed: apply + relaunch
/// right away, the run starts on attach carrying the creator's picture, and
/// the runner's settings.ini comes back the moment the game exits.
#[test]
fn creator_run_carries_the_full_relaunch_lifecycle() {
    force_vendored_registry();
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
    // The game is closed at Start, so the relaunch arms a cold launch and
    // holds the run behind the cold-launch settle window; zero it so this
    // test keeps exercising the relaunch lifecycle itself (the window has
    // its own tests — see `a_zero_cold_launch_settle_starts_right_away`).
    app.config.cold_launch_settle_s = 0.0;
    let scene = creator_scene(LayerId::VODKA, &[("hdr", "on"), ("frame_rate", "60")]);
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);

    // Game closed: Start arms WaitGameClose (cheap, no I/O); the very next
    // relaunch tick sees it already closed and applies the creator's
    // picture + relaunches the layer.
    app.start_benchmark();
    app.poll_creator_relaunch();
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
    assert_eq!(pending.applied_ini.as_deref(), Some(ini.as_path()));
    assert!(!pending.restore_armed);
    // The runner's file carries the creator's picture for the run, with the
    // backup and marker in flight beside it.
    assert_eq!(
        std::fs::read_to_string(&ini).unwrap(),
        "hdr=on\r\nframe_rate=60\r\n"
    );
    assert!(settings_apply::marker_path(&ini).exists());
    assert!(settings_apply::backup_path(&ini).exists());
    // The layer was relaunched with its own launcher (captured, not spawned).
    let spawns = crate::launch::capture_spawns_take();
    assert_eq!(spawns.len(), 1);
    assert_eq!(spawns[0].program, root.join("vodka-launcher.exe"));
    assert_eq!(spawns[0].args, ["--play"]);

    // The relaunched game attaches: the run starts with the creator's picture.
    app.monitor.set_attached_for_test(true);
    app.poll_creator_relaunch();
    let run = app.active_run.as_ref().unwrap();
    assert!(run.ran_with_creator_settings);
    let eff = run.effective_settings.as_ref().unwrap();
    assert_eq!(eff.values["hdr"], "on");
    assert_eq!(eff.values["frame_rate"], "60");
    assert_eq!(
        eff.settings_ini_path.as_deref(),
        Some(ini.to_str().unwrap())
    );
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::Running);
    assert!(pending.restore_armed);

    // The game exits: the runner's settings come back, marker and backup gone.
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

/// larp-more-better runs from a throwaway `-DataRoot` copy: the copy carries
/// the creator's picture and the runner's saves, the install is untouched,
/// and the copy is removed when the game exits.
#[test]
fn creator_run_launches_larp_more_better_from_a_dataroot_copy() {
    force_vendored_registry();
    crate::launch::capture_spawns_begin();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lmb");
    let title = root.join("data").join("abcd1234");
    std::fs::create_dir_all(title.join("saves")).unwrap();
    std::fs::write(title.join("settings.ini"), "frame_rate=30\r\n").unwrap();
    std::fs::write(title.join("saves").join("slot1.bin"), "save").unwrap();

    let mut app = epoch_app();
    app.config.runner = Some(LayerId::LARP_MORE_BETTER);
    app.config.set_root(LayerId::LARP_MORE_BETTER, root.clone());
    // The game is closed at Start, so the relaunch arms a cold launch and
    // holds the run behind the cold-launch settle window; zero it so this
    // test keeps exercising the data-root copy itself (the window has its
    // own tests — see `a_zero_cold_launch_settle_starts_right_away`).
    app.config.cold_launch_settle_s = 0.0;
    let scene = creator_scene(LayerId::LARP_MORE_BETTER, &[("frame_rate", "60")]);
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);

    app.start_benchmark();
    app.poll_creator_relaunch();
    let dest = app
        .pending_creator_run
        .as_ref()
        .unwrap()
        .data_root
        .clone()
        .unwrap();
    // The throwaway copy lives under the system temp dir: remove it even if
    // an assertion below fails, so a red test never leaves litter behind.
    struct CopyGuard(std::path::PathBuf);
    impl Drop for CopyGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _guard = CopyGuard(dest.clone());

    // The copy carries the creator's picture and the runner's saves...
    assert_eq!(
        std::fs::read_to_string(dest.join("data").join("abcd1234").join("settings.ini")).unwrap(),
        "frame_rate=60\r\n"
    );
    assert_eq!(
        std::fs::read_to_string(
            dest.join("data")
                .join("abcd1234")
                .join("saves")
                .join("slot1.bin")
        )
        .unwrap(),
        "save"
    );
    // ...while the install is untouched.
    assert_eq!(
        std::fs::read_to_string(title.join("settings.ini")).unwrap(),
        "frame_rate=30\r\n"
    );

    // The launch carries -DataRoot pointing at the copy.
    let spawns = crate::launch::capture_spawns_take();
    assert_eq!(spawns.len(), 1);
    assert_eq!(
        spawns[0].program,
        std::path::PathBuf::from("powershell.exe")
    );
    assert!(spawns[0].args.contains(&"-DataRoot".to_string()));
    assert!(spawns[0].args.contains(&dest.display().to_string()));

    // The run starts on attach; the copy is removed when the game exits.
    app.monitor.set_attached_for_test(true);
    app.poll_creator_relaunch();
    assert!(app.active_run.as_ref().unwrap().ran_with_creator_settings);
    assert!(dest.exists());
    app.monitor.set_attached_for_test(false);
    app.poll_creator_relaunch();
    assert!(app.pending_creator_run.is_none());
    assert!(!dest.exists());
}

/// Regression for the relaunch-lock audit's Critical finding: the
/// data-root copy (`settings_apply::prepare_data_root_copy` → `copy_tree`)
/// used to run synchronously while the global `Mutex<App>` was held —
/// driven straight out of `start_benchmark` when the game was already
/// closed, or out of the telemetry thread's own lock acquisition every
/// ~50 ms otherwise. This pins that the lock is free for the whole
/// UNLOCKED window between `take_relaunch_transition` and
/// `commit_relaunch_outcome` — the exact split the telemetry thread (see
/// `crate::telemetry`) now uses — by polling the lock from a second
/// thread WHILE a large data-root copy runs.
///
/// Mirrors `commands::tests::save_settings_releases_the_lock_during_the_ini_write`
/// / `..._delete_run_releases_the_lock_during_the_history_rescan` /
/// `..._capture_vehicle_releases_the_lock_during_the_file_read`: a wide
/// copy source (here, enough saved-game files to make the recursive copy
/// take a perceptible moment) widens the unlocked window so the poller
/// reliably observes the lock free mid-copy, even under the ~300-test
/// parallel suite's scheduling noise.
///
/// Before the fix the lock is held for the entire copy, so the poller can
/// never acquire it and the count stays 0; the assertion fails. After the
/// fix the lock is free during the copy, so the poller observes it and
/// the count is >= 1.
#[test]
fn relaunch_releases_the_lock_during_the_data_root_copy() {
    use std::sync::Barrier;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    force_vendored_registry();
    crate::launch::capture_spawns_begin();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("lmb");
    let title = root.join("data").join("abcd1234");
    std::fs::create_dir_all(&title).unwrap();
    // Enough saved-game files to widen the unlocked copy window — the
    // margin `save_settings_releases_the_lock_during_the_ini_write` uses
    // the same way, just with files instead of one big one (`copy_tree`
    // copies file-by-file).
    let filler = vec![0u8; 256 * 1024];
    for i in 0..80 {
        std::fs::write(title.join(format!("save{i}.bin")), &filler).unwrap();
    }

    let mut app = epoch_app();
    app.config.runner = Some(LayerId::LARP_MORE_BETTER);
    app.config.set_root(LayerId::LARP_MORE_BETTER, root.clone());
    let scene = creator_scene(LayerId::LARP_MORE_BETTER, &[("frame_rate", "60")]);
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);
    // Arms WaitGameClose — cheap, no I/O (the game isn't attached, so the
    // very next relaunch tick proceeds straight to the copy).
    app.start_benchmark();
    let app = Arc::new(Mutex::new(app));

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
            if app2.try_lock().is_ok() {
                count2.fetch_add(1, Ordering::SeqCst);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });

    barrier.wait();
    // The exact three-step split the telemetry thread uses: locked
    // extract, UNLOCKED apply (the poller should observe the lock free
    // somewhere in here), locked commit.
    let transition = {
        let mut guard = app.lock().unwrap();
        guard.take_relaunch_transition()
    }
    .expect("the game is already closed: a relaunch transition is due");
    let outcome = relaunch::apply_relaunch_transition(transition);
    {
        let mut guard = app.lock().unwrap();
        guard.commit_relaunch_outcome(outcome);
    }

    stop.store(true, Ordering::SeqCst);
    poller.join().unwrap();

    assert!(
        count.load(Ordering::SeqCst) >= 1,
        "the lock was never observed free during the data-root copy — it is \
         still held across the whole relaunch (the pre-fix behavior this \
         regression pins)"
    );
    let guard = app.lock().unwrap();
    let pending = guard.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
    let dest = pending.data_root.clone();
    assert!(dest.as_ref().is_some_and(|d| d.exists()));
    drop(guard);
    // The throwaway copy lives under the system temp dir: remove it so a
    // red test never leaves litter behind.
    if let Some(dest) = dest {
        let _ = std::fs::remove_dir_all(dest);
    }
}

/// A scene recorded on another layer dictates that layer: the run asks the
/// person to close the game in effect, relaunches the scene's layer (watcher
/// pointed at it), applies its picture, and restores the layer in effect —
/// settings and watcher — the moment the game exits.
#[test]
fn a_scene_dictates_its_layer_and_relaunches_it() {
    force_vendored_registry();
    crate::launch::capture_spawns_begin();

    let dir = tempfile::tempdir().unwrap();
    let larp_root = dir.path().join("larp-city");
    std::fs::create_dir_all(&larp_root).unwrap();
    let vodka_root = dir.path().join("vodka");
    std::fs::create_dir_all(&vodka_root).unwrap();
    let ini = dir.path().join("settings.ini");
    std::fs::write(&ini, "hdr=off\r\n").unwrap();

    let mut app = epoch_app();
    app.config.runner = Some(LayerId::LARP_CITY);
    app.config.set_root(LayerId::LARP_CITY, larp_root);
    // The scene layer's root is set explicitly (no auto-detect needed).
    app.config.set_root(LayerId::VODKA, vodka_root.clone());
    // The override keeps the settings path on one temp file for both layers.
    app.config.settings_ini_override = Some(ini.clone());
    // Recorded with VODKA's picture; LARPCity is in effect. No `created_on`
    // on this scene — the picture's layer is the fallback.
    let scene = creator_scene(LayerId::VODKA, &[("hdr", "on")]);
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);
    // The layer in effect is running: the run waits for it to close.
    app.monitor.set_attached_for_test(true);

    app.start_benchmark();
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Info);
    assert!(text.contains("Close LARPCity"), "{text}");
    assert!(text.contains("relaunch VODKA"), "{text}");
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::WaitGameClose);
    assert!(!pending.watcher_switched);
    assert!(crate::launch::capture_spawns_take().is_empty());
    // `take` disarms the seam — re-arm it for the relaunch's spawn.
    crate::launch::capture_spawns_begin();

    // The game exits: the picture is applied, VODKA is relaunched, and the
    // watcher is pointed at VODKA's exe + caption marker for the run.
    app.monitor.set_attached_for_test(false);
    app.poll_creator_relaunch();
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
    assert!(pending.watcher_switched);
    assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=on\r\n");
    let spawns = crate::launch::capture_spawns_take();
    assert_eq!(spawns.len(), 1);
    assert_eq!(spawns[0].program, vodka_root.join("vodka-launcher.exe"));
    assert_eq!(spawns[0].args, ["--play"]);
    assert_eq!(app.monitor.exe_name(), LayerId::VODKA.default_target_exe());
    assert_eq!(
        app.monitor.caption_marker(),
        LayerId::VODKA.caption_marker()
    );

    // The relaunched game attaches: the run starts with the creator's
    // picture, on the scene's layer.
    app.monitor.set_attached_for_test(true);
    app.poll_creator_relaunch();
    let run = app.active_run.as_ref().unwrap();
    assert!(run.ran_with_creator_settings);
    assert_eq!(run.runner, Some(LayerId::VODKA));

    // The game exits: the layer in effect is restored — settings and watcher.
    app.monitor.set_attached_for_test(false);
    app.poll_creator_relaunch();
    assert!(app.pending_creator_run.is_none());
    assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
    assert_eq!(app.monitor.exe_name(), app.config.target_exe);
    assert_eq!(
        app.monitor.caption_marker(),
        LayerId::LARP_CITY.caption_marker()
    );
}

/// Starting a scene whose layer matches the one in effect (or carries no
/// layer signal at all), with nothing attached, now launches the game itself
/// instead of warning "launch it first" — the same `begin_layer_run`
/// machinery `a_scene_dictates_its_layer_and_relaunches_it` exercises for a
/// layer mismatch, just reached from the no-mismatch branch. Covers the full
/// lifecycle through to a scored run, including the cold-launch settle
/// window (ticket #80, part 1 + 3).
#[test]
fn start_benchmark_cold_launches_the_active_layer_when_nothing_is_attached() {
    force_vendored_registry();
    crate::launch::capture_spawns_begin();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vodka");
    std::fs::create_dir_all(&root).unwrap();

    let mut app = epoch_app();
    app.config.runner = Some(LayerId::VODKA);
    app.config.set_root(LayerId::VODKA, root.clone());
    // No `created_on`, no creator settings — this scene carries no layer
    // signal at all, so it runs against whatever layer is in effect.
    let scene = crate::input_macro::Macro {
        name: "Plain Scene".to_string(),
        ..Default::default()
    };
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);
    // Nothing attached (the test-binary default) — Start must launch VODKA
    // itself rather than warning.
    assert!(!app.monitor.is_attached());

    app.start_benchmark();
    // Nothing was running, so `begin_layer_run` stays silent here (the one
    // true toast is the relaunch tick's "Launching..." below) — no
    // "launch it first" warning, and no message at all yet.
    assert!(app.message.is_none(), "{:?}", app.message);
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::WaitGameClose);
    assert!(pending.cold_launch);

    // Converges straight through (nothing to wait for) to the relaunch.
    app.poll_creator_relaunch();
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
    assert!(pending.cold_launch);
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Info);
    assert!(text.starts_with("Launching VODKA"), "{text}");
    let spawns = crate::launch::capture_spawns_take();
    assert_eq!(spawns.len(), 1);

    // The game attaches, but the cold-launch settle window (20s default)
    // hasn't elapsed yet — the run must not start on this tick.
    app.monitor.set_attached_for_test(true);
    app.poll_creator_relaunch();
    assert!(app.active_run.is_none());
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
    assert!(pending.cold_launch_settle_until.is_some());

    // Once the settle window has elapsed, the next tick starts the run.
    app.pending_creator_run
        .as_mut()
        .unwrap()
        .cold_launch_settle_until = Some(Instant::now() - Duration::from_millis(1));
    app.poll_creator_relaunch();
    let run = app.active_run.as_ref().unwrap();
    assert_eq!(run.runner, Some(LayerId::VODKA));
    // Nothing was changed for it, so nothing waits for the game to close.
    assert!(app.pending_creator_run.is_none());
}

/// `0.0` cold-launch settle starts the run the moment it attaches — same as
/// the zero-settle checkpoint path.
#[test]
fn a_zero_cold_launch_settle_starts_right_away() {
    force_vendored_registry();
    crate::launch::capture_spawns_begin();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vodka");
    std::fs::create_dir_all(&root).unwrap();

    let mut app = epoch_app();
    app.config.runner = Some(LayerId::VODKA);
    app.config.set_root(LayerId::VODKA, root);
    app.config.cold_launch_settle_s = 0.0;
    let scene = crate::input_macro::Macro {
        name: "Plain Scene".to_string(),
        ..Default::default()
    };
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);

    app.start_benchmark();
    app.poll_creator_relaunch(); // WaitGameClose -> WaitAttach (relaunch)
    app.monitor.set_attached_for_test(true);
    app.poll_creator_relaunch(); // WaitAttach -> Running, no settle wait
    assert!(app.active_run.is_some());
}

/// Your own scene carries your settings from the day you recorded it. Running
/// it again is about the settings you have now, in the game that's open.
#[test]
fn your_own_scene_runs_in_the_open_game_with_your_current_settings() {
    force_vendored_registry();
    let dir = tempfile::tempdir().unwrap();
    let ini = dir.path().join("settings.ini");
    std::fs::write(&ini, "hdr=off\r\n").unwrap();
    let mut app = epoch_app();
    app.config.runner = Some(LayerId::VODKA);
    app.config
        .set_root(LayerId::VODKA, dir.path().to_path_buf());
    app.config.settings_ini_override = Some(ini);
    let mut scene = creator_scene(LayerId::VODKA, &[("hdr", "on")]);
    scene.imported = false;
    scene.created_on = Some(LayerId::VODKA);
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);
    app.monitor.set_attached_for_test(true);

    app.start_benchmark();
    let run = app.active_run.as_ref().unwrap();
    assert!(!run.ran_with_creator_settings);
    assert_eq!(
        run.effective_settings.as_ref().unwrap().values["hdr"],
        "off"
    );
    assert!(app.pending_creator_run.is_none());
}

/// Two scenes with the same borrowed settings share a session. One that wants
/// your own has to wait for it to close, and a suite then carries on alone.
#[test]
fn a_borrowed_session_is_reused_and_a_suite_waits_out_a_different_one() {
    force_vendored_registry();
    crate::launch::capture_spawns_begin();
    let dir = tempfile::tempdir().unwrap();
    let ini = dir.path().join("settings.ini");
    std::fs::write(&ini, "hdr=off\r\n").unwrap();
    let mut app = epoch_app();
    app.config.runner = Some(LayerId::VODKA);
    app.config
        .set_root(LayerId::VODKA, dir.path().to_path_buf());
    app.config.settings_ini_override = Some(ini.clone());
    app.config.cold_launch_settle_s = 0.0;
    let own = crate::input_macro::Macro {
        name: "Mine".to_string(),
        ..Default::default()
    };
    app.scenes = vec![
        (
            std::path::PathBuf::new(),
            creator_scene(LayerId::VODKA, &[("hdr", "on")]),
        ),
        (std::path::PathBuf::new(), own),
    ];
    app.queue_custom_suite(vec![("Creator Scene".into(), 2), ("Mine".into(), 1)]);
    app.poll_creator_relaunch();
    app.monitor.set_attached_for_test(true);
    app.poll_creator_relaunch();
    assert!(app.active_run.as_ref().unwrap().ran_with_creator_settings);

    // The same settings: the same session.
    app.stop_benchmark(false);
    app.poll_creator_relaunch();
    assert!(app.active_run.as_ref().unwrap().ran_with_creator_settings);
    assert_eq!(crate::launch::capture_spawns_take().len(), 1);
    crate::launch::capture_spawns_begin();

    // Your own settings: not in this one.
    app.stop_benchmark(false);
    assert!(app.active_run.is_none() && app.suite_active && app.suite_waiting);
    let (text, _, _) = app.message.as_ref().unwrap();
    assert!(text.contains("Close the game"), "{text}");
    app.poll_creator_relaunch();
    assert!(app.suite_waiting, "still open");

    app.monitor.set_attached_for_test(false);
    app.poll_creator_relaunch(); // puts the settings back, and carries on
    assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
    app.poll_creator_relaunch();
    assert_eq!(crate::launch::capture_spawns_take().len(), 1);
    app.monitor.set_attached_for_test(true);
    app.poll_creator_relaunch();
    let run = app.active_run.as_ref().unwrap();
    assert_eq!(run.scene_name, "Mine");
    assert!(!run.ran_with_creator_settings);
}

/// `active_runner()` genuinely resolving to nothing (fresh install, no pick,
/// no roots, nothing autodetectable) must keep today's plain warning —
/// `start_benchmark` must not attempt a layer it can't resolve.
#[test]
fn start_benchmark_still_warns_when_no_layer_can_be_resolved() {
    // Hermetic: "no runner" is machine-dependent — `active_runner()` falls
    // back to autodetecting an installed layer (see commands/tests.rs), so a
    // machine with a real layer under %LOCALAPPDATA% would resolve one and
    // never reach the warning. Point LOCALAPPDATA at an empty temp folder so
    // nothing is autodetectable here either.
    let dir = tempfile::tempdir().unwrap();
    crate::runner::set_localappdata_for_test(&dir.path().join("empty-localappdata"));
    let mut app = epoch_app();
    assert_eq!(app.config.active_runner(), None);
    let scene = crate::input_macro::Macro {
        name: "Plain Scene".to_string(),
        ..Default::default()
    };
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);

    app.start_benchmark();
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Warn);
    assert!(text.contains("Launch the game first"), "{text}");
    assert!(app.pending_creator_run.is_none());
    assert!(app.active_run.is_none());
}

/// Without an override, the picture lands in the *scene layer's* own
/// settings.ini — not the layer in effect's — so a cross-layer run is 1:1
/// even when the two layers resolve different paths. (Regression: the
/// picture used to follow the active layer's resolution, landing in the
/// wrong file — and restoring the wrong one.)
#[test]
fn a_cross_layer_picture_lands_in_the_scene_layers_own_settings() {
    force_vendored_registry();
    crate::launch::capture_spawns_begin();

    let dir = tempfile::tempdir().unwrap();
    // Hermetic: LARPCity's resolution falls back to the real
    // `%LOCALAPPDATA%` copy when no bundled file exists. Point it at an
    // empty temp folder so a regression can never touch the machine's
    // real settings file.
    crate::runner::set_localappdata_for_test(&dir.path().join("empty-localappdata"));
    let larp_root = dir.path().join("larp-city");
    std::fs::create_dir_all(&larp_root).unwrap();
    let vodka_root = dir.path().join("vodka");
    std::fs::create_dir_all(&vodka_root).unwrap();
    // VODKA's settings path comes from its launcher's own config:
    // <vodka_root>\game\data\<title-id>\settings.ini. No override — each
    // layer resolves its own file.
    let vodka_data = vodka_root.join("game").join("data");
    let config = serde_json::json!({ "paths": { "dataDir": vodka_data.to_str().unwrap() } });
    std::fs::write(
        vodka_root.join(crate::runner::contracts::LAUNCHER_CONFIG_JSON),
        serde_json::to_string(&config).unwrap(),
    )
    .unwrap();
    let vodka_ini = vodka_data
        .join(crate::config_snapshot::SETTINGS_SUBDIR)
        .join(crate::runner::contracts::SETTINGS_INI);

    let mut app = epoch_app();
    app.config.runner = Some(LayerId::LARP_CITY);
    app.config.set_root(LayerId::LARP_CITY, larp_root);
    // The scene layer's root is set explicitly (no auto-detect needed).
    app.config.set_root(LayerId::VODKA, vodka_root.clone());
    // Recorded with VODKA's picture; LARPCity is in effect. No `created_on`
    // on this scene — the picture's layer is the fallback.
    let scene = creator_scene(LayerId::VODKA, &[("hdr", "on")]);
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);
    // The layer in effect is running: the run waits for it to close.
    app.monitor.set_attached_for_test(true);

    app.start_benchmark();
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Info);
    assert!(text.contains("Close LARPCity"), "{text}");
    assert!(text.contains("relaunch VODKA"), "{text}");
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::WaitGameClose);

    // The game exits: the picture is applied into VODKA's own settings.ini
    // (the swap marker lands beside it), and VODKA is relaunched.
    app.monitor.set_attached_for_test(false);
    app.poll_creator_relaunch();
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
    assert_eq!(pending.applied_ini.as_deref(), Some(vodka_ini.as_path()));
    assert!(settings_apply::marker_path(&vodka_ini).exists());
    // The file didn't exist before the swap, so the picture lands under a
    // generated section (nothing to update in place).
    assert_eq!(
        std::fs::read_to_string(&vodka_ini).unwrap(),
        "[ViceBench]\r\nhdr=on\r\n"
    );
    let spawns = crate::launch::capture_spawns_take();
    assert_eq!(spawns.len(), 1);
    assert_eq!(spawns[0].program, vodka_root.join("vodka-launcher.exe"));
    assert_eq!(spawns[0].args, ["--play"]);

    // The relaunched game attaches: the run starts with the creator's
    // picture, on the scene's layer.
    app.monitor.set_attached_for_test(true);
    app.poll_creator_relaunch();
    let run = app.active_run.as_ref().unwrap();
    assert!(run.ran_with_creator_settings);
    assert_eq!(run.runner, Some(LayerId::VODKA));

    // The game exits: VODKA's settings.ini is back to its pre-swap state
    // (it didn't exist before the swap, so it's removed), and the watcher
    // points at the layer in effect again.
    app.monitor.set_attached_for_test(false);
    app.poll_creator_relaunch();
    assert!(app.pending_creator_run.is_none());
    assert!(!vodka_ini.exists());
    assert!(!settings_apply::marker_path(&vodka_ini).exists());
    assert_eq!(app.monitor.exe_name(), app.config.target_exe);
    assert_eq!(
        app.monitor.caption_marker(),
        LayerId::LARP_CITY.caption_marker()
    );
}

/// A scene-layer relaunch is refused during an A/B session: the session pins
/// the environment for a fair comparison, and relaunching another layer
/// mid-session would change it silently.
#[test]
fn a_creator_run_is_refused_during_an_ab_session() {
    force_vendored_registry();
    crate::launch::capture_spawns_begin();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vodka");
    std::fs::create_dir_all(&root).unwrap();
    let ini = dir.path().join("settings.ini");
    std::fs::write(&ini, "hdr=off\r\n").unwrap();

    let mut app = epoch_app();
    app.config.runner = Some(LayerId::VODKA);
    app.config.set_root(LayerId::VODKA, root);
    app.config.settings_ini_override = Some(ini.clone());
    let scene = creator_scene(LayerId::VODKA, &[("hdr", "on")]);
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene.clone())];
    app.selected_scene = Some(0);

    // A real session on disk, pinned to this exact scene.
    let test = crate::ab_test::AbTest {
        id: "2026-12-17_140512_test".to_string(),
        axis: crate::ab_test::AbAxis::Custom,
        scene_name: scene.name.clone(),
        scene_macro_hash: scene.content_hash(),
        scene_fingerprint: scene.scene_fingerprint(),
        scene_starting_checkpoint: scene.starting_checkpoint.clone(),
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
        }],
        control_arm_id: "a".to_string(),
        repetitions: 1,
        created_at: "2026-12-17T12:00:00-05:00".to_string(),
        target_setting: None,
    };
    app.ab_store = crate::ab_test::AbTestStore::new(dir.path().join("ab"));
    app.ab_store.save(&test).unwrap();
    app.active_ab = Some(crate::ab_test::ActiveAb {
        test_id: test.id.clone(),
        arm_id: "a".to_string(),
    });

    app.start_benchmark();
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Error);
    assert!(text.contains("A/B session pins the settings"), "{text}");
    assert!(app.pending_creator_run.is_none());
    assert!(app.active_run.is_none());
    assert!(crate::launch::capture_spawns_take().is_empty());
    // The runner's file was never touched.
    assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
}

/// Starting another benchmark while a creator-settings relaunch is in flight
/// is refused: the relaunch owns the settings file (or the throwaway copy),
/// and a new run now would measure under the wrong label.
#[test]
fn start_benchmark_is_guarded_while_a_relaunch_is_in_flight() {
    force_vendored_registry();
    crate::launch::capture_spawns_begin();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vodka");
    std::fs::create_dir_all(&root).unwrap();

    let mut app = epoch_app();
    app.config.runner = Some(LayerId::VODKA);
    app.config.set_root(LayerId::VODKA, root.clone());
    let scene = creator_scene(LayerId::VODKA, &[("hdr", "on")]);
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene.clone())];
    app.selected_scene = Some(0);
    // A relaunch already in flight: waiting for the game to close.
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

    app.start_benchmark();
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Warn);
    assert!(text.contains("still being launched"), "{text}");
    // Nothing changed: the pending relaunch is untouched, no run started.
    let pending = app.pending_creator_run.as_ref().unwrap();
    assert_eq!(pending.phase, CreatorRunPhase::WaitGameClose);
    assert!(app.active_run.is_none());
    assert!(crate::launch::capture_spawns_take().is_empty());
}

/// Startup crash recovery is deferred while the game process is live —
/// restoring then would let the game overwrite the backup when it exits —
/// and runs the moment the process is gone.
#[test]
fn startup_recovery_is_deferred_while_the_game_is_live() {
    force_vendored_registry();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("larp-city");
    let ini = root.join("data").join("7952987A").join("settings.ini");
    std::fs::create_dir_all(ini.parent().unwrap()).unwrap();
    std::fs::write(&ini, "hdr=off\r\n").unwrap();
    // A swap marker in flight from a run that died before restoring.
    settings_apply::begin_swap(
        LayerId::LARP_CITY,
        &ini,
        &crate::settings_ini::Values::new(),
    )
    .unwrap();

    let mut app = epoch_app();
    app.config.runner = Some(LayerId::LARP_CITY);
    app.config.set_root(LayerId::LARP_CITY, root);

    // Game still live: recovery is deferred, the marker stays in flight.
    app.monitor.set_attached_for_test(true);
    app.poll_monitor();
    assert!(!app.startup_swap_recovered);
    assert!(settings_apply::marker_path(&ini).exists());

    // Game gone: recovery runs — the runner's file is back, marker cleared.
    app.monitor.set_attached_for_test(false);
    app.poll_monitor();
    assert!(app.startup_swap_recovered);
    assert!(!settings_apply::marker_path(&ini).exists());
    assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
}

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

/// Empty hardware for the A/B-suite tests — the verdict's fairness checks
/// compare the run's hardware against the session's, and both-empty matches.
fn empty_hardware() -> crate::hardware::HardwareInfo {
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
fn verdict_session(repetitions: u32) -> AbTest {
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
            },
            crate::ab_test::AbArm {
                arm_id: "b".to_string(),
                label: "Build B".to_string(),
            },
        ],
        control_arm_id: "a".to_string(),
        repetitions,
        created_at: "2026-12-17T12:00:00-05:00".to_string(),
        target_setting: None,
    }
}

/// A run tagged with the session and arm, replaying the session's pinned
/// scene with the given avg-FPS — enough for `compute_verdict` to aggregate
/// it. Hardware/driver/settings mirror the session so the fairness checks
/// pass and only the run-count gate matters.
fn verdict_run(test: &AbTest, arm_id: &str, avg_fps: f64, id: &str) -> RunRecord {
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
        text, "Reference suite complete — all reference scenes recorded in History.",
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
    assert!(text.contains("not enough runs"), "{text}");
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
    assert!(text.contains("not enough runs"), "{text}");
    assert!(text.contains("Next option tagged: Build B"), "{text}");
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
    assert!(text.contains("not enough runs"), "{text}");
    assert!(!text.contains("Next option tagged"), "{text}");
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
    assert!(text.contains("no longer exists"), "{text}");
    assert!(app.suite_kind.is_none());
}

// ── Run matrix (Phase 3c) ────────────────────────────────────────────────

/// A matrix suite ends with its own completion line — not the reference-suite
/// line — and clears the matrix marker so a later suite isn't mislabeled.
#[test]
fn a_matrix_suite_completion_notifies_the_matrix_line() {
    let mut app = epoch_app();
    // Drive the completion branch: empty queue + active suite + matrix marker.
    app.suite_active = true;
    app.suite_queue = std::collections::VecDeque::new();
    app.suite_kind = Some(SuiteKind::Matrix);
    app.advance_suite_if_active();

    assert!(!app.suite_active);
    assert_eq!(app.suite_total, 0);
    assert!(
        app.suite_kind.is_none(),
        "the matrix marker is taken on completion"
    );
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Info);
    assert!(text.contains("Run matrix complete"), "{text}");
}

/// A matrix entry carries a weather override: the advance path applies it
/// (frozen) through the checkpoint path before the run, so the pass runs under
/// its own conditions. The saved scene on disk is untouched — the override only
/// affects this one pass.
#[test]
fn a_matrix_entry_applies_its_weather_through_the_checkpoint_path() {
    let mut app = checkpointed_epoch_app();
    app.scenes[0].1.name = "Matrix Scene".to_string();
    app.queue_matrix_suite(vec![crate::run_matrix::MatrixEntry {
        scene_name: "Matrix Scene".to_string(),
        weather: "am_rain".to_string(),
    }]);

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

    app.queue_matrix_suite(vec![
        crate::run_matrix::MatrixEntry {
            scene_name: "No State".to_string(),
            weather: "am_clear".to_string(),
        },
        crate::run_matrix::MatrixEntry {
            scene_name: "Has State".to_string(),
            weather: "am_rain".to_string(),
        },
    ]);

    // The first pass was skipped (warn), the second armed the checkpoint gate.
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Warn);
    assert!(text.contains("skipped"), "{text}");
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
    app.suite_kind = Some(SuiteKind::Matrix);
    app.suite_queue = [SuiteEntry::matrix("Scene", "am_rain")].into();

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
    app.suite_kind = Some(SuiteKind::Matrix);
    app.suite_queue = [SuiteEntry::matrix("Scene", "am_rain")].into();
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
    assert!(text.contains("Run queue complete"), "{text}");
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

/// Cancelling a settings sweep clears the sweep marker too, so a later suite
/// isn't mislabeled as a sweep (and reports the wrong completion line).
#[test]
fn cancel_suite_clears_the_sweep_marker() {
    let mut app = epoch_app();
    app.suite_active = true;
    app.suite_total = 2;
    app.suite_kind = Some(SuiteKind::Sweep("display_mode".to_string()));
    app.suite_queue = [SuiteEntry::sweep("Scene", "display_mode", "windowed")].into();

    app.cancel_suite();

    assert!(!app.suite_active);
    assert!(
        app.suite_kind.is_none(),
        "the sweep marker is cleared on cancel"
    );
    assert!(app.suite_queue.is_empty());
}

/// A settings sweep whose Start failed is cleared along with its sweep
/// marker — no sweep completion line is notified for a suite that never ran.
#[test]
fn fail_suite_if_start_failed_clears_the_sweep_marker() {
    let mut app = epoch_app();
    app.suite_active = true;
    app.suite_total = 2;
    app.suite_kind = Some(SuiteKind::Sweep("display_mode".to_string()));
    app.suite_queue = [SuiteEntry::sweep("Scene", "display_mode", "windowed")].into();
    // No active_run, no pending_creator_run → the start "failed".

    app.fail_suite_if_start_failed();

    assert!(!app.suite_active);
    assert!(
        app.suite_kind.is_none(),
        "the sweep marker is cleared on a failed start"
    );
    assert!(app.suite_queue.is_empty());
}

/// A settings sweep ends with its own completion line — not the
/// reference-suite line — naming the setting it swept, and clears the sweep
/// marker so a later suite isn't mislabeled.
#[test]
fn a_sweep_completion_notifies_the_settings_sweep_line() {
    let mut app = epoch_app();
    // Drive the completion branch: empty queue + active suite + sweep marker.
    app.suite_active = true;
    app.suite_queue = std::collections::VecDeque::new();
    app.suite_kind = Some(SuiteKind::Sweep("display_mode".to_string()));
    app.advance_suite_if_active();

    assert!(!app.suite_active);
    assert_eq!(app.suite_total, 0);
    assert!(
        app.suite_kind.is_none(),
        "the sweep marker is taken on completion"
    );
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Info);
    assert!(text.contains("Settings sweep complete"), "{text}");
    assert!(text.contains("display_mode"), "{text}");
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
    app.queue_settings_sweep(
        "Sweep Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string(), "borderless".to_string()],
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
    app.queue_settings_sweep(
        "Sweep Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string()],
    );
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

/// An empty sweep (no values) is a no-op that says why, mirroring the run
/// matrix's own empty-entries guard.
#[test]
fn queue_settings_sweep_with_no_values_is_a_no_op() {
    let mut app = epoch_app();
    app.queue_settings_sweep("Scene".to_string(), "display_mode".to_string(), vec![]);

    assert!(!app.suite_active);
    let (text, kind, _) = app.message.as_ref().unwrap();
    assert_eq!(*kind, MessageKind::Warn);
    assert!(text.contains("no values to sweep"), "{text}");
}

// ── Shared wire-shape vectors ─────────────────────────────────────────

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
            },
            crate::ab_test::AbArm {
                arm_id: "build-b".to_string(),
                label: "Build B".to_string(),
            },
        ],
        control_arm_id: "build-a".to_string(),
        repetitions: 3,
        created_at: "2026-12-17T14:05:12+01:00".to_string(),
        target_setting: target_setting.map(str::to_string),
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
    include_str!("../../../frontend/src/test-vectors/appstate-vectors.json");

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
#[ignore = "writes the committed fixture; run deliberately: \
            cargo test write_wire_vectors_fixture -- --ignored"]
fn write_wire_vectors_fixture() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../frontend/src/test-vectors/appstate-vectors.json");
    std::fs::write(path, wire_vectors_json()).unwrap();
}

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

/// larp-more-better from 0.7 on: its launcher starts it, whichever build that
/// picks, and its settings are swapped in the one file it keeps them in.
#[test]
fn a_new_larp_more_better_is_launched_with_its_lmb_toml_swapped() {
    force_vendored_registry();
    crate::launch::capture_spawns_begin();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("bin")).unwrap();
    std::fs::write(root.join("bin").join("larp.exe"), "").unwrap();
    std::fs::write(root.join("larp-launcher.exe"), "").unwrap();
    let toml = root.join("lmb.toml");
    let mine = "[meta]\nversion = 1\n[display]\nframe_rate = 30\n[ui]\nvolume = 3\n";
    std::fs::write(&toml, mine).unwrap();
    assert!(LayerId::LARP_MORE_BETTER.has_root_marker(root));
    assert!(!LayerId::LARP_CITY.has_root_marker(root));

    let mut app = epoch_app();
    app.config.runner = Some(LayerId::LARP_MORE_BETTER);
    app.config
        .set_root(LayerId::LARP_MORE_BETTER, root.to_path_buf());
    app.config.cold_launch_settle_s = 0.0;
    app.settings_path = app.config.resolve_settings_ini_path();
    assert_eq!(app.settings_path.as_deref(), Some(toml.as_path()));
    app.follow_settings_file(true);
    assert_eq!(app.settings_values["frame_rate"], "30");

    let scene = creator_scene(LayerId::LARP_MORE_BETTER, &[("frame_rate", "60")]);
    app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
    app.selected_scene = Some(0);
    app.start_benchmark();
    app.poll_creator_relaunch();
    let spawns = crate::launch::capture_spawns_take();
    assert_eq!(spawns[0].program, root.join("larp-launcher.exe"));
    assert_eq!(spawns[0].args, ["--play"]);
    assert_eq!(
        std::fs::read_to_string(&toml).unwrap(),
        mine.replace("= 30", "= 60")
    );

    app.monitor.set_attached_for_test(true);
    app.poll_creator_relaunch();
    let run = app.active_run.as_ref().unwrap();
    let used = run.effective_settings.as_ref().unwrap();
    assert_eq!(used.values["frame_rate"], "60");
    app.monitor.set_attached_for_test(false);
    app.poll_creator_relaunch();
    assert_eq!(std::fs::read_to_string(&toml).unwrap(), mine);
}
