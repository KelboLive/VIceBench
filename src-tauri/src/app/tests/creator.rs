#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]

use super::*;
use crate::app::*;
use crate::settings_apply;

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
    assert_eq!(spawns[0].program, root.join("vodka-continued-launcher.exe"));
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
    assert_eq!(
        spawns[0].program,
        vodka_root.join("vodka-continued-launcher.exe")
    );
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
    // back to autodetecting an installed layer (see commands/tests/runs.rs), so a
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
    assert_eq!(
        spawns[0].program,
        vodka_root.join("vodka-continued-launcher.exe")
    );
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
            value: None,
        }],
        control_arm_id: "a".to_string(),
        repetitions: 1,
        created_at: "2026-12-17T12:00:00-05:00".to_string(),
        target_setting: None,
        weather: None,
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
    assert!(text.contains("than your test uses"), "{text}");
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
