//! Multi-threaded integration tests for the run lifecycle state machine.
//!
//! The single-threaded tests in `super::tests` pin each transition in
//! isolation. These exercise the same transitions the way the running app
//! drives them — several OS threads mutating one `App` behind a single
//! mutex, with `std::sync::Barrier` pinning the interleaving of the races
//! that actually matter:
//!
//! - the checkpoint gate under a finish / confirm / cancel storm: the epoch
//!   counter must drop a result whose checkpoint was backed out of or
//!   superseded mid-round-trip, and the in-flight marker must always clear;
//! - a double Start landing concurrently: only the latest attempt's outcome
//!   may record;
//! - suite progression (queue → checkpoint gate → settle → auto-start →
//!   give-up / skip / cancel) and the run-save path that completes a suite;
//! - recording status transitions and the engine's double-start guard;
//! - concurrent mutations under the lock: no panic, no poison, and the
//!   checkpoint epoch counter still equals the number of bumps that happened.
//!
//! The monitor is never attached in a test binary (`ProcessWatch::new` sets
//! no pid and `start_benchmark` never polls before checking `is_attached`),
//! so a Start never scores a run here: with a layer in effect and resolvable
//! it arms the cold-launch relaunch instead, and with nothing resolvable it
//! notifies "No process named … found yet". These tests assert the state
//! transitions, not a scored run.

#![allow(clippy::unwrap_used)]

use super::{ActiveRun, App, SuiteEntry, SuiteKind};
use super::{checkpointed_epoch_app, epoch_app};
use crate::input_macro::{Macro, SceneState};
use crate::metrics::Snapshot;
use crate::run_record::RunStore;
use crate::scene_templates::SCENE_TEMPLATES;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

// ── Helpers ──────────────────────────────────────────────────────────────

/// An `App` with all three reference-suite scene names saved, the first one
/// carrying a starting checkpoint and a captured scene state — the minimum
/// for `queue_reference_suite` to queue all three and for the suite's
/// checkpointed advance path to prepare a plugin plan.
fn suite_app() -> App {
    let mut app = checkpointed_epoch_app();
    let mut scenes: Vec<(PathBuf, Macro)> = Vec::new();
    for (i, tpl) in SCENE_TEMPLATES.iter().enumerate() {
        let mut scene = Macro {
            name: tpl.name.to_string(),
            ..Default::default()
        };
        if i == 0 {
            // The first scene declares a checkpoint + captured state, so the
            // suite's advance arms the gate instead of starting blind.
            scene.starting_checkpoint = "Highway bookmark".to_string();
            scene.scene_state = Some(SceneState::default());
        }
        scenes.push((PathBuf::from(format!("scene-{i}.vmacro.json")), scene));
    }
    app.scenes = scenes;
    app.selected_scene = Some(0);
    app
}

/// An `App` with two scenes ("Scene A", "Scene B"), each carrying a starting
/// checkpoint but no captured scene state — the minimum for a custom run
/// queue's advance to arm the manual confirm gate (see `checkpoint_prepare`)
/// instead of either starting blind (monitor never attached in a test binary)
/// or attempting a plugin apply it has no state for.
fn custom_queue_app() -> App {
    let mut app = epoch_app();
    app.monitor.set_attached_for_test(true);
    app.scenes = vec![
        (
            PathBuf::from("scene-a.vmacro.json"),
            Macro {
                name: "Scene A".to_string(),
                starting_checkpoint: "A bookmark".to_string(),
                ..Default::default()
            },
        ),
        (
            PathBuf::from("scene-b.vmacro.json"),
            Macro {
                name: "Scene B".to_string(),
                starting_checkpoint: "B bookmark".to_string(),
                ..Default::default()
            },
        ),
    ];
    app.selected_scene = Some(0);
    app
}

/// An `ActiveRun` as if it had been running since now with the given samples.
/// Delegates to [`ActiveRun::staged`] — the constructor lives in the `app`
/// module because the `hitch_detector` field is private there.
fn running_run(scene_name: &str, samples: Vec<Snapshot>) -> ActiveRun {
    ActiveRun::staged(scene_name, samples)
}

