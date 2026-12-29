#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]

use super::*;
use crate::app::App;
use crate::commands::*;
use std::sync::{Arc, Mutex};

/// A run somebody copied into the folder by hand.
#[test]
fn find_runs_looks_in_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    let store = crate::run_record::RunStore::new(dir.path().join("runs"));
    app.lock().unwrap().run_store = store.clone();
    let before = find_runs_inner(&app).unwrap();
    assert_eq!(before.message.unwrap().text, "No new runs.");
    store.save(&minimal_record("mine"), &[], &[]).unwrap();
    let after = find_runs_inner(&app).unwrap();
    assert_eq!(after.message.unwrap().text, "Found 1 new run.");
    assert!(after.history_rev > before.history_rev);
    // They travel by themselves.
    assert!(after.history.is_empty());
    assert_eq!(app.lock().unwrap().history.len(), 1);
}

/// `repeatability_report_inner` is pure wire-up over `assess_repeatability` —
/// the math itself is covered by `repeatability.rs`'s own tests, so this only
/// checks the command surfaces that computation against `App::history`.
#[test]
fn repeatability_report_surfaces_assess_repeatability_over_history() {
    let app = hermetic_app();
    let mut a = minimal_record("run-1");
    a.scene_macro_hash = "h1".to_string();
    a.stats.avg_fps = 60.0;
    let mut b = minimal_record("run-2");
    b.scene_macro_hash = "h1".to_string();
    b.stats.avg_fps = 64.0;
    let solo = minimal_record("run-3");
    {
        let mut guard = app.lock().unwrap();
        guard.history = Arc::new(vec![a, b, solo]);
    }

    let report = repeatability_report_inner(&app).unwrap();
    assert_eq!(report.groups.len(), 1);
    assert_eq!(report.groups[0].scene_name, "Test Scene");
    assert_eq!(report.groups[0].run_count, 2);
    assert!((report.groups[0].avg_fps.mean - 62.0).abs() < 1e-9);
    // The third, differently-hashed run has no pair -> a single-run scene,
    // not folded into the group above.
    assert_eq!(report.single_run_scenes, 1);
}

/// Regression for the `delete_run_inner` lock split. The delete's
/// `remove_dir_all` and the history rescan that follows used to run under the
/// shared-state lock; the rescan is O(every saved run) and grows unboundedly,
/// so holding the lock across it freezes the telemetry pump and every other
/// command. Mirrors `save_settings_releases_the_lock_during_the_ini_write`: a
/// poller thread tries to acquire the lock while the delete is in flight and
/// counts how often it succeeds.
///
/// `delete` stages no temp file (unlike the ini save), so the marker is
/// different: "the target folder is gone BUT the deleted run is still in
/// `history`". That combination exists ONLY in the post-fix unlocked window —
/// folder deleted, rescan running, history not yet republished. Pre-fix, the
/// folder is removed and `history` refreshed under the SAME lock hold, so the
/// poller can never observe it while holding the lock: it either can't acquire
/// the lock (folder gone, lock still held) or sees `history` already refreshed
/// (target gone). The count therefore stays 0 pre-fix and is >= 1 post-fix —
/// self-gating, with no separate "operation started" flag needed.
///
/// The rescan is widened with many run folders so the poller reliably catches
/// the unlocked window even under the parallel suite's CPU contention (same
/// reasoning as the 30 MiB ini in the settings test).
#[test]
fn delete_run_releases_the_lock_during_the_history_rescan() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    const FOLDERS: usize = 1000;
    const TARGET: &str = "run-0";

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    // One valid run.json template; the id is substituted per folder.
    let template = serde_json::to_string(&minimal_record("__ID__")).unwrap();
    for i in 0..FOLDERS {
        write_run_folder(root, &format!("run-{i}"), &template);
    }

    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.run_store = crate::run_record::RunStore::new(root.to_path_buf());
        guard.refresh_history();
    }
    // Sanity: the target is listed before the delete, so the marker's
    // "still in history" half has something to be true about.
    assert!(app.lock().unwrap().history.iter().any(|r| r.id == TARGET));

    let target_dir = root.join(TARGET);
    let poller_target = target_dir.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let count = Arc::new(AtomicUsize::new(0));
    let (stop2, count2, app2) = (Arc::clone(&stop), Arc::clone(&count), Arc::clone(&app));
    let poller = std::thread::spawn(move || {
        while !stop2.load(Ordering::SeqCst) {
            if let Ok(guard) = app2.try_lock() {
                // Count only while the target folder is gone but the deleted
                // run is still in history — the post-fix unlocked window.
                if !poller_target.exists() && guard.history.iter().any(|r| r.id == TARGET) {
                    count2.fetch_add(1, Ordering::SeqCst);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });

    let result = delete_run_inner(&app, TARGET.to_string());
    stop.store(true, Ordering::SeqCst);
    poller.join().unwrap();

    assert!(result.is_ok(), "delete_run_inner should succeed");
    assert!(
        count.load(Ordering::SeqCst) >= 1,
        "the lock was never observed free while the target folder was gone and \
         the deleted run was still in history — the delete + rescan are still \
         under the lock (the pre-fix behavior this regression pins)"
    );
    // The delete genuinely removed the run and republished history.
    assert!(!target_dir.exists(), "the run folder should be gone");
    let guard = app.lock().unwrap();
    assert!(
        !guard.history.iter().any(|r| r.id == TARGET),
        "the deleted run should be gone from history"
    );
    assert_eq!(guard.history.len(), FOLDERS - 1);
}

/// Reading every saved run takes longer the more there are, and used to happen
/// with the app's state locked each time a benchmark ended: everything stood
/// still. The new one is all that's added.
#[test]
fn a_finished_run_joins_history_without_reading_the_others_again() {
    const FOLDERS: usize = 3;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();

    // One valid run.json template; the id is substituted per folder.
    let template = serde_json::to_string(&minimal_record("__ID__")).unwrap();
    for i in 0..FOLDERS {
        write_run_folder(root, &format!("run-{i}"), &template);
    }

    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.run_store = crate::run_record::RunStore::new(root.to_path_buf());
        guard.refresh_history();
        // Stage a finished run with frame data so the stop produces a save
        // (a sample-less stop returns `None` and never touches History).
        guard.active_run = Some(crate::app::ActiveRun::staged(
            "Test Scene",
            vec![crate::metrics::Snapshot {
                t_ms: 0,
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
            }],
        ));
    }
    // Put there by somebody else. Only reading the folder again finds it.
    write_run_folder(root, "run-later", &template);

    stop_benchmark_inner(&app).unwrap();

    let mut guard = app.lock().unwrap();
    assert_eq!(guard.history.len(), FOLDERS + 1);
    assert!(guard.last_finished_run.is_some());
    // The run itself is really on the disk, next to that one.
    guard.refresh_history();
    assert_eq!(guard.history.len(), FOLDERS + 2);
}

// ── A/B tests: cache on `App`, not a fresh disk read every snapshot ──────

/// Regression for the `ab_tests` cache on `App`. `snapshot()` used to call
/// `app.ab_store.list_with_failures()` fresh on every single command that
/// returns `AppState` (~39 of the 58 commands) — a full directory scan +
/// per-file read/parse of every saved A/B session, unbounded in the number
/// of sessions, same shape `delete_run`'s history rescan had before it was
/// fixed, except hit by the majority of the command surface instead of one
/// delete flow. It's now cached on `App` and only refreshed explicitly
/// (`App::refresh_ab_tests`, called by create/delete), mirroring
/// `history`/`scenes`.
///
/// Proven here by deliberately desyncing the cache from disk: seed
/// `app.ab_tests` with one session, then delete the on-disk `ab-tests` root
/// entirely. A command that merely `mutate`s (no A/B change) and returns a
/// fresh `AppState` must still report the cached session — a live re-read
/// would instead see the now-empty directory and report none.
#[test]
fn snapshot_reads_ab_tests_from_the_cache_not_a_fresh_disk_read() {
    let store_root = tempfile::tempdir().unwrap();
    // Root exists only long enough to construct the store; removed below so
    // a live re-read would find nothing.
    let ab_store = crate::ab_test::AbTestStore::new(store_root.path().to_path_buf());

    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.ab_store = ab_store;
        guard.ab_tests = vec![minimal_ab_test("cached-only")];
        guard.ab_tests_unreadable = 0;
    }
    std::fs::remove_dir_all(store_root.path()).unwrap();

    // Any command that `mutate`s and returns `AppState` exercises `snapshot`;
    // clearing the (already-unset) active A/B tag is the cheapest no-op one.
    let state = clear_active_ab_inner(&app).unwrap();

    assert_eq!(
        state.ab_tests.len(),
        1,
        "snapshot's ab_tests should come from the cache (1 session), not a \
         fresh disk read of the now-empty ab-tests folder (would be 0) — the \
         pre-fix behavior this regression pins"
    );
    assert_eq!(state.ab_tests[0].id, "cached-only");
}