fn sample(t_ms: u64) -> Snapshot {
    Snapshot {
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

/// A sample whose VRAM poll failed — the degraded 0.0 `Monitor::poll` stamps
/// on a failed tick, which `Stats::compute` must exclude from the VRAM stats.
fn vram_failed_sample(t_ms: u64) -> Snapshot {
    Snapshot {
        vram_used_mb: 0.0,
        vram_budget_mb: 0.0,
        vram_valid: false,
        gpu: crate::gpu_telemetry::GpuTelemetry::default(),
        ..sample(t_ms)
    }
}

/// A `RunStore` rooted in a unique temp dir, so the run-save path writes real
/// files without colliding with other tests or the repo.
///
/// The dir name must be unpredictable. The old `{pid}-{counter}` scheme could
/// collide ACROSS test runs: these dirs are never cleaned up, the OS reuses
/// PIDs, and the counter restarts at 0 in every process — so a fresh run could
/// land on a leftover dir from a previous one and read its stale `run.json` as
/// an extra History entry (a flaky `history.len()` assertion). `tempfile` hands
/// back a random name that can't collide. `keep()` leaks the dir (as the old
/// scheme effectively did) so it outlives the store for the test's duration.
fn temp_run_store() -> RunStore {
    RunStore::new(tempfile::tempdir().unwrap().keep())
}

// ── Checkpoint gate races (finish vs confirm vs cancel) ──────────────────

/// The three-way race the command surface has to survive: a checkpointed
/// Start's unlocked plugin round-trip (prepare → finish) landing against a
/// Confirm click and a Cancel click at the same time. Barriers pin the
/// interleaving so the outcome is deterministic:
///
/// 1. The Start thread prepares under the lock and marks the teleport in
///    flight (exactly what `request_start_benchmark` does).
/// 2. The Confirm click lands while the teleport is still in flight — it must
///    be refused, not start a run the teleport would corrupt mid-flight.
/// 3. Cancel lands: bumps the epoch, drops the pending plan, disarms the gate.
/// 4. The round-trip returns and `checkpoint_finish` sees a stale epoch — the
///    result is dropped, but the in-flight marker still clears.
#[test]
fn checkpoint_gate_race_confirm_refused_then_cancel_drops_the_result() {
    let app = Arc::new(Mutex::new(checkpointed_epoch_app()));
    // b1 pairs the Start's prepare with the Confirm click; b2 pairs the
    // Confirm click with Cancel; b3 pairs Cancel with the Start's finish.
    // Chaining them pins: prepare → confirm → cancel → finish.
    let b1 = Arc::new(Barrier::new(2));
    let b2 = Arc::new(Barrier::new(2));
    let b3 = Arc::new(Barrier::new(2));

    let start_app = Arc::clone(&app);
    let start_b1 = Arc::clone(&b1);
    let start_b3 = Arc::clone(&b3);
    let start = thread::spawn(move || {
        let apply = {
            let mut guard = start_app.lock().unwrap();
            let apply = guard
                .checkpoint_prepare()
                .expect("scene has captured state and a plugin folder");
            guard.mark_checkpoint_apply_in_flight(apply.epoch);
            apply
        };
        start_b1.wait(); // Confirm lands while the teleport is in flight.
        // The blocking plugin round-trip happens here with the lock released;
        // nothing to do in a test — the Cancel barrier stands in for its latency.
        start_b3.wait(); // Cancel's bump landed; now the round-trip returns.
        let mut guard = start_app.lock().unwrap();
        guard.checkpoint_finish(apply.epoch, Ok(()));
    });

    let confirm_app = Arc::clone(&app);
    let confirm_b1 = Arc::clone(&b1);
    let confirm_b2 = Arc::clone(&b2);
    let confirm = thread::spawn(move || {
        confirm_b1.wait();
        // The real command, not a mirror of its guards — if the command's
        // logic changes, this test follows it instead of drifting silently.
        let _ = crate::commands::confirm_checkpoint_inner(&confirm_app);
        confirm_b2.wait();
    });

    let cancel_app = Arc::clone(&app);
    let cancel_b2 = Arc::clone(&b2);
    let cancel_b3 = Arc::clone(&b3);
    let cancel = thread::spawn(move || {
        cancel_b2.wait();
        // The real command, not a mirror of its epoch bump and cleanup.
        let _ = crate::commands::cancel_checkpoint_inner(&cancel_app);
        cancel_b3.wait();
    });

    start.join().unwrap();
    confirm.join().unwrap();
    cancel.join().unwrap();

    let guard = app.lock().unwrap();
    // The Confirm click was refused mid-teleport — its warning is the last
    // message (cancel and the stale finish notify nothing).
    assert!(
        guard
            .message
            .as_ref()
            .is_some_and(|(text, _, _)| text.contains("Still setting up")),
        "confirm should have been refused while the teleport was in flight"
    );
    // The stale result was dropped, but the in-flight marker still cleared.
    assert!(guard.scene_state_auto_apply_result.is_none());
    assert!(!guard.checkpoint_apply_in_flight);
    // Cancel disarmed the gate and cleared any settle window.
    assert!(!guard.checkpoint_confirm_pending);
    assert!(guard.checkpoint_settle_until.is_none());
}

/// A Start landing while a checkpoint's unlocked teleport is still in flight
/// must be refused: preparing another apply here would run two plugin
/// sequences concurrently and let the older finish clear the in-flight marker
/// while the newer teleport is still landing.
#[test]
fn start_is_refused_while_a_checkpoint_apply_is_in_flight() {
    let mut app = checkpointed_epoch_app();
    let apply = app.checkpoint_prepare().unwrap();
    app.mark_checkpoint_apply_in_flight(apply.epoch);
    let epoch_before = app.checkpoint_gen;
    let shared = Arc::new(Mutex::new(app));

    let _ = crate::commands::request_start_benchmark_inner(&shared);

    let guard = shared.lock().unwrap();
    assert_eq!(
        guard.checkpoint_gen, epoch_before,
        "a refused Start must not prepare another checkpoint apply"
    );
    assert!(guard.checkpoint_apply_in_flight);
    assert_eq!(guard.checkpoint_apply_epoch, Some(apply.epoch));
    assert!(guard.active_run.is_none());
    assert!(
        guard
            .message
            .as_ref()
            .is_some_and(|(text, _, _)| text.contains("Still setting up")),
        "the refused Start should explain the teleport is still in flight"
    );
}

/// An older superseded apply finishing while a newer attempt still owns the
/// in-flight marker must not clear it — otherwise Confirm slips through and
/// starts a benchmark while the newer teleport is still moving the player.
#[test]
fn stale_checkpoint_finish_does_not_clear_a_newer_attempts_in_flight_marker() {
    let mut app = checkpointed_epoch_app();
    let old = app.checkpoint_prepare().unwrap();
    let new = app.checkpoint_prepare().unwrap();
    app.mark_checkpoint_apply_in_flight(new.epoch);

    app.checkpoint_finish(old.epoch, Err("stale".to_string()));

    assert!(app.checkpoint_apply_in_flight);
    assert_eq!(app.checkpoint_apply_epoch, Some(new.epoch));
    assert!(app.scene_state_auto_apply_result.is_none());

    app.checkpoint_finish(new.epoch, Ok(()));
    assert!(!app.checkpoint_apply_in_flight);
    assert_eq!(app.checkpoint_apply_epoch, None);
    assert!(matches!(app.scene_state_auto_apply_result, Some(Ok(()))));
}

/// Queueing a reference suite while a checkpoint apply is in flight must be
/// refused instead of preparing/replacing a second plan that would run
/// concurrently with the first.
#[test]
fn queueing_a_suite_is_refused_while_a_checkpoint_apply_is_in_flight() {
    let mut app = suite_app();
    let apply = app.checkpoint_prepare().unwrap();
    app.mark_checkpoint_apply_in_flight(apply.epoch);
    let shared = Arc::new(Mutex::new(app));

    let result = crate::commands::queue_reference_suite_inner(&shared);

    assert!(result.is_err());
    let guard = shared.lock().unwrap();
    assert!(!guard.suite_active);
    assert!(guard.suite_queue.is_empty());
    assert!(guard.pending_checkpoint_apply.is_none());
    assert!(guard.checkpoint_apply_in_flight);
}

/// A double Start (two prepares landing concurrently, each carrying its own
/// epoch): even when the two unlocked round-trips complete out of order, the
/// superseded attempt's result is dropped — only the latest epoch records.
#[test]
fn double_start_supersession_under_concurrent_prepares() {
    let app = Arc::new(Mutex::new(checkpointed_epoch_app()));
    let epochs = Arc::new(Mutex::new(Vec::new()));
    // b_pre: both prepares landed. b_fresh: the latest attempt's finish landed.
    let b_pre = Arc::new(Barrier::new(2));
    let b_fresh = Arc::new(Barrier::new(2));

    let handles: Vec<_> = (0..2)
        .map(|_| {
            let app = Arc::clone(&app);
            let epochs = Arc::clone(&epochs);
            let b_pre = Arc::clone(&b_pre);
            let b_fresh = Arc::clone(&b_fresh);
            thread::spawn(move || {
                let apply = {
                    let mut guard = app.lock().unwrap();
                    let apply = guard
                        .checkpoint_prepare()
                        .expect("scene has captured state and a plugin folder");
                    guard.mark_checkpoint_apply_in_flight(apply.epoch);
                    apply
                };
                epochs.lock().unwrap().push(apply.epoch);
                b_pre.wait(); // Both prepares landed; epochs are now visible.
                let latest = *epochs.lock().unwrap().iter().max().unwrap();
                if apply.epoch == latest {
                    // The fresh attempt lands first, then releases the stale one.
                    let mut guard = app.lock().unwrap();
                    guard.checkpoint_finish(apply.epoch, Ok(()));
                    b_fresh.wait();
                } else {
                    // The superseded attempt waits for the fresh finish, then
                    // lands — its stale result is dropped.
                    b_fresh.wait();
                    let mut guard = app.lock().unwrap();
                    guard.checkpoint_finish(apply.epoch, Err("stale".to_string()));
                }
            })
        })
        .collect();

    for handle in handles {
        handle.join().unwrap();
    }

    let guard = app.lock().unwrap();
    // Only the latest attempt's verified landing recorded (and armed settle).
    assert!(matches!(guard.scene_state_auto_apply_result, Some(Ok(()))));
    assert!(guard.checkpoint_settle_until.is_some());
    assert!(!guard.checkpoint_apply_in_flight);
    let max = *epochs.lock().unwrap().iter().max().unwrap();
    assert_eq!(guard.checkpoint_gen, max);
}

/// A Confirm click landing during a verified apply's settle window starts the
/// run immediately and drops the deadline, so the telemetry thread's auto-start
/// can't fire a second time. Calls the real `confirm_checkpoint` under a
/// barrier that pins the settle window as armed before the confirm lands.
#[test]
fn confirm_during_the_settle_window_starts_now_and_drops_the_deadline() {
    let app = Arc::new(Mutex::new(checkpointed_epoch_app()));
    let b = Arc::new(Barrier::new(2));

    // Thread A: prepare + a verified finish → arms the settle window, then
    // signals B so the confirm is guaranteed to land after the window exists.
    let a_app = Arc::clone(&app);
    let a_b = Arc::clone(&b);
    let arm = thread::spawn(move || {
        let apply = {
            let mut guard = a_app.lock().unwrap();
            guard
                .checkpoint_prepare()
                .expect("scene has captured state and a plugin folder")
        };
        let mut guard = a_app.lock().unwrap();
        guard.checkpoint_finish(apply.epoch, Ok(()));
        drop(guard);
        a_b.wait();
    });

    // Thread B: wait for the settle window, then confirm through the real
    // command — not a mirror of its guards.
    let b_app = Arc::clone(&app);
    let b_b = Arc::clone(&b);
    let confirm = thread::spawn(move || {
        b_b.wait();
        // Push the deadline into the past so it's due — a stray confirm now
        // starts immediately instead of waiting out the window.
        b_app.lock().unwrap().checkpoint_settle_until =
            Some(Instant::now() - Duration::from_secs(1));
        let _ = crate::commands::confirm_checkpoint_inner(&b_app);
    });

    arm.join().unwrap();
    confirm.join().unwrap();

    let guard = app.lock().unwrap();
    // Confirm disarmed the gate and dropped the deadline — no double-start.
    assert!(!guard.checkpoint_confirm_pending);
    assert!(guard.checkpoint_settle_until.is_none());
    assert!(guard.active_run.is_some());
}

// ── Suite progression ────────────────────────────────────────────────────

/// A suite of two scenes started with the game closed, all the way: launch
/// it, wait for it, only then put the first scene in place, measure it, and
/// run the second in the same session.
#[test]
fn a_suite_launches_the_game_then_sets_up_then_runs_scene_after_scene() {
    crate::launch::capture_spawns_begin();
    let dir = tempfile::tempdir().unwrap();
    let mut app = suite_app();
    app.monitor.set_attached_for_test(false);
    app.config.runner = Some(crate::runner::LayerId::VODKA);
    app.config
        .set_root(crate::runner::LayerId::VODKA, dir.path().to_path_buf());
    app.config.cold_launch_settle_s = 0.0;
    app.scenes.truncate(2);
    app.queue_reference_suite();

    // Nothing is put in place in a game that isn't there.
    assert!(!app.checkpoint_confirm_pending);
    app.poll_creator_relaunch();
    assert_eq!(crate::launch::capture_spawns_take().len(), 1);
    assert!(!app.checkpoint_confirm_pending);

    app.monitor.set_attached_for_test(true);
    app.poll_creator_relaunch();
    assert!(app.checkpoint_confirm_pending);
    assert!(app.active_run.is_none());
    let apply = app.pending_checkpoint_apply.take().unwrap();
    assert!(apply.wait_for_game, "it may still be loading");
    app.checkpoint_finish(apply.epoch, Ok(()));
    app.settle_complete_start();
    assert!(app.active_run.is_none(), "the settings are read first");
    app.poll_creator_relaunch();
    let run = app.active_run.as_ref().unwrap();
    assert_eq!(run.scene_name, SCENE_TEMPLATES[0].name);
    // Nothing was changed for this launch, so nothing waits for its end.
    assert!(app.pending_creator_run.is_none());

    // The first run ends and the second starts in the game that's open.
    app.stop_benchmark(false);
    let run = app.active_run.as_ref().unwrap();
    assert_eq!(run.scene_name, SCENE_TEMPLATES[1].name);
    app.stop_benchmark(false);
    assert!(!app.suite_active);
}

/// The game closing while it's being set up doesn't leave the gate armed for a
/// game that's gone.
#[test]
fn the_game_closing_during_setup_calls_the_run_off() {
    crate::launch::capture_spawns_begin();
    let dir = tempfile::tempdir().unwrap();
    let mut app = checkpointed_epoch_app();
    app.monitor.set_attached_for_test(false);
    app.config.runner = Some(crate::runner::LayerId::VODKA);
    app.config
        .set_root(crate::runner::LayerId::VODKA, dir.path().to_path_buf());
    app.config.cold_launch_settle_s = 0.0;
    assert!(app.begin_start(None).is_none());
    app.poll_creator_relaunch();
    app.monitor.set_attached_for_test(true);
    app.poll_creator_relaunch();
    assert!(app.checkpoint_confirm_pending);

    app.monitor.set_attached_for_test(false);
    app.poll_creator_relaunch();
    assert!(!app.checkpoint_confirm_pending);
    assert!(app.pending_checkpoint_apply.is_none());
    assert!(!app.checkpoint_apply_in_flight);
    assert!(app.pending_creator_run.is_none());
    let (text, _, _) = app.message.as_ref().unwrap();
    assert!(text.contains("closed before"), "{text}");
}

/// What was captured counts, whether or not anyone wrote a line about it.
#[test]
fn a_captured_start_is_set_up_without_a_description() {
    let mut app = checkpointed_epoch_app();
    assert!(app.scenes[0].1.starting_checkpoint.is_empty());
    assert!(app.begin_start(None).is_some());
    assert!(app.checkpoint_confirm_pending);
}

/// A crash mid-run isn't a finished run.
#[test]
fn a_game_that_closes_mid_run_is_not_saved() {
    let mut app = epoch_app();
    let mut run = running_run("Mayhem", vec![sample(0)]);
    run.seen_attached = true;
    app.active_run = Some(run);
    // One missed look isn't an exit.
    assert!(app.poll_monitor_commit(Vec::new(), None, None).is_none());
    assert!(app.active_run.is_some());
    app.active_run.as_mut().unwrap().gone_since = Some(Instant::now() - Duration::from_secs(2));
    assert!(app.poll_monitor_commit(Vec::new(), None, None).is_none());
    assert!(app.active_run.is_none());
    let (text, _, _) = app.message.as_ref().unwrap();
    assert!(text.contains("closed during \"Mayhem\""), "{text}");
}

/// The lead-in is the player standing still.
#[test]
fn nothing_is_measured_during_the_lead_in() {
    let mut run = running_run("Mayhem", Vec::new());
    run.started_at = Instant::now() + Duration::from_secs(60);
    run.ingest(vec![sample(0)]);
    assert!(run.samples.is_empty());
    assert!(run.elapsed().is_zero());
    run.started_at = Instant::now();
    run.ingest(vec![sample(1)]);
    assert_eq!(run.samples.len(), 1);
}

/// A sweep leaves settings.ini the way it found it, cancelled or not, and
/// never writes what's still being edited.
#[test]
fn a_sweep_puts_its_setting_back() {
    let dir = tempfile::tempdir().unwrap();
    let ini = dir.path().join("settings.ini");
    let mut app = epoch_app();
    app.monitor.set_attached_for_test(true);
    app.config.runner = Some(crate::runner::LayerId::VODKA);
    app.settings_path = Some(ini.clone());
    app.scenes = vec![(
        PathBuf::new(),
        Macro {
            name: "Scene".to_string(),
            ..Macro::default()
        },
    )];
    let setting = crate::settings_ini::ini_settings(crate::runner::LayerId::VODKA)
        .into_iter()
        .find(|s| {
            s.key != "hdr"
                && matches!(s.when, crate::settings_ini::When::Now)
                && s.choices.len() > 2
        })
        .unwrap();
    let before = setting.choices[1].text.clone();
    let swept = setting.choices[2].text.clone();
    app.settings_values
        .insert(setting.key.clone(), before.clone());
    crate::settings_ini::save(crate::runner::LayerId::VODKA, &ini, &app.settings_values).unwrap();
    let saved = std::fs::read_to_string(&ini).unwrap();
    app.settings_pending = app.settings_values.clone();
    app.settings_pending.insert("hdr".into(), "on".into());

    app.queue_settings_sweep(
        "Scene".to_string(),
        setting.key.clone(),
        vec![swept.clone(), before.clone()],
    );
    let during = std::fs::read_to_string(&ini).unwrap();
    assert!(
        during.contains(&format!("{}={swept}", setting.key)),
        "{during}"
    );
    assert!(!during.contains("hdr=on"), "not saved, not written");
    app.cancel_suite();
    assert_eq!(std::fs::read_to_string(&ini).unwrap(), saved);
    assert_eq!(app.settings_values[&setting.key], before);
    assert_eq!(app.settings_pending["hdr"], "on");
}

/// The suite's stash-window race: between the advance arming the gate and the
/// telemetry thread picking the plan up, a Confirm click must be refused. The
/// advance marks the teleport in-flight under the same lock (like the manual
/// Start path), so the click can't start a run the pending teleport would
/// corrupt mid-run.
#[test]
fn suite_stash_window_refuses_confirm_until_the_teleport_lands() {
    let mut app = suite_app();
    app.queue_reference_suite();

    // The first scene armed the gate and stashed its plan.
    assert!(app.checkpoint_confirm_pending);
    assert!(app.pending_checkpoint_apply.is_some());
    // The in-flight marker is set at arm time, not when telemetry picks the
    // plan up — the stash window is exactly where a Confirm used to slip
    // through every guard.
    assert!(app.checkpoint_apply_in_flight);

    // The real command, not a mirror of its guards.
    let shared = Arc::new(Mutex::new(app));
    let _ = crate::commands::confirm_checkpoint_inner(&shared);

    let guard = shared.lock().unwrap();
    // Refused with the "still setting up" warning; the gate stays armed and
    // the plan stays stashed for the telemetry thread to apply.
    assert!(
        guard
            .message
            .as_ref()
            .is_some_and(|(text, _, _)| text.contains("Still setting up")),
        "confirm during the stash window should be refused"
    );
    assert!(guard.checkpoint_confirm_pending);
    assert!(guard.pending_checkpoint_apply.is_some());
    assert!(guard.active_run.is_none());
}

/// A Cancel landing inside the suite's stash window retires the stashed plan
/// AND its in-flight marker — otherwise the marker would stick forever (the
/// plan's round-trip never happens, so nothing would clear it) and refuse
/// every future Confirm.
#[test]
fn cancel_during_the_suite_stash_window_clears_the_in_flight_marker() {
    let mut app = suite_app();
    app.queue_reference_suite();
    assert!(app.pending_checkpoint_apply.is_some());
    assert!(app.checkpoint_apply_in_flight);

    let shared = Arc::new(Mutex::new(app));
    let _ = crate::commands::cancel_checkpoint_inner(&shared);

    let guard = shared.lock().unwrap();
    assert!(guard.pending_checkpoint_apply.is_none());
    assert!(!guard.checkpoint_apply_in_flight);
    assert!(!guard.checkpoint_confirm_pending);
    assert!(!guard.suite_active);
    assert!(guard.suite_queue.is_empty());
}

/// A scene deleted mid-suite is skipped (with a warning) and the suite moves
/// to the next queued scene. The survivor here declares a checkpoint, so the
/// advance arms the gate and returns WITHOUT starting — which keeps the skip
/// warning as the last message instead of overwriting it with a start toast.
#[test]
fn suite_skips_a_scene_deleted_mid_suite() {
    let mut app = checkpointed_epoch_app();
    // A single surviving scene ("Mayhem") that declares a checkpoint, so
    // advancing to it arms the gate rather than starting (and clobbering the
    // skip warning asserted below).
    let mayhem = Macro {
        name: "Mayhem".to_string(),
        starting_checkpoint: "Bookmark".to_string(),
        scene_state: Some(SceneState::default()),
        ..Default::default()
    };
    app.scenes = vec![(PathBuf::from("mayhem.vmacro.json"), mayhem)];
    app.selected_scene = None;
    // Queue a deleted name first, then the surviving one.
    app.suite_queue
        .push_back(SuiteEntry::plain("Fast Highway Driving")); // deleted
    app.suite_queue.push_back(SuiteEntry::plain("Mayhem"));
    app.suite_active = true;
    app.advance_suite_if_active();

    // "Fast Highway Driving" is gone → skipped with a warning; "Mayhem" is
    // selected and arms the checkpoint gate (its plan prepared, message intact).
    assert!(
        app.message
            .as_ref()
            .is_some_and(|(text, _, _)| text.contains("deleted mid-suite")),
        "the deleted scene should be skipped with a warning"
    );
    assert_eq!(app.selected_scene, Some(0));
    assert!(app.checkpoint_confirm_pending);
    assert!(app.pending_checkpoint_apply.is_some());
    assert!(app.suite_active);
    assert!(app.suite_queue.is_empty());
}

/// A scene flagged `reference` joins the suite even when its name matches no
/// template (it was renamed after saving from one). Template-name scenes still
/// come first, in their documented order; the renamed reference scene follows.
/// The first queued scene carries a checkpoint, so advancing arms the gate and
/// leaves the rest of the queue intact to assert the order.
#[test]
fn reference_suite_queues_a_renamed_reference_scene_after_the_templates() {
    let mut app = checkpointed_epoch_app();
    let mayhem = Macro {
        name: "Mayhem".to_string(), // exact template name, no flag
        starting_checkpoint: "Bookmark".to_string(),
        scene_state: Some(SceneState::default()),
        ..Default::default()
    };
    let renamed = Macro {
        name: "My Custom Run".to_string(), // matches no template
        reference: true,
        ..Default::default()
    };
    app.scenes = vec![
        (PathBuf::from("mayhem.vmacro.json"), mayhem),
        (PathBuf::from("custom.vmacro.json"), renamed),
    ];
    app.selected_scene = None;

    app.queue_reference_suite();

    assert!(app.suite_active);
    assert_eq!(app.suite_total, 2);
    // "Mayhem" was popped and armed the checkpoint gate; the renamed reference
    // scene is what remains queued — it joined on the flag, not the name.
    assert_eq!(app.selected_scene, Some(0));
    assert!(app.checkpoint_confirm_pending);
    let mut expected = std::collections::VecDeque::new();
    expected.push_back(SuiteEntry::plain("My Custom Run"));
    assert_eq!(app.suite_queue, expected);
}

/// With no reference scene recorded — nothing flagged and no exact template
/// name — the suite refuses with a warning instead of queueing an empty batch.
#[test]
fn reference_suite_refuses_when_no_reference_scene_exists() {
    let mut app = checkpointed_epoch_app();
    let own = Macro {
        name: "My Own Thing".to_string(), // no template match, not flagged
        ..Default::default()
    };
    app.scenes = vec![(PathBuf::from("own.vmacro.json"), own)];
    app.selected_scene = None;

    app.queue_reference_suite();

    assert!(!app.suite_active);
    assert!(app.suite_queue.is_empty());
    assert!(
        app.message
            .as_ref()
            .is_some_and(|(text, _, _)| text.contains("no reference scenes recorded yet")),
        "the refusal should say why the suite didn't start"
    );
}

/// Cancelling the suite discards the remaining queue and stops an in-progress
/// run WITHOUT saving it.
#[test]
fn cancel_suite_discards_the_queue_and_stops_an_unsaved_run() {
    let mut app = epoch_app();
    app.suite_queue.push_back(SuiteEntry::plain("Mayhem"));
    app.suite_queue
        .push_back(SuiteEntry::plain("Crowded City Walkthrough"));
    app.suite_active = true;
    app.suite_kind = Some(SuiteKind::Reference);
    app.active_run = Some(running_run("Fast Highway Driving", vec![sample(0)]));
    app.checkpoint_confirm_pending = true;
    app.checkpoint_settle_until = Some(Instant::now() + Duration::from_secs(5));

    app.cancel_suite();

    assert!(app.suite_queue.is_empty());
    assert!(!app.suite_active);
    assert!(!app.checkpoint_confirm_pending);
    assert!(app.checkpoint_settle_until.is_none());
    // The in-progress run was discarded, not saved.
    assert!(app.active_run.is_none());
    assert!(app.last_finished_run.is_none());
    assert!(
        app.message
            .as_ref()
            .is_some_and(|(text, _, _)| text.contains("Reference suite cancelled")),
        "cancel should announce the suite was cancelled"
    );
}

/// Stopping a run with frame data hands back a pending save (phase 1, locked),
/// which — completed off the lock (phase 2) and published (phase 3) — stamps it
/// as the last finished run, refreshes History, and — mid-suite — advances to
/// completion.
#[test]
fn stop_benchmark_saves_the_run_and_completes_the_suite() {
    let mut app = epoch_app();
    app.run_store = temp_run_store();
    // A finished run with samples, and the suite queue already empty so the
    // advance after the stop completes the suite.
    app.active_run = Some(running_run("Mayhem", vec![sample(0), sample(1000)]));
    app.suite_active = true;
    app.suite_queue.clear();

    // Phase 1 (locked): the run is taken and the save handed back pending —
    // nothing is written to the store yet, and the suite has not advanced.
    let pending = app.stop_benchmark(true);
    assert!(
        pending.is_some(),
        "a finished run with samples should hand back a pending save"
    );
    assert!(app.active_run.is_none());
    assert!(
        app.suite_active,
        "the suite must not advance until the save is published"
    );

    // Phase 2 (unlocked): the blocking save, then the History rescan off the
    // lock (the rescan is O(every saved run), so it must not run under it).
    let (record, result) = pending.unwrap().save();
    assert!(result.is_ok(), "the run should save: {result:?}");
    let history = if result.is_ok() {
        Some(app.run_store.list_with_failures())
    } else {
        None
    };

    // Phase 3 (locked): publish the outcome.
    app.publish_run_save(record, result, history);

    assert!(app.last_finished_run.is_some());
    assert_eq!(app.history.len(), 1);
    assert!(app.active_run.is_none());
    assert!(!app.suite_active);
    assert!(
        app.message
            .as_ref()
            .is_some_and(|(text, _, _)| text.contains("Reference suite complete")),
        "the suite should complete once the queue drains"
    );
}

// ── Run queue (queue-builder UI) ──────────────────────────────────────────

/// A custom run queue with repeated entries for one scene advances
/// automatically when the in-flight run's save is published — same
/// three-phase save path as the reference suite — and keeps the remaining
/// repetitions/scenes in order: the second "Scene A" rep is popped next,
/// ahead of "Scene B", with one rep of A still left after it.
#[test]
fn queue_custom_suite_advances_automatically_and_respects_repetition_counts() {
    let mut app = custom_queue_app();
    app.run_store = temp_run_store();
    // Simulate the first of two "Scene A" reps already in flight, queued
    // after it: one more "Scene A" rep, then one "Scene B" rep.
    app.active_run = Some(running_run("Scene A", vec![sample(0), sample(1000)]));
    app.suite_active = true;
    app.suite_kind = Some(SuiteKind::Custom);
    app.suite_total = 3;
    app.suite_queue = [SuiteEntry::plain("Scene A"), SuiteEntry::plain("Scene B")].into();

    let pending = app.stop_benchmark(true);
    assert!(
        app.suite_active,
        "must not advance until the save publishes"
    );
    let (record, result) = pending.unwrap().save();
    assert!(result.is_ok(), "the run should save: {result:?}");
    let history = result
        .as_ref()
        .ok()
        .map(|_| app.run_store.list_with_failures());
    app.publish_run_save(record, result, history);

    assert_eq!(app.history.len(), 1, "the first rep's run is saved");
    assert!(
        app.suite_active,
        "two entries remain — the queue is not done"
    );
    assert_eq!(
        app.suite_kind,
        Some(SuiteKind::Custom),
        "a custom queue must never read back as a matrix"
    );
    assert_eq!(
        app.suite_queue.len(),
        1,
        "the second \"Scene A\" rep was popped and advanced; \"Scene B\" is still queued"
    );
    assert_eq!(app.suite_queue[0].scene_name, "Scene B");
    assert_eq!(
        app.selected_scene,
        Some(0),
        "the second rep re-selected \"Scene A\", not \"Scene B\""
    );
    assert!(
        app.checkpoint_confirm_pending,
        "the second rep armed the checkpoint gate"
    );
}

/// Cancelling a custom queue mid-run stops cleanly: the in-progress run is
/// discarded (not saved), and the cancel must not let the queue advance to
/// its next entry — `cancel_suite` clears `suite_active` before discarding
/// the run, so the discard's own `advance_suite_if_active` is a no-op.
#[test]
fn cancel_custom_suite_mid_run_stops_cleanly_without_advancing() {
    let mut app = custom_queue_app();
    app.run_store = temp_run_store();
    app.active_run = Some(running_run("Scene A", vec![sample(0), sample(1000)]));
    app.suite_active = true;
    app.suite_kind = Some(SuiteKind::Custom);
    app.suite_total = 3;
    app.suite_queue = [SuiteEntry::plain("Scene A"), SuiteEntry::plain("Scene B")].into();

    app.cancel_suite();

    assert!(app.active_run.is_none(), "the in-flight run is discarded");
    assert!(app.run_store.list().is_empty(), "discarded, not saved");
    assert!(!app.suite_active);
    assert!(app.suite_queue.is_empty());
    assert!(app.suite_kind.is_none(), "the custom marker is cleared");
    assert!(
        !app.checkpoint_confirm_pending,
        "the cancel must not auto-advance into the next queued entry"
    );
    assert!(
        app.message
            .as_ref()
            .is_some_and(|(text, _, _)| text.contains("cancelled")),
        "cancel should announce the queue was cancelled"
    );
}

/// A custom queue's completion leaves the app in the same idle state a
/// normal single manual run ends in — no lingering suite/checkpoint/pending
/// state — and notifies its own completion line, not the reference-suite one.
#[test]
fn queue_custom_suite_completion_leaves_the_app_idle_like_a_manual_run() {
    let mut app = custom_queue_app();
    app.run_store = temp_run_store();
    // The LAST queued rep is in flight; nothing left behind it.
    app.active_run = Some(running_run("Scene B", vec![sample(0), sample(1000)]));
    app.suite_active = true;
    app.suite_kind = Some(SuiteKind::Custom);
    app.suite_total = 3;
    app.suite_queue.clear();

    let pending = app.stop_benchmark(true);
    let (record, result) = pending.unwrap().save();
    assert!(result.is_ok(), "the run should save: {result:?}");
    let history = result
        .as_ref()
        .ok()
        .map(|_| app.run_store.list_with_failures());
    app.publish_run_save(record, result, history);

    // Same idle shape a manual (non-suite) Stop leaves behind.
    assert!(app.active_run.is_none());
    assert!(!app.suite_active);
    assert_eq!(app.suite_total, 0);
    assert!(app.suite_kind.is_none());
    assert!(!app.checkpoint_confirm_pending);
    assert!(app.pending_checkpoint_apply.is_none());
    assert!(app.pending_creator_run.is_none());
    assert!(
        app.message
            .as_ref()
            .is_some_and(|(text, _, _)| text.contains("Run queue complete")),
        "the completion line must be the run-queue line, not the reference-suite one"
    );
}

/// The run-save deferral: phase 1 (locked) must NOT touch the store or advance
/// the suite — the blocking save (exe hash / git probe / file writes) is deferred
/// to phase 2 (unlocked) and published in phase 3 (locked). This is the property
/// the three-phase split exists for: the global lock is released while the heavy
/// work runs, so telemetry and commands keep flowing.
///
/// Pre-fix this test would fail: the old `stop_benchmark(true)` saved inline
/// (run.json existed immediately) and advanced the suite immediately. Post-fix,
/// nothing is written until `pending.save()` + `publish_run_save`.
#[test]
fn stop_benchmark_defers_the_save_until_published() {
    let mut app = epoch_app();
    let store = temp_run_store();
    app.run_store = store.clone();
    app.active_run = Some(running_run("Mayhem", vec![sample(0), sample(1000)]));
    app.suite_active = true;
    app.suite_queue.clear();

    // Phase 1 (locked): the run is taken, but nothing is written and the suite
    // has not advanced.
    let pending = app.stop_benchmark(true);
    assert!(
        pending.is_some(),
        "a finished run with samples should hand back a pending save"
    );
    assert!(
        app.run_store.list().is_empty(),
        "phase 1 must not write to the store — the save is deferred"
    );
    assert!(
        app.suite_active,
        "the suite must not advance until the save is published"
    );
    assert!(app.last_finished_run.is_none());

    // Phase 2 (unlocked): the blocking save.
    let (record, result) = pending.unwrap().save();
    assert!(result.is_ok(), "the run should save: {result:?}");
    assert!(
        !app.run_store.list().is_empty(),
        "phase 2 must write the run to the store"
    );
    let history = if result.is_ok() {
        Some(app.run_store.list_with_failures())
    } else {
        None
    };

    // Phase 3 (locked): publish the outcome.
    app.publish_run_save(record, result, history);
    assert!(app.last_finished_run.is_some());
    assert_eq!(app.history.len(), 1);
    assert!(
        !app.suite_active,
        "the suite should complete once the queue drains"
    );
}

/// The VRAM silent-degradation fix, end to end: a VRAM monitor that fails to
/// open must (a) surface a visible warning instead of silently reading 0, and
/// (b) stamp the finished run's stats unavailable so the 0.0 VRAM fields are
/// not persisted as real readings. Pre-fix neither signal existed — the
/// failure vanished into `None` and the run saved a plausible-looking 0 VRAM.
#[test]
fn a_failed_vram_open_warns_and_marks_the_run_stats_unavailable() {
    let mut app = epoch_app();
    // A bogus adapter index fails deterministically (EnumAdapters1 →
    // DXGI_ERROR_NOT_FOUND) whether or not the test machine has a GPU.
    app.monitor.set_vram_adapter(u32::MAX);

    // (a) The next poll surfaces the failure once, while it's actionable.
    app.poll_monitor();
    assert!(
        app.message
            .as_ref()
            .is_some_and(|(text, _, _)| text.contains("VRAM monitoring is unavailable")),
        "a failed VRAM open must warn, got {:?}",
        app.message
    );

    // (b) A finished run's stats are stamped unavailable. The staged samples
    // carry the degraded 0.0 a failed poll produces, so the run has no real
    // VRAM reading to persist.
    app.run_store = temp_run_store();
    app.active_run = Some(running_run(
        "Mayhem",
        vec![vram_failed_sample(0), vram_failed_sample(1000)],
    ));
    let pending = app.stop_benchmark(true);
    assert!(
        pending.is_some(),
        "a finished run with samples should hand back a pending save"
    );
    // `record` is private to `app`, reachable from this child module.
    assert!(
        !pending.unwrap().record.stats.vram_available,
        "a run measured with VRAM down must not persist available VRAM stats"
    );
}

/// The run-layer attribution fix (M2): a scene-layer relaunch runs the scene's
/// layer WITHOUT changing the active pick, so the run's own captured runner
/// (not the pick) must drive every launcher-derived field — the record's
/// `runner`, the build probe's layer root, and the launch-summary fallback.
/// Pre-fix these all came from `config.active_runner()`/`active_root()`, so a
/// relaunch run's History build chip and launch summary were misattributed to
/// the layer in effect (the wrong layer's version).
#[test]
fn a_scene_layer_run_is_attributed_to_the_run_s_layer_not_the_active_pick() {
    let mut app = epoch_app();
    app.run_store = temp_run_store();
    // The active pick is VODKA; the run was started under LARPCity (a
    // scene-layer relaunch leaves the pick untouched).
    let vodka_root = tempfile::tempdir().unwrap().keep();
    let larp_root = tempfile::tempdir().unwrap().keep();
    app.config.runner = Some(crate::runner::LayerId::VODKA);
    app.config
        .set_root(crate::runner::LayerId::VODKA, vodka_root.clone());
    app.config
        .set_root(crate::runner::LayerId::LARP_CITY, larp_root.clone());
    // A settings.ini under the RUN's layer root, so the launch-summary
    // fallback resolves to a file that only exists there — the pick's root
    // has none, so a summary pointing at the run's file can only come from
    // the run's layer root.
    let run_settings = larp_root
        .join("data")
        .join(crate::config_snapshot::SETTINGS_SUBDIR)
        .join("settings.ini");
    std::fs::create_dir_all(run_settings.parent().unwrap()).unwrap();
    std::fs::write(&run_settings, "Quality=High\n").unwrap();

    let mut run = running_run("Mayhem", vec![sample(0), sample(1000)]);
    run.runner = Some(crate::runner::LayerId::LARP_CITY);
    app.active_run = Some(run);

    let pending = app.stop_benchmark(true).unwrap();
    // Phase 1 (locked): the record's runner is the run's own layer.
    assert_eq!(
        pending.record.runner,
        Some(crate::runner::LayerId::LARP_CITY),
        "the record must carry the run's layer"
    );
    // Phase 2 (unlocked): the launch-summary fallback resolves the RUN's
    // layer's settings.ini — not the active pick's (which has none).
    let (record, result) = pending.save();
    assert!(result.is_ok(), "the run should save: {result:?}");
    assert!(
        record
            .launch_summary
            .as_deref()
            .is_some_and(|s| s.contains(&run_settings.display().to_string())),
        "the launch summary must summarize the run layer's settings.ini, got {:?}",
        record.launch_summary
    );
    // The build probe's layer root is the RUN's layer root, not the pick's:
    // the summary above already proves the fallback resolved the run's root;
    // the probe consumes the same `launcher_root`, so it probes the run's root.
    // (git_describe can't pin this — a temp dir isn't a real git checkout —
    // but the probe's root is the same field the summary used.)
    assert!(
        record.build.git_describe.is_none(),
        "a temp dir is not a git checkout, so no git signal: {:?}",
        record.build
    );
}

// ── Recording status transitions ─────────────────────────────────────────

/// The recording engine's status transitions and its double-start guard: a
/// fresh start succeeds, a second start while recording is refused (it would
/// clobber the live buffer), and stop returns the captured macro.
#[test]
fn recording_start_stop_transitions_and_the_double_start_guard() {
    let mut app = epoch_app();
    assert!(app.input.start_recording());
    assert!(app.input.is_recording());
    // A second start while recording is refused.
    assert!(!app.input.start_recording());
    assert!(app.input.is_recording());
    // Stop returns the captured macro under the given name.
    let recorded = app.input.stop_recording("My Scene".to_string());
    assert_eq!(recorded.name, "My Scene");
    assert!(!app.input.is_recording());
    // poll_hotkey with nothing pending is a no-op (no message, no pending).
    app.poll_hotkey();
    assert!(app.message.is_none());
    assert!(app.pending_macro.is_none());
}

/// The global hotkey must not start a recording while an unsaved pending
/// scene exists: its stop would otherwise overwrite `pending_macro` and
/// silently destroy the previous recording. The block is synced from the
/// pending state on every mutation, the listener refuses the start, and the
/// next poll surfaces a warning instead of ignoring the key.
#[test]
fn hotkey_recording_cannot_overwrite_an_unsaved_pending_scene() {
    let mut app = epoch_app();
    app.pending_macro = Some(Macro {
        name: "Existing scene".to_string(),
        ..Default::default()
    });
    let shared = Arc::new(Mutex::new(app));
    // A real mutation runs the same sync every command does (the former
    // pending-metadata setters are gone; selecting a scene is a harmless
    // mutation that still routes through `mutate` and syncs the block).
    let _ = crate::commands::select_scene_inner(&shared, None);
    {
        let guard = shared.lock().unwrap();
        assert!(guard.input.recording_blocked());
        // The listener path does not hold the App lock in real life; calling
        // the exact toggle helper here pins the refusal behavior.
        guard.input.hotkey_toggle_for_test();
        assert!(
            !guard.input.is_recording(),
            "hotkey must not start a recording over an unsaved pending scene"
        );
    }
    {
        let mut guard = shared.lock().unwrap();
        guard.poll_hotkey();
        assert_eq!(
            guard.pending_macro.as_ref().map(|m| m.name.as_str()),
            Some("Existing scene"),
            "the pending scene must survive the refused hotkey press"
        );
        assert!(
            guard
                .message
                .as_ref()
                .is_some_and(|(text, _, _)| text.contains("Finish or discard")),
            "the refused hotkey should explain why it did nothing"
        );
    }
}

/// The global hotkey must not start a recording while a benchmark/replay is
/// driving the game: the replay's scene macro is injected via `rdev::simulate`
/// (SendInput), and the recording hook is a low-level listener that sees
/// injected events too, so the capture would record the replay's synthetic
/// input instead of the user's. The button path refuses this in
/// `start_recording_inner`; the hotkey is always reachable (it works even when
/// vicebench isn't focused), so it must refuse too — with a distinct warning.
#[test]
fn hotkey_recording_is_refused_during_a_replay() {
    let app = epoch_app();
    app.input.set_playback_active_for_test(true);
    let shared = Arc::new(Mutex::new(app));
    {
        let guard = shared.lock().unwrap();
        guard.input.hotkey_toggle_for_test();
        assert!(
            !guard.input.is_recording(),
            "hotkey must not start a recording over a live replay"
        );
    }
    {
        let mut guard = shared.lock().unwrap();
        guard.poll_hotkey();
        assert!(
            guard
                .message
                .as_ref()
                .is_some_and(|(text, _, _)| text.contains("benchmark or replay")),
            "the refused hotkey should explain the replay is running"
        );
        assert!(
            guard.pending_macro.is_none(),
            "a refused hotkey press must not produce a pending scene"
        );
    }
}

/// A hotkey stop sits in `hotkey_stopped` until the telemetry thread drains
/// it. A manual Start in that window must be refused, otherwise it begins a
/// new recording that the drained hotkey macro later overwrites.
#[test]
fn a_hotkey_stop_blocks_a_new_start_until_telemetry_drains_it() {
    let shared = Arc::new(Mutex::new(epoch_app()));
    {
        let guard = shared.lock().unwrap();
        guard.input.hotkey_toggle_for_test();
        assert!(guard.input.is_recording());
        guard.input.push_recorded_event_for_test();
        guard.input.hotkey_toggle_for_test();
        assert!(!guard.input.is_recording());
        assert!(guard.input.has_pending_hotkey_stop());
        assert!(
            !guard.input.start_recording(),
            "the engine itself must refuse a start while the hotkey stop is undrained"
        );
    }
    let _ = crate::commands::start_recording_inner(&shared);
    {
        let guard = shared.lock().unwrap();
        assert!(
            !guard.input.is_recording(),
            "manual Start must wait until the hotkey-stopped macro is drained"
        );
        assert!(guard.pending_macro.is_none());
        assert!(
            guard
                .message
                .as_ref()
                .is_some_and(|(text, _, _)| text.contains("Finish or discard")),
            "the refused Start should explain the pending scene"
        );
        assert!(guard.input.has_pending_hotkey_stop());
    }
    {
        let mut guard = shared.lock().unwrap();
        guard.poll_hotkey();
        assert!(guard.pending_macro.is_some());
        assert!(guard.input.recording_blocked());
    }
    let _ = crate::commands::discard_pending_inner(&shared);
    {
        let guard = shared.lock().unwrap();
        assert!(!guard.input.recording_blocked());
        assert!(guard.input.start_recording());
    }
}

/// `start_recording` was the only game-driving mutation without the busy-gate:
/// during a benchmark or replay the scene macro is injected via SendInput, and
/// the recording hook sees injected events too, so a recording started here
/// would capture the replay's synthetic input instead of the user's. The busy
/// gate must refuse — leaving `is_recording()` false and announcing why — the
/// same way every sibling gate does. Before the fix it started a garbage
/// recording on top of the running benchmark/replay.
#[test]
fn start_recording_is_refused_while_a_benchmark_or_replay_is_running() {
    let mut app = epoch_app();
    app.active_run = Some(running_run("Mayhem", vec![sample(0)]));
    let shared = Arc::new(Mutex::new(app));

    let _ = crate::commands::start_recording_inner(&shared);

    let guard = shared.lock().unwrap();
    assert!(
        !guard.input.is_recording(),
        "a recording must not start while a benchmark is running"
    );
    assert!(
        guard
            .message
            .as_ref()
            .is_some_and(|(text, _, _)| text.contains("A benchmark or replay is already running")),
        "the refused Start should explain the busy gate"
    );
}

/// The preview gate checked `active_run`/`is_playing()` but not `suite_active`:
/// between a suite's scenes (the unlocked run-save window, or a checkpoint's
/// wait) both are idle, so a preview started there made `publish_run_save` skip
/// the suite's next scene — and nothing re-triggers the advance, so the suite
/// silently stalls with scenes still queued. The preview must refuse while a
/// suite is active, the same way the A/B queue path does.
#[test]
fn preview_is_refused_while_a_suite_is_active() {
    let mut app = epoch_app();
    app.pending_macro = Some(Macro::default());
    app.suite_active = true;
    let shared = Arc::new(Mutex::new(app));

    let _ = crate::commands::preview_pending_inner(&shared);

    let guard = shared.lock().unwrap();
    assert!(
        !guard.input.is_playing(),
        "a preview must not start while a suite is active"
    );
    assert!(
        guard
            .message
            .as_ref()
            .is_some_and(|(text, _, _)| text.contains("A suite is already running")),
        "the refused preview should explain the suite gate"
    );
}

/// A just-stopped recording is stamped from the selected template — its
/// category/requires — but a name the user already typed is never clobbered.
#[test]
fn pending_macro_is_stamped_from_the_template_but_keeps_a_typed_name() {
    let mut app = epoch_app();
    app.selected_template = Some(1); // "Mayhem"
    app.recording_name = "My Own Name".to_string();
    app.pending_macro = Some(Macro {
        name: String::new(),
        ..Default::default()
    });
    app.apply_selected_template();
    // The typed name survives; category/requires come from the template.
    assert_eq!(app.recording_name, "My Own Name");
    let pending = app.pending_macro.as_ref().unwrap();
    assert_eq!(pending.category, "Mayhem (CPU-heavy, riot+explosives)");
    assert_eq!(pending.requires_mods, vec!["Kerosene".to_string()]);

    // With no typed name, the template's name is stamped instead.
    let mut app2 = epoch_app();
    app2.selected_template = Some(0); // "Fast Highway Driving"
    app2.recording_name = String::new();
    app2.pending_macro = Some(Macro::default());
    app2.apply_selected_template();
    assert_eq!(app2.recording_name, "Fast Highway Driving");
}

// ── Concurrent mutations under the lock ──────────────────────────────────

/// Four threads hammer one `App` behind the state mutex with mixed lifecycle
/// mutations: checkpoint prepare/finish cycles, cancel_checkpoint's epoch bump,
/// suite cancel + settle start, and recording start/stop. Nothing may panic or
/// poison the lock, and the checkpoint epoch counter must still equal the total
/// number of bumps (prepares + cancels) that happened — no lost updates.
#[test]
fn concurrent_lifecycle_mutations_never_panic_poison_or_lose_epoch_bumps() {
    let app = Arc::new(Mutex::new(checkpointed_epoch_app()));
    let prepares = Arc::new(AtomicU64::new(0));
    let cancels = Arc::new(AtomicU64::new(0));
    const ITERATIONS: u64 = 100;

    // T0: checkpoint prepare/finish cycles — each prepare bumps the epoch
    // exactly once (whether or not it returns a plan), so count every call.
    let t0_app = Arc::clone(&app);
    let t0_prepares = Arc::clone(&prepares);
    let t0 = thread::spawn(move || {
        for _ in 0..ITERATIONS {
            let apply = {
                let mut guard = t0_app.lock().unwrap();
                let apply = guard.checkpoint_prepare();
                t0_prepares.fetch_add(1, Ordering::SeqCst);
                if let Some(apply) = &apply {
                    guard.mark_checkpoint_apply_in_flight(apply.epoch);
                }
                apply
            };
            if let Some(apply) = apply {
                let mut guard = t0_app.lock().unwrap();
                guard.checkpoint_finish(apply.epoch, Ok(()));
            }
        }
    });

    // T1: cancel_checkpoint's epoch bump + cleanup — each bumps the epoch.
    let t1_app = Arc::clone(&app);
    let t1_cancels = Arc::clone(&cancels);
    let t1 = thread::spawn(move || {
        for _ in 0..ITERATIONS {
            let mut guard = t1_app.lock().unwrap();
            guard.checkpoint_gen += 1;
            guard.pending_checkpoint_apply = None;
            guard.checkpoint_settle_until = None;
            guard.checkpoint_confirm_pending = false;
            t1_cancels.fetch_add(1, Ordering::SeqCst);
        }
    });

    // T2: suite cancel + settle auto-start — the cancel bumps the epoch.
    let t2_app = Arc::clone(&app);
    let t2_cancels = Arc::clone(&cancels);
    let t2 = thread::spawn(move || {
        for _ in 0..ITERATIONS {
            let mut guard = t2_app.lock().unwrap();
            guard.cancel_suite();
            t2_cancels.fetch_add(1, Ordering::SeqCst);
            guard.settle_complete_start();
        }
    });

    // T3: recording start/stop + hotkey poll — no epoch bumps.
    let t3_app = Arc::clone(&app);
    let t3 = thread::spawn(move || {
        for _ in 0..ITERATIONS {
            let mut guard = t3_app.lock().unwrap();
            if guard.input.start_recording() {
                let _ = guard.input.stop_recording("fuzz".to_string());
            }
            guard.poll_hotkey();
        }
    });

    t0.join().unwrap();
    t1.join().unwrap();
    t2.join().unwrap();
    t3.join().unwrap();

    // The lock is not poisoned (every thread completed without panicking).
    let guard = app.lock().unwrap();
    // Every prepare and every cancel bumped the epoch exactly once; no other
    // operation touches the counter, so the total must match.
    assert_eq!(
        guard.checkpoint_gen,
        prepares.load(Ordering::SeqCst) + cancels.load(Ordering::SeqCst),
        "the epoch counter lost bumps under concurrent mutation"
    );
}