/// Regression for `create_ab_test_inner`/`delete_ab_test_inner` actually
/// calling `App::refresh_ab_tests` (not just trusting a stale or
/// hand-patched cache). Seeds the cache with a placeholder session that
/// does NOT exist on disk before each operation; because `refresh_ab_tests`
/// replaces the cache wholesale from a fresh disk read, the placeholder
/// must vanish from the result either way — present after create would mean
/// the new session was merely appended to the stale cache instead of a real
/// refresh; present after delete would mean the cache was spliced in place
/// instead of re-read.
#[test]
fn create_and_delete_ab_test_refresh_the_cache_from_disk() {
    isolated_config();
    let store_root = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.ab_store = crate::ab_test::AbTestStore::new(store_root.path().to_path_buf());
        guard.scenes = vec![(
            std::path::PathBuf::from("scene.vmacro.json"),
            crate::input_macro::Macro {
                name: "Downtown Drive".to_string(),
                ..Default::default()
            },
        )];
        // A placeholder the cache claims exists, but that was never saved —
        // a real refresh must drop it.
        guard.ab_tests = vec![minimal_ab_test("stale-placeholder")];
    }

    let state = create_ab_test_inner(
        &app,
        0,
        crate::ab_test::AbAxis::Custom,
        vec![crate::commands::AbArmInput {
            arm_id: "a".to_string(),
            label: "Build A".to_string(),
        }],
        "a".to_string(),
        1,
        None,
    )
    .unwrap();
    assert_eq!(
        state.ab_tests.len(),
        1,
        "create should refresh the cache from disk (dropping the stale \
         placeholder), not append onto it"
    );
    assert_ne!(state.ab_tests[0].id, "stale-placeholder");
    let created_id = state.ab_tests[0].id.clone();

    // Re-seed a different placeholder before the delete, so the same
    // discriminator applies to it too.
    {
        let mut guard = app.lock().unwrap();
        guard.ab_tests.push(minimal_ab_test("stale-placeholder-2"));
    }
    let state = delete_ab_test_inner(&app, created_id).unwrap();
    assert!(
        state.ab_tests.is_empty(),
        "delete should refresh the cache from disk (dropping the stale \
         placeholder and the deleted session), not splice the cache in \
         place: got {:?}",
        state.ab_tests
    );
}

// ── Capture vehicle: lock release across the file read ──────────────────

/// Regression for the `capture_vehicle_inner` lock split. The whole command
/// used to run inside one `mutate`, holding the shared-state lock across the
/// `last_spawn.json` read+parse — the same lock-held-over-real-I/O shape as
/// `delete_run_inner`'s rescan and `save_settings_inner`'s ini write, just on
/// a file that's normally small and fast. Its two siblings,
/// `capture_position_inner`/`capture_weapon_inner`, already use the
/// extract-then-unlocked-then-mutate split; this pins `capture_vehicle_inner`
/// onto the same pattern. Mirrors those two tests: a poller thread tries to
/// acquire the lock while the capture runs and counts how often it succeeds.
///
/// `last_spawn.json` is padded wide here so the read+parse takes long enough
/// for a 1ms-interval poller to reliably catch the unlocked window even under
/// the parallel suite's CPU contention (same reasoning as the 30 MiB
/// settings.ini / 1000-folder history rescan in the sibling tests). Unlike
/// those two, there's no natural "operation half-done" marker to gate on —
/// the whole call is one read-then-apply — so the discriminator is simply
/// whether the lock was ever observed free at all while the call was in
/// flight: pre-fix it's held for the entire call (count stays 0), post-fix
/// it's free during the read (count >= 1).
#[test]
fn capture_vehicle_releases_the_lock_during_the_file_read() {
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let addon_dir = dir.path().to_path_buf();
    let padding = "x".repeat(60 * 1024 * 1024);
    let json = format!(r#"{{"vehicle_model_key": 424242, "padding": "{padding}"}}"#);
    std::fs::write(addon_dir.join("last_spawn.json"), json).unwrap();

    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.kerosene_addon_dir = Some(addon_dir);
        guard.pending_macro = Some(crate::input_macro::Macro::default());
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
            if app2.try_lock().is_ok() {
                count2.fetch_add(1, Ordering::SeqCst);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });

    barrier.wait();
    let result = capture_vehicle_inner(&app);
    stop.store(true, Ordering::SeqCst);
    poller.join().unwrap();

    assert!(result.is_ok(), "capture_vehicle_inner should succeed");
    assert!(
        count.load(Ordering::SeqCst) >= 1,
        "the lock was never observed free while the last_spawn.json read was \
         in flight — the whole command still runs under one lock hold (the \
         pre-fix behavior this regression pins)"
    );
    let guard = app.lock().unwrap();
    assert_eq!(
        guard
            .pending_macro
            .as_ref()
            .unwrap()
            .scene_state
            .as_ref()
            .unwrap()
            .vehicle_model_key,
        Some(424242)
    );
}

// ── Scene content hash: cached, not recomputed every snapshot ────────────

/// Regression for `Macro::content_hash`'s memoization. `commands.rs`'s
/// `snapshot()` calls it for every scene on every single command dispatch
/// (A/B fairness and the Compare view read it) — before the fix that was a
/// fresh blake3 hash of the whole event list every time, unbounded in a
/// scene's event count, paid by the majority of the command surface instead
/// of just the handful of places that actually need a fresh hash.
///
/// Proven here the same way the `ab_tests` cache regression above desyncs its
/// cache from its source: seed a scene's `content_hash_cache` directly with a
/// value that does NOT match its actual events, then ask for a fresh
/// `AppState`. A live recompute would report the real hash of the (single,
/// trivial) event; the cache being honored instead means the stale seeded
/// value comes back unchanged.
#[test]
fn snapshot_reads_scene_content_hash_from_the_cache_not_a_recompute() {
    let app = hermetic_app();
    let scene = crate::input_macro::Macro {
        name: "Beach Patrol".to_string(),
        duration_ms: 1000,
        events: vec![crate::input_macro::TimedEvent {
            t_ms: 0,
            kind: serde_json::from_str(r#"{"KeyDown":"w"}"#).unwrap(),
        }],
        ..Default::default()
    };
    // Desync: seed the cache with a value its one real event could never hash
    // to, so a live recompute and a cache read are unmistakably distinguishable.
    scene
        .content_hash_cache
        .set("deliberately-stale-cached-hash".to_string())
        .unwrap();
    {
        let mut guard = app.lock().unwrap();
        guard
            .scenes
            .push((std::path::PathBuf::from("scene.vmacro.json"), scene));
    }

    let state = get_state_inner(&app).unwrap();

    assert_eq!(
        state.scenes[0].content_hash, "deliberately-stale-cached-hash",
        "snapshot must read the memoized hash, not recompute it fresh — a \
         live recompute would have overwritten the deliberately wrong seeded \
         value with the event's real hash"
    );
}

// ── Baseline watch: pin / replace / delete ───────────────────────────────

/// `set_baseline_inner` stamps a watch from the run record and publishes it:
/// the watch lands on disk AND in the refreshed cache. Guards the
/// locked/unlocked/locked split — a missing phase-3 `refresh_watches` would
/// leave the cache empty even though `watch.json` was written.
#[test]
fn set_baseline_pins_a_watch_and_publishes_it() {
    let (app, _dir) = seed_watch_app("run-0");
    let state = set_baseline_inner(
        &app,
        "run-0".to_string(),
        Some("after driver 566.36".to_string()),
    )
    .unwrap();

    assert_eq!(
        state.watches.len(),
        1,
        "the watch must be published to the cache"
    );
    let watch = &state.watches[0];
    assert_eq!(watch.baseline_run_id, "run-0");
    assert_eq!(watch.scene_name, "Test Scene");
    assert_eq!(watch.note.as_deref(), Some("after driver 566.36"));
    // The pin notify fired (phase 3), so the user sees it landed.
    assert!(state.message.is_some(), "pinning should notify");
}

/// One watch per scene: pinning a run of the SAME scene (name + hash) replaces
/// the existing watch instead of stacking a second one. The old watch's folder
/// is deleted off disk (phase 2, unlocked); the cache ends with exactly one
/// watch (phase 3's refresh).
#[test]
fn set_baseline_replaces_an_existing_watch_for_the_same_scene() {
    let (app, dir) = seed_watch_app("run-0");
    // Seed an existing watch for the same scene (name + empty hash, matching
    // minimal_record) under a distinct id, so the replace filter matches it.
    let existing_id = "2020-01-01_000000_test-scene".to_string();
    {
        let mut guard = app.lock().unwrap();
        let existing = crate::watch::Watch {
            id: existing_id.clone(),
            scene_name: "Test Scene".to_string(),
            scene_macro_hash: String::new(),
            scene_fingerprint: String::new(),
            baseline_run_id: "old-run".to_string(),
            created_at: "2020-01-01T00:00:00-05:00".to_string(),
            note: None,
        };
        guard.watch_store.save(&existing).unwrap();
        guard.refresh_watches();
    }
    assert_eq!(app.lock().unwrap().watches.len(), 1);

    set_baseline_inner(&app, "run-0".to_string(), None).unwrap();

    let guard = app.lock().unwrap();
    assert_eq!(
        guard.watches.len(),
        1,
        "the same-scene watch must be replaced, not stacked"
    );
    assert_eq!(guard.watches[0].baseline_run_id, "run-0");
    assert!(
        !dir.path().join("watches").join(&existing_id).exists(),
        "the replaced watch's folder should be gone from disk"
    );
}

/// `delete_baseline_inner` removes the watch folder (phase 2, unlocked) and
/// republishes the cache (phase 3's `refresh_watches`). A missing refresh would
/// leave a stale watch in the cache after the folder is gone.
#[test]
fn delete_baseline_removes_the_watch_and_publishes_it() {
    let (app, dir) = seed_watch_app("run-0");
    let state = set_baseline_inner(&app, "run-0".to_string(), None).unwrap();
    let watch_id = state.watches[0].id.clone();

    let state = delete_baseline_inner(&app, watch_id.clone()).unwrap();
    assert!(
        state.watches.is_empty(),
        "the watch must be gone from the cache"
    );
    assert!(
        !dir.path().join("watches").join(&watch_id).exists(),
        "the watch folder should be gone from disk"
    );
}

// ── Create A/B session: lock release across the session save ─────────────

/// Regression for the `create_ab_test_inner` lock split. The session save
/// (`AbTestStore::save` → serialize + temp/rename of `ab.json`) used to run
/// under the shared-state lock; the split moves it off the lock (phase 2),
/// mirroring `save_settings_inner`'s ini write. A poller thread tries to
/// acquire the lock while the save is in flight and counts how often it
/// succeeds.
///
/// The marker is "the store root holds more session folders than the cache
/// lists": true ONLY between the save creating the folder and phase 3's
/// `refresh_ab_tests` republishing the cache. Pre-fix the save and the refresh
/// ran under the SAME lock hold, so the poller can never observe that window
/// while holding the lock (count stays 0); post-fix the save runs unlocked, so
/// the poller sees the folder on disk with a stale cache (count >= 1). The
/// marker also gates out the pre-create window (folder count == cache count)
/// that a bare lock-free check would count in both versions.
///
/// The save is widened with a large settings snapshot so the poller reliably
/// catches the unlocked window under the parallel suite's CPU contention (same
/// reasoning as the 30 MiB ini / 60 MiB last_spawn.json in the sibling tests).
#[test]
fn create_ab_test_releases_the_lock_during_the_session_save() {
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();

    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.ab_store = crate::ab_test::AbTestStore::new(root.clone());
        guard.scenes = vec![(
            std::path::PathBuf::from("scene.vmacro.json"),
            crate::input_macro::Macro {
                name: "Downtown Drive".to_string(),
                ..Default::default()
            },
        )];
        // A large settings snapshot widens the unlocked save window.
        guard
            .settings_values
            .insert("padding".to_string(), "x".repeat(20 * 1024 * 1024));
    }

    let stop = Arc::new(AtomicBool::new(false));
    let count = Arc::new(AtomicUsize::new(0));
    let barrier = Arc::new(Barrier::new(2));
    let (stop2, count2, barrier2, app2, root2) = (
        Arc::clone(&stop),
        Arc::clone(&count),
        Arc::clone(&barrier),
        Arc::clone(&app),
        root.clone(),
    );
    let poller = std::thread::spawn(move || {
        barrier2.wait();
        while !stop2.load(Ordering::SeqCst) {
            if let Ok(guard) = app2.try_lock() {
                let on_disk = std::fs::read_dir(&root2)
                    .map(|entries| {
                        entries
                            .filter_map(|e| e.ok())
                            .filter(|e| e.path().is_dir())
                            .count()
                    })
                    .unwrap_or(0);
                if on_disk > guard.ab_tests.len() {
                    count2.fetch_add(1, Ordering::SeqCst);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });

    barrier.wait();
    let result = create_ab_test_inner(
        &app,
        0,
        crate::ab_test::AbAxis::Custom,
        vec![crate::commands::AbArmInput {
            arm_id: "a".to_string(),
            label: "Build A".to_string(),
        }],
        "a".to_string(),
        1,
        None,
    );
    stop.store(true, Ordering::SeqCst);
    poller.join().unwrap();

    assert!(result.is_ok(), "create_ab_test_inner should succeed");
    assert!(
        count.load(Ordering::SeqCst) >= 1,
        "the lock was never observed free while the session save was in flight \
         — the save is still under the lock (the pre-fix behavior this \
         regression pins)"
    );
    // The session genuinely landed on disk and in the cache.
    let guard = app.lock().unwrap();
    assert_eq!(guard.ab_tests.len(), 1);
}

// ── Route drive (Phase 3b) ───────────────────────────────────────────────
