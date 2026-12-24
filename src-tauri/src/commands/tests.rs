//! Tests for the command surface.
//!
//! Each command is split into an `_inner` function (taking `&SharedApp`) and a
//! thin `#[tauri::command]` wrapper. These tests call the inner functions
//! directly, bypassing the Tauri runtime, and assert the returned [`AppState`]
//! actually reflects the mutation — not merely that the call returned `Ok`.
//!
//! The `App` is built hermetically from `app.rs`'s shared `epoch_app` test
//! builder so no test pays for `App::new`'s startup side effects (config load,
//! hardware/GPU probe, process enumeration) or reads a stale config from a real
//! run. Commands that persist point the config at an isolated temp file (see
//! [`crate::app_config::set_test_config_path`]) so nothing is written next to
//! the test binary.

#![allow(clippy::unwrap_used)]

use crate::app::App;
use crate::commands::*;
use std::sync::{Arc, Mutex};

/// A hermetic `App` behind the shared-state mutex, built from `app.rs`'s
/// shared `epoch_app` test builder so it skips `App::new`'s startup side
/// effects. The builder is compile-checked against `App`'s fields, so a field
/// added or removed fails the build rather than drifting silently.
pub(crate) fn hermetic_app() -> Arc<Mutex<App>> {
    Arc::new(Mutex::new(crate::app::epoch_app()))
}

/// Point the config (and the location-confirmations store) at isolated temp
/// files for commands that persist, so the write lands outside the test
/// binary's directory. Set once per test binary (the first caller's path
/// wins); every persisting test shares those files.
fn isolated_config() {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("vicebench-cmd-tests-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    crate::app_config::set_test_config_path(dir.join("vicebench-config.json"));
    crate::location_confirmations::set_test_store_path(
        dir.join("vicebench-confirmed-locations.json"),
    );
}

// ── Selection ────────────────────────────────────────────────────────────

#[test]
fn select_scene_moves_the_selection() {
    let app = hermetic_app();
    let state = select_scene_inner(&app, Some(2)).unwrap();
    assert_eq!(state.selected_scene, Some(2));
    // The mutation stuck in the shared state, not just the snapshot.
    assert_eq!(app.lock().unwrap().selected_scene, Some(2));
}

#[test]
fn select_template_moves_the_selection() {
    let app = hermetic_app();
    let state = select_template_inner(&app, Some(1)).unwrap();
    assert_eq!(state.selected_template, Some(1));
    assert_eq!(app.lock().unwrap().selected_template, Some(1));
}

// ── Scene rename ─────────────────────────────────────────────────────────

/// Capitals and spaces can change without the file being another one.
#[test]
fn rename_scene_allows_a_different_spelling_of_the_same_name() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    let scene = crate::input_macro::Macro {
        name: "beach patrol".to_string(),
        ..Default::default()
    };
    scene.save(dir.path()).unwrap();
    {
        let mut guard = app.lock().unwrap();
        guard.config.scenes_dir = dir.path().to_path_buf();
        guard.refresh_scenes();
    }
    for (old, new) in [
        ("beach patrol", "Beach Patrol"),
        ("Beach Patrol", "Beach_Patrol"),
    ] {
        rename_scene_inner(&app, old.to_string(), new.to_string()).unwrap();
        let guard = app.lock().unwrap();
        assert_eq!(guard.scenes.len(), 1);
        assert_eq!(guard.scenes[0].1.name, new);
    }
}

/// Renaming rewrites the scene JSON at its old path before moving the file
/// to the new name. That rewrite must go through temp+rename: a blocked temp
/// write fails without corrupting the original scene (old path still holds the
/// old JSON under the old name). Before the fix the direct write succeeded,
/// overwrote the original and renamed it, so the error assertion fails.
#[test]
fn rename_scene_preserves_the_original_when_the_atomic_write_fails() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    let old = crate::input_macro::Macro {
        name: "Old Name".to_string(),
        duration_ms: 1200,
        ..Default::default()
    };
    old.save(dir.path()).unwrap();
    {
        let mut guard = app.lock().unwrap();
        guard.config.scenes_dir = dir.path().to_path_buf();
        guard.refresh_scenes();
    }
    assert_eq!(app.lock().unwrap().scenes.len(), 1);

    let old_path = dir.path().join("Old_Name.vmacro.json");
    let new_path = dir.path().join("New_Name.vmacro.json");
    let tmp_blocker = dir.path().join("Old_Name.vmacro.json.tmp");
    std::fs::create_dir_all(&tmp_blocker).unwrap();

    let err = match rename_scene_inner(&app, "Old Name".to_string(), "New Name".to_string()) {
        Err(e) => e,
        Ok(_) => panic!("rename must fail when its temp file can't be written"),
    };
    assert!(!err.is_empty());
    assert!(old_path.is_file(), "old scene file must remain at its path");
    assert_eq!(
        crate::input_macro::Macro::load(&old_path).unwrap().name,
        "Old Name"
    );
    assert!(
        !new_path.exists(),
        "failed rename must not create the new file"
    );
    assert_eq!(app.lock().unwrap().scenes.len(), 1);

    // Once the blocker is gone the rename succeeds and the new name sticks.
    std::fs::remove_dir_all(&tmp_blocker).unwrap();
    rename_scene_inner(&app, "Old Name".to_string(), "New Name".to_string()).unwrap();
    assert!(!old_path.exists());
    assert_eq!(
        crate::input_macro::Macro::load(&new_path).unwrap().name,
        "New Name"
    );
}

// ── Scene deletion ───────────────────────────────────────────────────────

#[test]
fn delete_scene_out_of_range_is_a_silent_noop() {
    let app = hermetic_app();
    // A stale snapshot's index (scene deleted elsewhere) must not error and must
    // not change the list — the frontend just re-renders. (Pinned by the
    // demo-parity contract.)
    let state = delete_scene_inner(&app, 5).unwrap();
    assert!(state.scenes.is_empty());
    assert!(app.lock().unwrap().scenes.is_empty());
}

#[test]
fn delete_scene_reports_a_failed_file_removal() {
    let app = hermetic_app();
    // A scene whose file is gone: the removal fails, so the command must report
    // it rather than silently doing nothing (the old `is_ok()` swallow).
    app.lock().unwrap().scenes.push((
        std::path::PathBuf::from("no/such/scene.vmacro.json"),
        crate::input_macro::Macro {
            on_foot: false,
            drive_style: Default::default(),
            name: "Ghost".to_string(),
            created_at: String::new(),
            duration_ms: 0,
            events: vec![],
            creator_settings: None,
            created_on: None,
            scene_state: None,
            starting_checkpoint: String::new(),
            requires_mods: vec![],
            category: String::new(),
            reference: false,
            waypoints: vec![],
            cam_waypoints: vec![],
            cam_ease_override: None,
            start_vehicle: None,
            imported: false,
            content_hash_cache: Default::default(),
            fingerprint_cache: Default::default(),
        },
    ));
    let err = match delete_scene_inner(&app, 0) {
        Err(e) => e,
        Ok(_) => panic!("expected a failed delete to report an error"),
    };
    assert!(err.contains("Couldn't delete"), "unexpected error: {err}");
    // The scene stays in the list since its file was never removed.
    assert_eq!(app.lock().unwrap().scenes.len(), 1);
}

// ── Scene save/import collision guard ────────────────────────────────────

/// `sanitize_filename` maps distinct names to one stem ("Beach Patrol" and
/// "Beach_Patrol" both → "Beach_Patrol"), so saving a second scene whose name
/// sanitizes onto an existing scene's file would silently replace it. The
/// guard must refuse, keep the pending scene so the user can rename and retry,
/// and leave the existing scene untouched. Before the fix the second save
/// overwrote the first scene's file with no error.
#[test]
fn save_refuses_a_name_that_sanitizes_onto_an_existing_scene() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.scenes_dir = dir.path().to_path_buf();
        guard.refresh_scenes();
    }

    // First scene: "Beach Patrol" → Beach_Patrol.vmacro.json.
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro {
        name: "Beach Patrol".to_string(),
        ..Default::default()
    });
    save_scene_inner(
        &app,
        "Beach Patrol".to_string(),
        String::new(),
        String::new(),
        vec![],
        None,
    )
    .unwrap();
    let first = dir.path().join("Beach_Patrol.vmacro.json");
    assert!(first.is_file(), "the first save must land on disk");
    assert_eq!(
        crate::input_macro::Macro::load(&first).unwrap().name,
        "Beach Patrol"
    );

    // Second scene: "Beach_Patrol" sanitizes to the same file — refused.
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro {
        name: "Beach_Patrol".to_string(),
        ..Default::default()
    });
    let state = save_scene_inner(
        &app,
        "Beach_Patrol".to_string(),
        String::new(),
        String::new(),
        vec![],
        None,
    )
    .unwrap();
    let msg = state
        .message
        .expect("a collision must report an error toast");
    assert_eq!(msg.kind, crate::app::MessageKind::Error);
    assert!(
        msg.text.contains("already exists"),
        "unexpected message: {}",
        msg.text
    );
    // The pending scene survives so the user can rename and retry.
    {
        let guard = app.lock().unwrap();
        assert!(
            guard.pending_macro.is_some(),
            "a refused save keeps the pending scene"
        );
        assert_eq!(guard.scenes.len(), 1);
    }
    // The existing scene is untouched.
    assert_eq!(
        crate::input_macro::Macro::load(&first).unwrap().name,
        "Beach Patrol"
    );

    // A dot variant sanitizes to the same stem — also refused.
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro {
        name: "Beach.Patrol".to_string(),
        ..Default::default()
    });
    let state = save_scene_inner(
        &app,
        "Beach.Patrol".to_string(),
        String::new(),
        String::new(),
        vec![],
        None,
    )
    .unwrap();
    assert_eq!(
        state
            .message
            .expect("a collision must report an error toast")
            .kind,
        crate::app::MessageKind::Error
    );
    assert_eq!(
        crate::input_macro::Macro::load(&first).unwrap().name,
        "Beach Patrol"
    );
}

/// The guard must not break the legitimate re-save: a scene saved again under
/// its own name overwrites its own file (duration/events change) and the list
/// stays at one entry.
#[test]
fn save_allows_resaving_a_scene_under_its_own_name() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.scenes_dir = dir.path().to_path_buf();
        guard.refresh_scenes();
    }

    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro {
        name: "Beach Patrol".to_string(),
        duration_ms: 1000,
        ..Default::default()
    });
    save_scene_inner(
        &app,
        "Beach Patrol".to_string(),
        String::new(),
        String::new(),
        vec![],
        None,
    )
    .unwrap();
    let path = dir.path().join("Beach_Patrol.vmacro.json");
    assert_eq!(
        crate::input_macro::Macro::load(&path).unwrap().duration_ms,
        1000
    );

    // Re-record the same name with a longer duration: must overwrite, not refuse.
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro {
        name: "Beach Patrol".to_string(),
        duration_ms: 5000,
        ..Default::default()
    });
    let state = save_scene_inner(
        &app,
        "Beach Patrol".to_string(),
        String::new(),
        String::new(),
        vec![],
        None,
    )
    .unwrap();
    assert_eq!(
        state.message.expect("a re-save must report success").kind,
        crate::app::MessageKind::Info
    );
    assert_eq!(
        crate::input_macro::Macro::load(&path).unwrap().duration_ms,
        5000
    );
    assert_eq!(app.lock().unwrap().scenes.len(), 1);
}

/// The scene list is ordered newest-first, so saving a new scene inserts it at
/// the TOP and shifts every existing index down by one. `selected_scene` must
/// follow the same scene (re-resolved by file path), not silently land on a
/// different one. Before the fix the selection kept its old index and the
/// highlight jumped to whatever scene shifted into it.
#[test]
fn saving_a_scene_keeps_the_selection_on_the_same_scene() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.scenes_dir = dir.path().to_path_buf();
    }
    // Two existing scenes with explicit timestamps (well in the past, so the
    // freshly-saved one — created_at = now — always sorts above them):
    // "Newer" (2020-01-02) then "Older" (2020-01-01), newest first.
    crate::input_macro::Macro {
        name: "Older".to_string(),
        created_at: "2020-01-01T00:00:00Z".to_string(),
        ..Default::default()
    }
    .save(dir.path())
    .unwrap();
    crate::input_macro::Macro {
        name: "Newer".to_string(),
        created_at: "2020-01-02T00:00:00Z".to_string(),
        ..Default::default()
    }
    .save(dir.path())
    .unwrap();
    {
        let mut guard = app.lock().unwrap();
        guard.refresh_scenes();
        assert_eq!(guard.scenes.len(), 2);
        assert_eq!(guard.scenes[0].1.name, "Newer");
        assert_eq!(guard.scenes[1].1.name, "Older");
    }
    // Select "Older" at index 1.
    select_scene_inner(&app, Some(1)).unwrap();

    // Save a third scene: it sorts to the top, shifting "Older" to index 2.
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro {
        name: "Fresh".to_string(),
        ..Default::default()
    });
    save_scene_inner(
        &app,
        "Fresh".to_string(),
        String::new(),
        String::new(),
        vec![],
        None,
    )
    .unwrap();

    let guard = app.lock().unwrap();
    let sel = guard
        .selected_scene
        .expect("the selection must survive the save");
    assert_eq!(
        guard.scenes[sel].1.name, "Older",
        "the selection must stay on the same scene, not the one that shifted into its old index"
    );
}

/// `save_scene` carries the pending card's category/checkpoint/requires drafts
/// in the ONE call (the blur-commit setters are gone), so the saved scene holds
/// exactly what the card showed — not whatever the pending macro still held
/// from before the user edited the fields.
#[test]
fn save_scene_persists_the_bundled_draft_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.scenes_dir = dir.path().to_path_buf();
        guard.refresh_scenes();
    }
    // The pending macro holds STALE metadata from before the card was edited.
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro {
        name: "Beach Patrol".to_string(),
        category: "Stale".to_string(),
        starting_checkpoint: "Stale checkpoint".to_string(),
        requires_mods: vec!["Stale".to_string()],
        ..Default::default()
    });
    // The save call carries the FRESH drafts — they must replace the stale ones.
    let state = save_scene_inner(
        &app,
        "Beach Patrol".to_string(),
        "Driving".to_string(),
        "Highway bookmark".to_string(),
        vec!["Kerosene".to_string()],
        None,
    )
    .unwrap();
    assert_eq!(
        state.message.expect("a save must report success").kind,
        crate::app::MessageKind::Info
    );
    let saved =
        crate::input_macro::Macro::load(&dir.path().join("Beach_Patrol.vmacro.json")).unwrap();
    assert_eq!(saved.category, "Driving");
    assert_eq!(saved.starting_checkpoint, "Highway bookmark");
    assert_eq!(saved.requires_mods, vec!["Kerosene".to_string()]);
}

// ── Save scene: creator-settings capture off the lock ───────────────────

/// Regression for the `save_scene_inner` lock split. The creator-settings
/// capture it added reads `settings.ini` — real file I/O with the same
/// lock-held-over-I/O shape as `save_settings_inner`'s ini write and
/// `capture_vehicle_inner`'s file read. Before the fix the whole save ran
/// inside one `mutate`, holding the shared lock across that read; this pins
/// it onto the extract-then-unlocked-then-mutate split.
///
/// Mirrors `save_settings_releases_the_lock_during_the_ini_write`: a big
/// existing `settings.ini` widens the read window so a 1ms-interval poller
/// reliably observes the lock free mid-read even under the parallel suite's
/// CPU contention. Pre-fix the lock is held for the entire call (count stays
/// 0); post-fix it's free while the capture reads the file (count >= 1).
#[test]
fn save_scene_releases_the_lock_during_the_settings_capture() {
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    let scenes_dir = tempfile::tempdir().unwrap();
    let ini_dir = tempfile::tempdir().unwrap();
    let ini_path = ini_dir.path().join("settings.ini");
    let filler_line = format!("# {}", "0123456789abcdef".repeat(12));
    let mut content = String::with_capacity(30 * 1024 * 1024);
    while content.len() < 30 * 1024 * 1024 {
        content.push_str(&filler_line);
        content.push('\n');
    }
    std::fs::write(&ini_path, content).unwrap();

    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.scenes_dir = scenes_dir.path().to_path_buf();
        guard.config.runner = Some(crate::runner::LayerId::VODKA);
        guard.config.settings_ini_override = Some(ini_path.clone());
        guard.refresh_scenes();
        guard.pending_macro = Some(crate::input_macro::Macro {
            name: "Beach Patrol".to_string(),
            ..Default::default()
        });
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
    let state = save_scene_inner(
        &app,
        "Beach Patrol".to_string(),
        String::new(),
        String::new(),
        vec![],
        None,
    );
    stop.store(true, Ordering::SeqCst);
    poller.join().unwrap();

    let state = state.unwrap();
    assert!(
        count.load(Ordering::SeqCst) >= 1,
        "the lock was never observed free while the settings.ini capture was \
         in flight — the whole save still runs under one lock hold (the \
         pre-fix behavior this regression pins)"
    );
    assert_eq!(
        state.message.expect("a save must report success").kind,
        crate::app::MessageKind::Info
    );
    let saved =
        crate::input_macro::Macro::load(&scenes_dir.path().join("Beach_Patrol.vmacro.json"))
            .unwrap();
    assert!(
        saved.creator_settings.is_some(),
        "the captured settings must still land on the saved scene"
    );
}

/// `capture_scene_state` bundles position/weapon/vehicle/wanted level into one
/// call. With both plugin dirs unset, no plugin I/O runs: position skips
/// silently (exactly like the single `capture_position`), while weapon,
/// vehicle, and wanted level warn with the same "Set one in App settings."
/// text their singles give. The bundle joins the per-part messages into one
/// notify (notify is a single slot).
#[test]
fn capture_scene_state_warns_per_part_when_the_dirs_are_unset() {
    let app = hermetic_app();
    // A pending scene so the captures have somewhere to land (the notify fires
    // regardless, but this mirrors the real flow).
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro {
        name: "Beach Patrol".to_string(),
        ..Default::default()
    });
    let state = capture_scene_state_inner(&app).unwrap();
    let msg = state.message.expect("the bundle must report something");
    // Warn (weapon/vehicle/wanted-level unset-dir), not Error or Info.
    assert_eq!(msg.kind, crate::app::MessageKind::Warn);
    // Weapon + vehicle + wanted level warns, each with its exact unset-dir text.
    assert!(
        msg.text
            .contains("Can't capture weapon — no ViceHook plugin folder configured"),
        "unexpected message: {}",
        msg.text
    );
    assert!(
        msg.text
            .contains("Can't capture vehicle — no Kerosene addon folder configured"),
        "unexpected message: {}",
        msg.text
    );
    assert!(
        msg.text
            .contains("Can't capture wanted level — no ViceHook plugin folder configured"),
        "unexpected message: {}",
        msg.text
    );
    // Position is silent — no position message at all (mirrors capture_position).
    assert!(
        !msg.text.contains("osition"),
        "position must skip silently: {}",
        msg.text
    );
}

/// The happy path, with only the ViceHook dir configured (no Kerosene addon
/// dir): position, weapon, and wanted level all land on the pending scene in
/// one `capture_scene_state` call, while vehicle still warns for its missing
/// dir — the bundle's wanted-level part behaves exactly like the dedicated
/// `capture_wanted_level` command's happy path.
#[test]
fn capture_scene_state_captures_wanted_level_alongside_position_and_weapon() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    app.lock().unwrap().config.vicehook_plugin_dir = Some(dir.path().to_path_buf());
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro {
        name: "Beach Patrol".to_string(),
        ..Default::default()
    });

    // Three round trips in sequence: get_position, get_weapon, get_wanted_level.
    // Each fake-plugin round answers with a payload carrying all three fields —
    // `send_command` only reads the field its caller asks for, so one shared
    // result is simpler than tracking which round is which.
    let plugin = crate::vicehook_plugin::fake_plugin(
        dir.path().to_path_buf(),
        3,
        r#"{"ok":true,"x":1.0,"y":2.0,"z":3.0,"heading":90.0,"weapon_hash":111,"wanted_level":2}"#,
    );
    let state = capture_scene_state_inner(&app).unwrap();
    plugin.join().unwrap();

    let msg = state.message.expect("the bundle must report something");
    assert_eq!(
        msg.kind,
        crate::app::MessageKind::Warn,
        "vehicle still warns: {}",
        msg.text
    );
    assert!(
        msg.text.contains("Wanted level captured."),
        "unexpected message: {}",
        msg.text
    );
    let scene_state = app
        .lock()
        .unwrap()
        .pending_macro
        .as_ref()
        .unwrap()
        .scene_state
        .clone()
        .expect("scene state must exist after capture");
    assert_eq!(scene_state.captured_wanted_level, Some(2));
    assert_eq!(scene_state.weapon_hash, Some(111));
}

/// `capture_wanted_level` with no plugin dir configured warns the same way
/// `capture_weapon` does for its own missing dir, and performs no plugin I/O.
#[test]
fn capture_wanted_level_warns_with_no_plugin_dir_configured() {
    let app = hermetic_app();
    let state = capture_wanted_level_inner(&app).unwrap();
    let msg = state.message.expect("should warn about the missing dir");
    assert_eq!(msg.kind, crate::app::MessageKind::Warn);
    assert!(
        msg.text
            .contains("Can't capture wanted level — no ViceHook plugin folder configured"),
        "unexpected message: {}",
        msg.text
    );
}

/// The happy path: a real plugin round-trip reports the player's current
/// stars, which land on the pending scene's `captured_wanted_level`.
#[test]
fn capture_wanted_level_reads_stars_onto_the_pending_scene() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    app.lock().unwrap().config.vicehook_plugin_dir = Some(dir.path().to_path_buf());
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro {
        name: "Beach Patrol".to_string(),
        ..Default::default()
    });

    let plugin = crate::vicehook_plugin::fake_plugin(
        dir.path().to_path_buf(),
        1,
        r#"{"ok":true,"wanted_level":3}"#,
    );
    let state = capture_wanted_level_inner(&app).unwrap();
    plugin.join().unwrap();

    let msg = state.message.expect("should confirm the capture");
    assert_eq!(msg.kind, crate::app::MessageKind::Info);
    assert!(msg.text.contains("Wanted level captured"));
    let guard = app.lock().unwrap();
    assert_eq!(
        guard
            .pending_macro
            .as_ref()
            .unwrap()
            .scene_state
            .as_ref()
            .unwrap()
            .captured_wanted_level,
        Some(3)
    );
}

/// When the template scenes are missing but a bundled reference pack exists,
/// the suite command installs the pack first (file I/O off the lock), refreshes
/// the scene list, and only then queues — so a fresh install can run the suite
/// without the user recording the three scenes by hand. The first pack scene
/// carries a starting checkpoint, so the suite arms the gate and stays active
/// instead of giving up on a blind start. An empty/absent pack degrades to the refusal warn instead.
#[test]
fn queue_reference_suite_installs_a_missing_pack_before_queueing() {
    let scenes_dir = tempfile::tempdir().unwrap();
    let pack_dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    app.lock().unwrap().monitor.set_attached_for_test(true);
    {
        let mut guard = app.lock().unwrap();
        guard.config.scenes_dir = scenes_dir.path().to_path_buf();
        // Absolute, so `reference_pack_dir()` resolves straight to it.
        guard.config.reference_scenes_dir = pack_dir.path().to_path_buf();
        guard.refresh_scenes(); // empty scenes dir — all three templates missing
    }
    // Bundle the three template scenes into the pack; the first declares a
    // starting checkpoint so the suite arms the gate instead of starting blind.
    for (i, tpl) in crate::scene_templates::SCENE_TEMPLATES.iter().enumerate() {
        let mut scene = crate::input_macro::Macro {
            name: tpl.name.to_string(),
            ..Default::default()
        };
        if i == 0 {
            scene.starting_checkpoint = "Highway bookmark".to_string();
        }
        scene.save(pack_dir.path()).unwrap();
    }

    let state = queue_reference_suite_inner(&app).unwrap();

    // The pack landed in the user's scenes dir and the list refreshed.
    assert_eq!(app.lock().unwrap().scenes.len(), 3);
    // The suite queued and stayed active (the checkpointed first scene armed
    // the gate rather than giving up on a blind start).
    {
        let guard = app.lock().unwrap();
        assert!(
            guard.suite_active,
            "the suite must stay active after auto-install"
        );
        assert!(
            guard.checkpoint_confirm_pending,
            "the checkpointed first scene arms the gate"
        );
    }
    // The install summary reached the toast.
    let msg = state.message.expect("the install must report");
    assert!(
        msg.text.contains("Installed 3 reference scene(s)"),
        "unexpected message: {}",
        msg.text
    );
}

/// A suite already running: queueing the reference suite on top of it would
/// interleave two queues, same as every other `queue_*_inner` command.
/// Regression for the gap `ensure_can_queue` closed — `queue_reference_suite`
/// used to be the one queue command that didn't check `suite_active`.
#[test]
fn queue_reference_suite_refuses_while_a_suite_is_active() {
    let app = hermetic_app();
    app.lock().unwrap().suite_active = true;
    let err = match queue_reference_suite_inner(&app) {
        Err(e) => e,
        Ok(_) => panic!("expected a suite-active refusal"),
    };
    assert!(err.contains("suite"), "{err}");
}

// ── Install reference pack: file copy off the lock ───────────────────────

/// Regression for the `install_reference_pack` command path's lock split.
/// Unlike its sibling — the suite's own auto-install inside
/// `queue_reference_suite_inner`, which already phases the file copy
/// UNLOCKED — the standalone `install_reference_pack` command used to run
/// the whole copy inside one `mutate`, holding the shared lock across real
/// file I/O. Mirrors `capture_vehicle_releases_the_lock_during_the_file_read`:
/// a poller thread tries to acquire the lock while the install runs, and a
/// padded bundled scene (many events, like the other lock-release tests pad
/// their target file) widens the read+write window enough for a 1ms-interval
/// poller to reliably catch it. Pre-fix the lock is held for the whole call
/// (count stays 0); post-fix it's free during the copy (count >= 1).
#[test]
fn install_reference_pack_releases_the_lock_during_the_file_copy() {
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    let scenes_dir = tempfile::tempdir().unwrap();
    let pack_dir = tempfile::tempdir().unwrap();

    // A scene padded with a large `requires_mods` list, so the pack's
    // `Macro::load` (install read) and `Macro::save` (install write) both
    // take long enough for the poller to reliably observe the lock free
    // mid-copy — same "pad the file wide" reasoning as the other lock-release
    // tests' 30 MiB filler files.
    let filler = "0123456789abcdef".repeat(12);
    let requires_mods: Vec<String> = (0..200_000).map(|_| filler.clone()).collect();
    let bundled = crate::input_macro::Macro {
        name: "Bundled Scene".to_string(),
        requires_mods,
        ..Default::default()
    };
    bundled.save(pack_dir.path()).unwrap();

    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.scenes_dir = scenes_dir.path().to_path_buf();
        // Absolute, so `reference_pack_dir()` resolves straight to it.
        guard.config.reference_scenes_dir = pack_dir.path().to_path_buf();
        guard.refresh_scenes();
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
    let state = install_reference_pack_inner(&app);
    stop.store(true, Ordering::SeqCst);
    poller.join().unwrap();

    let state = state.unwrap();
    assert!(
        count.load(Ordering::SeqCst) >= 1,
        "the lock was never observed free while the reference pack copy was \
         in flight — the whole install still runs under one lock hold (the \
         pre-fix behavior this regression pins)"
    );
    assert!(
        state
            .message
            .expect("the install must report")
            .text
            .contains("Installed 1 reference scene(s)")
    );
    assert_eq!(app.lock().unwrap().scenes.len(), 1);
}

/// The `install_route_pack` command copies bundled route files into the
/// scenes folder and reports the outcome, mirroring `install_reference_pack`
/// but for routes (world-space paths for the closed-loop drive). Bundled
/// routes are NOT stamped `reference` — they stay ordinary scenes the drive
/// picks up by their waypoints.
#[test]
fn install_route_pack_installs_bundled_routes() {
    let scenes_dir = tempfile::tempdir().unwrap();
    let pack_dir = tempfile::tempdir().unwrap();

    // A bundled route: waypoints filled, events empty.
    let waypoints = vec![
        crate::input_macro::Waypoint {
            t_ms: 0,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            heading: 0.0,
        },
        crate::input_macro::Waypoint {
            t_ms: 0,
            x: 10.0,
            y: 0.0,
            z: 10.0,
            heading: 90.0,
        },
    ];
    crate::route_pack::generate_route("Downtown Loop", "Driving (route)", &waypoints)
        .save(pack_dir.path())
        .unwrap();

    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.scenes_dir = scenes_dir.path().to_path_buf();
        // Absolute, so `route_pack_dir()` resolves straight to it.
        guard.config.route_pack_dir = pack_dir.path().to_path_buf();
        guard.refresh_scenes();
    }

    let state = install_route_pack_inner(&app).unwrap();
    assert!(
        state
            .message
            .expect("the install must report")
            .text
            .contains("Installed 1 route(s)"),
        "the install must report how many routes landed"
    );
    assert_eq!(app.lock().unwrap().scenes.len(), 1);

    // The installed route keeps its waypoints and carries no events.
    let scenes = app.lock().unwrap();
    let (_, route) = &scenes.scenes[0];
    assert_eq!(route.name, "Downtown Loop");
    assert_eq!(route.waypoints.len(), 2);
    assert!(
        route.events.is_empty(),
        "a route has no recorded input to replay"
    );
    assert!(!route.reference, "a bundled route is not a reference scene");
}

fn wp(x: f32, y: f32, z: f32, heading: f32) -> crate::input_macro::Waypoint {
    crate::input_macro::Waypoint {
        t_ms: 0,
        x,
        y,
        z,
        heading,
    }
}

fn plan(name: &str, kind: crate::scene_plan::PlanKind) -> crate::scene_plan::ScenePlan {
    use crate::scene_plan::PlanPoint;
    crate::scene_plan::ScenePlan {
        name: name.to_string(),
        kind,
        path: vec![PlanPoint { x: 0.0, y: 0.0 }, PlanPoint { x: 0.0, y: 100.0 }],
        speed: 10.0,
        style: Default::default(),
        vehicle: Some(crate::vehicle_catalog::all()[0].name.clone()),
        height: 20.0,
        tilt: 0.0,
        weather: "am_rain".to_string(),
    }
}

/// A scene planned on the map goes straight to the scenes folder, and never
/// over one that's there.
#[test]
fn plan_scene_saves_a_new_scene() {
    use crate::scene_plan::PlanKind;
    let scenes_dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    app.lock().unwrap().config.scenes_dir = scenes_dir.path().to_path_buf();
    let state = plan_scene_inner(&app, plan("Coast", PlanKind::Drive)).unwrap();
    assert_eq!(state.scenes.len(), 1);
    assert_eq!(state.scenes[0].waypoint_count, 2);
    assert!(state.scenes[0].recorded_at.is_some());
    let start = state.scenes[0].scene_state.as_ref().unwrap();
    assert_eq!(start.weather, "am_rain");
    for (name, why) in [("Coast", "already"), (" ", "Name it")] {
        let refused = plan_scene_inner(&app, plan(name, PlanKind::Walk)).err();
        assert!(refused.unwrap().contains(why));
    }
}

/// The first start of a planned flight measures the ground, keeps the heights
/// in the scene's file, and only then puts the scene in place.
#[test]
fn a_planned_flight_is_measured_once() {
    use crate::scene_plan::PlanKind;
    let scenes_dir = tempfile::tempdir().unwrap();
    let plugin_dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    {
        let mut a = app.lock().unwrap();
        a.config.scenes_dir = scenes_dir.path().to_path_buf();
        a.config.vicehook_plugin_dir = Some(plugin_dir.path().to_path_buf());
    }
    let state = plan_scene_inner(&app, plan("Skyline", PlanKind::Fly)).unwrap();
    assert!(state.scenes[0].needs_heights);
    let before = state.scenes[0].content_hash.clone();
    let apply = {
        let mut a = app.lock().unwrap();
        a.selected_scene = Some(0);
        a.checkpoint_prepare().unwrap()
    };
    // Where they are, two places, back again, and then the scene's own setup:
    // teleport, weather, wanted level, god mode, and where they landed.
    let plugin = crate::vicehook_plugin::fake_plugin(
        plugin_dir.path().to_path_buf(),
        9,
        r#"{"ok":true,"x":0,"y":0,"z":5,"top":50,"heading":0}"#,
    );
    crate::checkpoint::set_up(&app, &apply).unwrap();
    let asked = plugin.join().unwrap();
    assert!(asked[1].contains("survey_ground") && asked[2].contains("survey_ground"));
    assert!(asked[4].contains("on_foot"));
    let a = app.lock().unwrap();
    let (path, scene) = &a.scenes[0];
    assert!(!scene.needs_heights());
    assert_eq!(scene.cam_waypoints[0].z, 56.0);
    assert_ne!(scene.content_hash(), before);
    let saved = crate::input_macro::Macro::load(path).unwrap();
    assert_eq!(saved.cam_waypoints, scene.cam_waypoints);
    drop(a);
    assert!(
        app.lock()
            .unwrap()
            .checkpoint_prepare()
            .unwrap()
            .survey
            .is_none()
    );
}

/// `generate_route_scene` is the "generate, don't drive" entry point: a
/// caller-supplied waypoint list lands straight in `pending_macro`, same as
/// a stopped recording or a freecam flythrough, so naming/review/Save go
/// through the one shared UI.
#[test]
fn generate_route_scene_lands_the_waypoints_in_pending() {
    let app = hermetic_app();
    let waypoints = vec![
        wp(0.0, 0.0, 0.0, 0.0),
        wp(10.0, 0.0, 10.0, std::f32::consts::FRAC_PI_2),
    ];
    let state = generate_route_scene_inner(
        &app,
        "Downtown Loop".to_string(),
        "Driving (route)".to_string(),
        waypoints,
    )
    .unwrap();
    assert!(
        state
            .message
            .expect("must report the generation")
            .text
            .contains("Route generated"),
    );
    let guard = app.lock().unwrap();
    let pending = guard
        .pending_macro
        .as_ref()
        .expect("a generated route lands in pending");
    assert_eq!(pending.name, "Downtown Loop");
    assert_eq!(pending.category, "Driving (route)");
    assert_eq!(pending.waypoints.len(), 2);
    assert!(
        pending.events.is_empty(),
        "a generated route has no recorded input"
    );
    // Starting state is derived from the first waypoint, same as
    // `route_pack::generate_route`'s own unit tests already pin.
    let state = pending
        .scene_state
        .as_ref()
        .expect("derived from waypoint 0");
    assert_eq!(state.x, 0.0);
}

#[test]
fn generate_route_scene_refuses_an_empty_waypoint_list() {
    let app = hermetic_app();
    let state =
        generate_route_scene_inner(&app, "Empty".to_string(), String::new(), vec![]).unwrap();
    assert!(
        state
            .message
            .expect("must report the refusal")
            .text
            .contains("no waypoints"),
    );
    assert!(app.lock().unwrap().pending_macro.is_none());
}

#[test]
fn generate_route_scene_refuses_when_a_pending_scene_already_exists() {
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.pending_macro = Some(crate::input_macro::Macro::default());
    }
    let state = generate_route_scene_inner(
        &app,
        "New Route".to_string(),
        String::new(),
        vec![wp(1.0, 1.0, 1.0, 0.0)],
    )
    .unwrap();
    assert!(
        state
            .message
            .expect("must report the refusal")
            .text
            .contains("Finish or discard"),
    );
    // The pre-existing pending scene must be untouched, not replaced.
    assert_eq!(app.lock().unwrap().pending_macro.as_ref().unwrap().name, "");
}

/// `generate_freecam_orbit` is the built-in-generator half of freecam
/// authoring: no plugin dir configured means no position to center the orbit
/// on, so it warns exactly like `capture_weapon`/`capture_vehicle`'s own
/// unset-dir path rather than attempting a plugin round-trip.
#[test]
fn generate_freecam_orbit_warns_when_the_plugin_dir_is_unset() {
    let app = hermetic_app();
    let state = generate_freecam_orbit_inner(&app, None, None, None, None).unwrap();
    assert!(
        state
            .message
            .expect("must report the refusal")
            .text
            .contains("Can't generate a freecam orbit — no ViceHook plugin folder configured"),
    );
    assert!(app.lock().unwrap().pending_macro.is_none());
}

/// Regression for the `install_route_pack` command path's lock split: the file
/// copy must run UNLOCKED (extract → unlocked I/O → mutate), the same shape as
/// `install_reference_pack_inner`. Mirrors the reference pack's lock-release
/// test: a poller thread tries to acquire the lock while the install runs, and
/// a padded bundled route widens the read+write window enough for a 1ms-interval
/// poller to reliably catch it. Pre-fix the lock is held for the whole call
/// (count stays 0); post-fix it's free during the copy (count >= 1).
#[test]
fn install_route_pack_releases_the_lock_during_the_file_copy() {
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    let scenes_dir = tempfile::tempdir().unwrap();
    let pack_dir = tempfile::tempdir().unwrap();

    // A route padded with a large `requires_mods` list, so the pack's
    // `Macro::load` (install read) and `Macro::save` (install write) both take
    // long enough for the poller to reliably observe the lock free mid-copy.
    let filler = "0123456789abcdef".repeat(12);
    let requires_mods: Vec<String> = (0..200_000).map(|_| filler.clone()).collect();
    let bundled = crate::input_macro::Macro {
        name: "Bundled Route".to_string(),
        requires_mods,
        ..Default::default()
    };
    bundled.save(pack_dir.path()).unwrap();

    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.scenes_dir = scenes_dir.path().to_path_buf();
        guard.config.route_pack_dir = pack_dir.path().to_path_buf();
        guard.refresh_scenes();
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
    let state = install_route_pack_inner(&app);
    stop.store(true, Ordering::SeqCst);
    poller.join().unwrap();

    let state = state.unwrap();
    assert!(
        count.load(Ordering::SeqCst) >= 1,
        "the lock was never observed free while the route pack copy was \
         in flight — the whole install still runs under one lock hold (the \
         pre-fix behavior this regression pins)"
    );
    assert!(
        state
            .message
            .expect("the install must report")
            .text
            .contains("Installed 1 route(s)"),
        "the install must report how many routes landed"
    );
    assert_eq!(app.lock().unwrap().scenes.len(), 1);
}

/// Import goes through the same guard: a picked scene file whose name
/// sanitizes onto an existing scene's file must be refused instead of
/// silently replacing that scene. Before the fix the import overwrote it.
#[test]
fn import_refuses_a_scene_whose_name_sanitizes_onto_an_existing_scene() {
    let dir = tempfile::tempdir().unwrap();
    let incoming_dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.scenes_dir = dir.path().to_path_buf();
        guard.refresh_scenes();
    }

    // Existing scene "Beach Patrol" on disk.
    crate::input_macro::Macro {
        name: "Beach Patrol".to_string(),
        ..Default::default()
    }
    .save(dir.path())
    .unwrap();
    {
        let mut guard = app.lock().unwrap();
        guard.refresh_scenes();
    }
    let existing = dir.path().join("Beach_Patrol.vmacro.json");
    assert_eq!(
        crate::input_macro::Macro::load(&existing).unwrap().name,
        "Beach Patrol"
    );

    // Incoming file: a scene named "Beach_Patrol" (same sanitized stem).
    let incoming = incoming_dir.path().join("Beach_Patrol.vmacro.json");
    crate::input_macro::Macro {
        name: "Beach_Patrol".to_string(),
        ..Default::default()
    }
    .save(incoming_dir.path())
    .unwrap();

    let state = import_scene_inner(&app, &incoming).unwrap();
    let msg = state
        .message
        .expect("a collision must report an error toast");
    assert_eq!(msg.kind, crate::app::MessageKind::Error);
    assert!(
        msg.text.contains("already exists"),
        "unexpected message: {}",
        msg.text
    );
    // The existing scene is untouched and the list is unchanged.
    assert_eq!(
        crate::input_macro::Macro::load(&existing).unwrap().name,
        "Beach Patrol"
    );
    assert_eq!(app.lock().unwrap().scenes.len(), 1);
}

/// The export/import loop must actually close: a scene exported with
/// [`export_scene_inner`] and imported back with [`import_scene_inner`]
/// (into a different scenes folder, as it would be for someone else
/// entirely) has to land equivalent to the original — same timed events,
/// same scouted/camera waypoints, same metadata — not just a file that
/// happens to parse. This is the one test that proves the export command
/// isn't just "writes some JSON somewhere", but the mirror image of what
/// import already reads.
#[test]
fn scene_export_import_round_trip_is_equivalent() {
    use crate::input_macro::{CamWaypoint, MacroEventKind, TimedEvent, Waypoint};

    let scenes_dir = tempfile::tempdir().unwrap();
    let export_dir = tempfile::tempdir().unwrap();
    let import_dir = tempfile::tempdir().unwrap();

    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.scenes_dir = scenes_dir.path().to_path_buf();
    }

    // A scene with a bit of everything: timed events, scouted waypoints and
    // camera waypoints — not just metadata — so a bug that dropped any one
    // of those from the exported file would be caught.
    let original = crate::input_macro::Macro {
        name: "Downtown Chase".to_string(),
        created_at: "2026-01-01T00:00:00+00:00".to_string(),
        duration_ms: 4_200,
        events: vec![
            TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("w".to_string()),
            },
            TimedEvent {
                t_ms: 150,
                kind: MacroEventKind::MouseMove { x: 12.5, y: -3.0 },
            },
            TimedEvent {
                t_ms: 4_200,
                kind: MacroEventKind::KeyUp("w".to_string()),
            },
        ],
        starting_checkpoint: "Ammu-Nation parking lot".to_string(),
        requires_mods: vec!["Kerosene".to_string()],
        category: "Driving (CPU+GPU)".to_string(),
        waypoints: vec![
            Waypoint {
                t_ms: 0,
                x: 1.0,
                y: 2.0,
                z: 3.0,
                heading: 0.1,
            },
            Waypoint {
                t_ms: 4_200,
                x: 10.0,
                y: 20.0,
                z: 3.0,
                heading: 0.2,
            },
        ],
        cam_waypoints: vec![
            CamWaypoint {
                above_ground: None,
                t_ms: 0,
                x: 1.0,
                y: 2.0,
                z: 3.0,
                pitch: 0.0,
                yaw: 90.0,
                leg_ms_override: None,
                label: None,
            },
            CamWaypoint {
                above_ground: None,
                t_ms: 3_000,
                x: 4.0,
                y: 5.0,
                z: 6.0,
                pitch: -10.0,
                yaw: 180.0,
                leg_ms_override: Some(3_000),
                label: None,
            },
        ],
        cam_ease_override: Some(0.5),
        ..Default::default()
    };
    original.save(scenes_dir.path()).unwrap();
    {
        let mut guard = app.lock().unwrap();
        guard.refresh_scenes();
    }
    assert_eq!(app.lock().unwrap().scenes.len(), 1);

    // Export it out to its own file — a different folder, as it would be
    // for a recipient who has never seen this scene before.
    let exported_path = export_dir.path().join("shared-scene.vmacro.json");
    let state = export_scene_inner(&app, "Downtown Chase", &exported_path).unwrap();
    let msg = state.message.expect("export must report a toast");
    assert_eq!(msg.kind, crate::app::MessageKind::Info);
    assert!(
        exported_path.exists(),
        "export must actually write the file"
    );

    // Import it back, into a completely separate scenes folder (simulating
    // the recipient's own app) — this is the other half of the loop.
    let recipient = hermetic_app();
    {
        let mut guard = recipient.lock().unwrap();
        guard.config.scenes_dir = import_dir.path().to_path_buf();
    }
    let state = import_scene_inner(&recipient, &exported_path).unwrap();
    let msg = state.message.expect("import must report a toast");
    assert_eq!(msg.kind, crate::app::MessageKind::Info);
    assert!(msg.text.contains("Downtown Chase"));

    let imported_path = import_dir.path().join("Downtown_Chase.vmacro.json");
    let imported = crate::input_macro::Macro::load(&imported_path).unwrap();

    // Equivalent, not just present: every field export is responsible for
    // carrying survives the round trip, including the full macro/waypoint
    // data (not just name/category metadata).
    assert_eq!(imported.name, original.name);
    assert_eq!(imported.category, original.category);
    assert_eq!(imported.starting_checkpoint, original.starting_checkpoint);
    assert_eq!(imported.requires_mods, original.requires_mods);
    assert_eq!(imported.duration_ms, original.duration_ms);
    assert_eq!(imported.cam_ease_override, original.cam_ease_override);
    assert_eq!(imported.events.len(), original.events.len());
    assert_eq!(imported.waypoints.len(), original.waypoints.len());
    assert_eq!(imported.cam_waypoints.len(), original.cam_waypoints.len());
    for (a, b) in imported.waypoints.iter().zip(&original.waypoints) {
        assert_eq!(
            (a.t_ms, a.x, a.y, a.z, a.heading),
            (b.t_ms, b.x, b.y, b.z, b.heading)
        );
    }
    for (a, b) in imported.cam_waypoints.iter().zip(&original.cam_waypoints) {
        assert_eq!(
            (a.t_ms, a.x, a.y, a.z, a.pitch, a.yaw, a.leg_ms_override),
            (b.t_ms, b.x, b.y, b.z, b.pitch, b.yaw, b.leg_ms_override)
        );
    }
    // The strongest check: the content hash and full scene fingerprint —
    // computed from the timed events, waypoints and start state together —
    // must match exactly, proving the round trip preserves what actually
    // gets replayed, not merely fields that happen to look right.
    assert_eq!(imported.content_hash(), original.content_hash());
    assert_eq!(imported.scene_fingerprint(), original.scene_fingerprint());
}

/// Exporting a scene that's no longer in the list (deleted or renamed out
/// from under a stale snapshot) must refuse with a clear toast instead of
/// writing an empty/garbage file — same "stale index/name" discipline as
/// `drive_scene_inner`/`fly_scene_inner`.
#[test]
fn export_refuses_a_scene_no_longer_in_the_list() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gone.vmacro.json");
    let state = export_scene_inner(&app, "Nonexistent Scene", &path).unwrap();
    let msg = state
        .message
        .expect("a missing scene must report a warning toast");
    assert_eq!(msg.kind, crate::app::MessageKind::Warn);
    assert!(
        !path.exists(),
        "nothing should be written for a scene that isn't there"
    );
}

// ── Read-only snapshot ───────────────────────────────────────────────────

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
    assert_eq!(rows[3].runner, "runtime_generic");
    assert_eq!(rows[4].runner, "runtime_scan");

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
    assert_eq!(vodka.display_name, "VODKA");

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
        err.contains("Couldn't save the A/B session"),
        "unexpected error: {err}"
    );
    // A failed create must not pin an active session either.
    assert!(app.lock().unwrap().active_ab.is_none());
}

// ── Run N× (A/B suite) ───────────────────────────────────────────────────

/// A session saved to disk and pinned as the active A/B tag, with a scene
/// carrying a starting checkpoint so the queued suite's first advance arms the
/// gate (the monitor is never attached in a test binary) instead of starting
/// blind. Returns the session id and the store's tempdir — the caller must keep
/// the tempdir alive for the session to stay on disk.
fn seed_ab_session(app: &Arc<Mutex<App>>, repetitions: u32) -> (String, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let test = crate::ab_test::AbTest {
        id: "2026-12-17_140512_build-compare".to_string(),
        axis: crate::ab_test::AbAxis::Custom,
        scene_name: "Downtown Drive".to_string(),
        scene_macro_hash: "9f2c7ab1".to_string(),
        scene_fingerprint: String::new(),
        scene_starting_checkpoint: "Downtown bookmark".to_string(),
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
        repetitions,
        created_at: "2026-12-17T12:00:00-05:00".to_string(),
        target_setting: None,
    };
    {
        let mut guard = app.lock().unwrap();
        guard.ab_store = crate::ab_test::AbTestStore::new(dir.path().to_path_buf());
        guard.ab_store.save(&test).unwrap();
        guard.active_ab = Some(crate::ab_test::ActiveAb {
            test_id: test.id.clone(),
            arm_id: "a".to_string(),
        });
        guard.scenes = vec![(
            std::path::PathBuf::from("scene.vmacro.json"),
            crate::input_macro::Macro {
                name: "Downtown Drive".to_string(),
                starting_checkpoint: "Downtown bookmark".to_string(),
                ..Default::default()
            },
        )];
    }
    (test.id, dir)
}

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
    assert!(err.contains("Pick an option first"), "{err}");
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
    assert!(err.contains("doesn't exist"), "{err}");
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

/// Builds a scene with a catalog-picked location and selects it, mirroring
/// `app::checkpointed_epoch_app` but for this file's `hermetic_app` builder
/// (that one lives in `app.rs` behind `#[cfg(test)]` and isn't reachable
/// from here as an integration point — `App`'s fields are, so this just sets
/// them directly, compile-checked against `App` like every other literal
/// here).
fn select_scene_with_catalog_location(app: &Arc<Mutex<App>>, source_id: &str) {
    use crate::input_macro::{Macro, SceneState};
    let mut guard = app.lock().unwrap();
    guard.scenes = vec![(
        std::path::PathBuf::from("scene.vmacro.json"),
        Macro {
            scene_state: Some(SceneState {
                location_catalog_id: Some(source_id.to_string()),
                ..Default::default()
            }),
            ..Default::default()
        },
    )];
    guard.selected_scene = Some(0);
}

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

/// A minimal-but-valid [`crate::run_record::RunRecord`], enough for its
/// `run.json` to parse back in a History rescan. Every field the struct
/// requires (no `#[serde(default)]`) is filled; the optional ones are `None`.
fn minimal_record(id: &str) -> crate::run_record::RunRecord {
    crate::run_record::RunRecord {
        id: id.to_string(),
        scene_name: "Test Scene".to_string(),
        scene_starting_checkpoint: String::new(),
        scene_requires_mods: Vec::new(),
        scene_macro_hash: String::new(),
        scene_fingerprint: String::new(),
        runner: None,
        started_at: "2026-12-16T19:30:45-05:00".to_string(),
        duration_s: 1.0,
        frame_source: None,
        target_exe: "test.exe".to_string(),
        build: crate::build_identity::BuildIdentity {
            git_describe: None,
            git_commit: None,
            git_dirty: false,
            exe_blake3: None,
            exe_size_bytes: None,
            exe_modified: None,
            label: None,
        },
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
        settings_snapshot: std::collections::BTreeMap::new(),
        effective_settings: None,
        ran_with_creator_settings: false,
        launch_summary: None,
        ab_test_id: None,
        arm_id: None,
        matrix_weather: None,
        stats: crate::run_record::Stats {
            sample_count: 0,
            duration_s: 0.0,
            avg_fps: 0.0,
            min_fps: 0.0,
            max_fps: 0.0,
            low_1pct_fps: 0.0,
            low_0_1pct_fps: 0.0,
            frame_ms_p50: 0.0,
            frame_ms_p95: 0.0,
            frame_ms_p99: 0.0,
            avg_cpu_process_percent: 0.0,
            peak_cpu_process_percent: 0.0,
            avg_cpu_system_percent: 0.0,
            avg_vram_mb: 0.0,
            peak_vram_mb: 0.0,
            vram_budget_mb: Some(0.0),
            vram_available: true,
            avg_ram_process_mb: 0.0,
            peak_ram_process_mb: 0.0,
            hitch_count: 0,
            hitch_total_extra_ms: 0.0,
            worst_hitch_ms: 0.0,
            gpu: crate::run_record::GpuStatsSummary::default(),
            bottleneck: crate::run_record::BottleneckSummary::default(),
        },
        contaminated: false,
        background_stats: None,
        low_pct_history: Vec::new(),
    }
}

/// Writes one run folder (`root/<id>/run.json`) from a serialized template,
/// substituting the id. Used to seed many runs so a History rescan has real
/// O(n) work to do.
fn write_run_folder(root: &std::path::Path, id: &str, template: &str) {
    let dir = root.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("run.json"), template.replace("__ID__", id)).unwrap();
}

// ── Repeatability panel ──────────────────────────────────────────────────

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

/// Regression for the `stop_benchmark_inner` lock split. The run save's
/// History rescan used to run under the shared-state lock (inside
/// `publish_run_save`'s `refresh_history`); the rescan is O(every saved run)
/// and grows unboundedly, so holding the lock across it freezes the telemetry
/// pump and every other command. Mirrors
/// `delete_run_releases_the_lock_during_the_history_rescan`.
///
/// Unlike the delete, the save itself was already unlocked pre-fix, so the
/// marker is a count comparison rather than one folder's presence: "the run
/// folders on disk outnumber the cached History". That is false before the stop
/// (disk == history == K), false after the publish (disk == history == K+1),
/// and true ONLY in the unlocked window between the save writing the new folder
/// and the History being republished. Pre-fix the rescan ran under the lock, so
/// the poller could not observe the lock free during it; the only pre-fix window
/// is the brief gap between the unlocked save and the locked publish, which the
/// 1 ms poller reliably misses. Post-fix the rescan itself is unlocked and O(K),
/// so the poller catches it many times — the count is >= 1.
///
/// The rescan is widened with many run folders so the poller reliably catches
/// the unlocked window even under the parallel suite's CPU contention (same
/// reasoning as the 1000 folders in the delete test).
#[test]
fn stop_benchmark_releases_the_lock_during_the_history_rescan() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    const FOLDERS: usize = 1000;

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
    // Sanity: History is seeded with exactly the pre-existing folders, so the
    // marker's "disk outnumbers history" half starts false.
    assert_eq!(app.lock().unwrap().history.len(), FOLDERS);

    let poller_root = root.to_path_buf();
    let stop = Arc::new(AtomicBool::new(false));
    let count = Arc::new(AtomicUsize::new(0));
    let (stop2, count2, app2) = (Arc::clone(&stop), Arc::clone(&count), Arc::clone(&app));
    let poller = std::thread::spawn(move || {
        while !stop2.load(Ordering::SeqCst) {
            if let Ok(guard) = app2.try_lock() {
                // Count only while the new run's folder is on disk but History
                // hasn't been republished — the post-fix unlocked window.
                let disk = std::fs::read_dir(&poller_root).unwrap().count();
                if disk > guard.history.len() {
                    count2.fetch_add(1, Ordering::SeqCst);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });

    let result = stop_benchmark_inner(&app);
    stop.store(true, Ordering::SeqCst);
    poller.join().unwrap();

    assert!(result.is_ok(), "stop_benchmark_inner should succeed");
    assert!(
        count.load(Ordering::SeqCst) >= 1,
        "the lock was never observed free while the new run's folder was on \
         disk and History was stale — the save's History rescan is still \
         under the lock (the pre-fix behavior this regression pins)"
    );
    // The run genuinely saved and History was republished with it.
    let guard = app.lock().unwrap();
    assert_eq!(guard.history.len(), FOLDERS + 1);
    assert!(guard.last_finished_run.is_some());
}

// ── A/B tests: cache on `App`, not a fresh disk read every snapshot ──────

/// A minimal-but-valid [`crate::ab_test::AbTest`] for round-tripping through
/// [`crate::ab_test::AbTestStore`] — mirrors `ab_test.rs`'s own private test
/// helper (`session`), which isn't visible from here.
fn minimal_ab_test(id: &str) -> crate::ab_test::AbTest {
    crate::ab_test::AbTest {
        id: id.to_string(),
        axis: crate::ab_test::AbAxis::Custom,
        scene_name: "Test Scene".to_string(),
        scene_macro_hash: "deadbeef".to_string(),
        scene_fingerprint: String::new(),
        scene_starting_checkpoint: String::new(),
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
    }
}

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

/// A hermetic app with one saved run in History and an empty watch store in a
/// tempdir, for the baseline-watch commands. The tempdir must outlive the test
/// — the watch store writes into it.
fn seed_watch_app(run_id: &str) -> (Arc<Mutex<App>>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    let template = serde_json::to_string(&minimal_record(run_id)).unwrap();
    write_run_folder(dir.path(), run_id, &template);
    {
        let mut guard = app.lock().unwrap();
        guard.run_store = crate::run_record::RunStore::new(dir.path().to_path_buf());
        guard.watch_store = crate::watch::WatchStore::new(dir.path().join("watches"));
        guard.refresh_history();
    }
    (app, dir)
}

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

/// Adds a scene carrying `waypoints` to the hermetic app's scene list. The
/// drive command resolves scenes by their stable `name` identity, so the list
/// (not the selection) is what it reads.
fn add_scene(app: &Arc<Mutex<App>>, name: &str, waypoints: Vec<crate::input_macro::Waypoint>) {
    app.lock().unwrap().scenes.push((
        std::path::PathBuf::new(),
        crate::input_macro::Macro {
            name: name.to_string(),
            waypoints,
            ..Default::default()
        },
    ));
}

/// Two world-space waypoints — enough for the drive's "has waypoints" gate.
fn two_waypoints() -> Vec<crate::input_macro::Waypoint> {
    vec![
        crate::input_macro::Waypoint {
            t_ms: 0,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            heading: 0.0,
        },
        crate::input_macro::Waypoint {
            t_ms: 1000,
            x: 10.0,
            y: 0.0,
            z: 0.0,
            heading: 0.0,
        },
    ]
}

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
    add_scene(&app, "Empty Route", vec![]);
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
    add_scene(&app, "Scouted Route", two_waypoints());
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
    add_scene(&app, "Scouted Route", two_waypoints());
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
        msg.text.contains("companion plugin"),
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
    add_scene(&app, "Scouted Route", two_waypoints());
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
    add_scene(&app, "Scouted Route", two_waypoints());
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

/// Adds a scene carrying a captured `scene_state` to the hermetic app's scene
/// list. The matrix command needs a captured state — it teleports to the
/// captured position and applies each pass's weather alongside it — so the
/// gates read this list.
fn add_scene_with_state(app: &Arc<Mutex<App>>, name: &str) {
    app.lock().unwrap().scenes.push((
        std::path::PathBuf::new(),
        crate::input_macro::Macro {
            name: name.to_string(),
            scene_state: Some(crate::input_macro::SceneState::default()),
            ..Default::default()
        },
    ));
}

/// Points the hermetic app's config at a companion-plugin folder. The matrix
/// needs the plugin to set each pass's weather (there is no other way to vary
/// conditions), so every happy-path/gate test sets it.
fn set_plugin_dir(app: &Arc<Mutex<App>>) {
    app.lock().unwrap().config.vicehook_plugin_dir =
        Some(std::path::PathBuf::from("C:/plugins/vicehook-plugin"));
}

/// The busy gate: a replay in flight means the matrix's first pass would start
/// on top of whatever is already injecting input. Refused before anything is
/// queued.
#[test]
fn queue_matrix_suite_refuses_while_a_replay_is_active() {
    let app = hermetic_app();
    add_scene_with_state(&app, "Matrix Scene");
    set_plugin_dir(&app);
    app.lock().unwrap().input.set_playback_active_for_test(true);
    let err = match queue_matrix_suite_inner(
        &app,
        "Matrix Scene".to_string(),
        vec!["am_clear".to_string()],
        2,
    ) {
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
/// round-trip in flight) must finish before a matrix is queued on top of it.
#[test]
fn queue_matrix_suite_refuses_while_a_checkpoint_is_in_flight() {
    let app = hermetic_app();
    add_scene_with_state(&app, "Matrix Scene");
    set_plugin_dir(&app);
    app.lock().unwrap().checkpoint_apply_in_flight = true;
    let err = match queue_matrix_suite_inner(
        &app,
        "Matrix Scene".to_string(),
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a checkpoint-gate refusal"),
    };
    assert!(err.contains("checkpoint"), "{err}");
    assert!(!app.lock().unwrap().suite_active);
}

/// A suite already running: queueing a matrix on top of it would interleave two
/// queues. The command refuses and says to finish or cancel the first.
#[test]
fn queue_matrix_suite_refuses_while_a_suite_is_active() {
    let app = hermetic_app();
    add_scene_with_state(&app, "Matrix Scene");
    set_plugin_dir(&app);
    app.lock().unwrap().suite_active = true;
    let err = match queue_matrix_suite_inner(
        &app,
        "Matrix Scene".to_string(),
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a suite-active refusal"),
    };
    assert!(err.contains("suite"), "{err}");
}

/// The plugin gate: the matrix needs the companion-plugin folder to set each
/// pass's weather — there is no other way to vary conditions.
#[test]
fn queue_matrix_suite_refuses_without_a_plugin_folder() {
    let app = hermetic_app();
    add_scene_with_state(&app, "Matrix Scene");
    // No plugin dir configured (the hermetic default).
    let err = match queue_matrix_suite_inner(
        &app,
        "Matrix Scene".to_string(),
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a plugin-gate refusal"),
    };
    assert!(err.contains("plugin folder"), "{err}");
    assert!(!app.lock().unwrap().suite_active);
}

/// The scene gate: a scene that's gone (deleted out from under the request)
/// can't be matrixed.
#[test]
fn queue_matrix_suite_refuses_a_scene_that_is_gone() {
    let app = hermetic_app();
    set_plugin_dir(&app);
    let err = match queue_matrix_suite_inner(
        &app,
        "No Such Scene".to_string(),
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a missing-scene refusal"),
    };
    assert!(err.contains("not found"), "{err}");
}

/// The captured-state gate: the matrix teleports to the captured position and
/// applies the weather alongside it, so a scene with no captured state can't be
/// matrixed — it would run unvaried and mislabel the run.
#[test]
fn queue_matrix_suite_refuses_a_scene_without_a_captured_state() {
    let app = hermetic_app();
    add_scene(&app, "No State Scene", vec![]); // no scene_state
    set_plugin_dir(&app);
    let err = match queue_matrix_suite_inner(
        &app,
        "No State Scene".to_string(),
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a no-captured-state refusal"),
    };
    assert!(err.contains("no captured scene state"), "{err}");
}

/// An empty matrix: no weather conditions or no repetitions means there is
/// nothing to queue — the command refuses rather than starting a suite that
/// runs nothing.
#[test]
fn queue_matrix_suite_refuses_an_empty_matrix() {
    let app = hermetic_app();
    add_scene_with_state(&app, "Matrix Scene");
    set_plugin_dir(&app);
    let err = match queue_matrix_suite_inner(&app, "Matrix Scene".to_string(), vec![], 2) {
        Err(e) => e,
        Ok(_) => panic!("expected an empty-weather refusal"),
    };
    assert!(err.contains("at least one weather"), "{err}");
    // Zero repetitions is likewise empty.
    let err = match queue_matrix_suite_inner(
        &app,
        "Matrix Scene".to_string(),
        vec!["am_clear".to_string()],
        0,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a zero-repetition refusal"),
    };
    assert!(err.contains("at least one weather"), "{err}");
}

/// The happy path: with a captured state and a plugin folder, the command queues
/// the scene across weather × repetitions as one tracked matrix suite. The first
/// pass is popped and arms the checkpoint gate with its weather patched in.
#[test]
fn queue_matrix_suite_queues_the_scene_across_conditions() {
    let app = hermetic_app();
    app.lock().unwrap().monitor.set_attached_for_test(true);
    add_scene_with_state(&app, "Matrix Scene");
    set_plugin_dir(&app);
    let weathers = vec!["am_clear".to_string(), "am_rain".to_string()];
    queue_matrix_suite_inner(&app, "Matrix Scene".to_string(), weathers, 2).unwrap();
    let guard = app.lock().unwrap();
    assert!(guard.suite_active, "the matrix must activate a suite");
    assert_eq!(
        guard.suite_kind,
        Some(crate::app::SuiteKind::Matrix),
        "the suite must be marked as a matrix"
    );
    assert_eq!(
        guard.suite_total, 4,
        "2 weathers × 2 repetitions = 4 passes"
    );
    // The first pass is popped and arms the checkpoint gate (the scene has a
    // captured state and a plugin, so the weather override prepares an apply).
    assert_eq!(guard.suite_queue.len(), 3, "the first pass has started");
    assert!(
        guard.checkpoint_confirm_pending,
        "the first pass arms the checkpoint gate"
    );
    // The stashed apply carries the FIRST weather, frozen so it can't drift.
    let apply = guard
        .pending_checkpoint_apply
        .as_ref()
        .expect("the first pass stashes the apply plan");
    assert_eq!(
        apply.scene_state.weather, "am_clear",
        "the first pass carries the first weather"
    );
    assert!(
        apply.scene_state.weather_frozen,
        "the matrix weather is frozen"
    );
}

/// There's no upper bound on `repetitions` at this command or in
/// `generate_matrix` — flagged, not fixed (capping it is a product/UX call,
/// not a bug fix). This pins the actual current behavior at a large-but-safe
/// scale: it must still queue correctly (the right total, the right first
/// pass) and not panic or overflow `suite_total`, rather than silently
/// miscounting or blowing up.
#[test]
fn queue_matrix_suite_accepts_a_large_repetition_count_without_overflowing() {
    let app = hermetic_app();
    add_scene_with_state(&app, "Matrix Scene");
    set_plugin_dir(&app);
    let weathers = vec!["am_clear".to_string()];
    queue_matrix_suite_inner(&app, "Matrix Scene".to_string(), weathers, 20_000).unwrap();
    let guard = app.lock().unwrap();
    assert_eq!(guard.suite_total, 20_000);
    // The first pass popped, leaving the rest queued.
    assert_eq!(guard.suite_queue.len(), 19_999);
}

// ── Run queue (queue-builder UI) ─────────────────────────────────────────

/// Adds a scene carrying a starting checkpoint (but no captured scene state)
/// to the hermetic app's scene list. A checkpoint with no captured state arms
/// the manual confirm gate without attempting an apply (see
/// `checkpoint_prepare`), which is what every queue test needs: the monitor is
/// never attached in a test binary, so a scene with NO checkpoint would hit
/// `start_benchmark`'s "no process found" refusal and the queue would be
/// cleared by `fail_suite_if_start_failed` before the test could observe it.
fn add_scene_with_checkpoint(app: &Arc<Mutex<App>>, name: &str) {
    app.lock().unwrap().scenes.push((
        std::path::PathBuf::new(),
        crate::input_macro::Macro {
            name: name.to_string(),
            starting_checkpoint: format!("{name} bookmark"),
            ..Default::default()
        },
    ));
}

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

/// Points the hermetic app at a runner + a (nonexistent, which `save`
/// tolerates — it reads "file not found" as an empty file) settings.ini path,
/// so the sweep's live-apply has something to write to. Every gate test that
/// gets past the scene/setting checks needs this; the earlier gates (busy,
/// checkpoint-in-flight, suite-active) don't even reach the apply, so they
/// don't need it.
fn set_sweep_runner(app: &Arc<Mutex<App>>, ini_path: &std::path::Path) {
    let mut guard = app.lock().unwrap();
    guard.config.runner = Some(crate::runner::LayerId::VODKA);
    guard.config.set_root(
        crate::runner::LayerId::VODKA,
        ini_path.parent().unwrap().to_path_buf(),
    );
    guard.settings_path = Some(ini_path.to_path_buf());
}

/// The busy gate: a replay in flight means the sweep's first pass would start
/// on top of whatever is already injecting input.
#[test]
fn queue_settings_sweep_refuses_while_a_replay_is_active() {
    let app = hermetic_app();
    add_scene_with_checkpoint(&app, "Sweep Scene");
    app.lock().unwrap().input.set_playback_active_for_test(true);
    let err = match queue_settings_sweep_inner(
        &app,
        "Sweep Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string()],
    ) {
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
/// round-trip in flight) must finish before a sweep is queued on top of it.
#[test]
fn queue_settings_sweep_refuses_while_a_checkpoint_is_in_flight() {
    let app = hermetic_app();
    add_scene_with_checkpoint(&app, "Sweep Scene");
    app.lock().unwrap().checkpoint_apply_in_flight = true;
    let err = match queue_settings_sweep_inner(
        &app,
        "Sweep Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string()],
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a checkpoint-gate refusal"),
    };
    assert!(err.contains("checkpoint"), "{err}");
    assert!(!app.lock().unwrap().suite_active);
}

/// A suite already running: queueing a sweep on top of it would interleave
/// two queues. The command refuses and says to finish or cancel the first.
#[test]
fn queue_settings_sweep_refuses_while_a_suite_is_active() {
    let app = hermetic_app();
    add_scene_with_checkpoint(&app, "Sweep Scene");
    app.lock().unwrap().suite_active = true;
    let err = match queue_settings_sweep_inner(
        &app,
        "Sweep Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string()],
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a suite-active refusal"),
    };
    assert!(err.contains("suite"), "{err}");
}

/// A scene that's gone (deleted out from under the request, or never
/// recorded) can't be swept.
#[test]
fn queue_settings_sweep_refuses_a_scene_that_is_gone() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    set_sweep_runner(&app, &dir.path().join("settings.ini"));
    let err = match queue_settings_sweep_inner(
        &app,
        "No Such Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string()],
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a missing-scene refusal"),
    };
    assert!(err.contains("not found"), "{err}");
}

/// A setting key the active registry doesn't know is refused.
#[test]
fn queue_settings_sweep_refuses_an_unknown_setting_key() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    set_sweep_runner(&app, &dir.path().join("settings.ini"));
    add_scene_with_checkpoint(&app, "Sweep Scene");
    let err = match queue_settings_sweep_inner(
        &app,
        "Sweep Scene".to_string(),
        "no_such_setting".to_string(),
        vec!["windowed".to_string()],
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected an unknown-setting refusal"),
    };
    assert!(err.contains("isn't a setting"), "{err}");
}

/// An empty sweep (no values picked in the builder) is refused rather than
/// starting a suite that runs nothing.
#[test]
fn queue_settings_sweep_refuses_empty_values() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    set_sweep_runner(&app, &dir.path().join("settings.ini"));
    add_scene_with_checkpoint(&app, "Sweep Scene");
    let err = match queue_settings_sweep_inner(
        &app,
        "Sweep Scene".to_string(),
        "display_mode".to_string(),
        vec![],
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected an empty-values refusal"),
    };
    assert!(err.contains("at least one value"), "{err}");
}

/// A value that isn't one of the setting's choices is refused — it would
/// write something the layer's menu never offers.
#[test]
fn queue_settings_sweep_refuses_a_value_outside_the_choices() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    set_sweep_runner(&app, &dir.path().join("settings.ini"));
    add_scene_with_checkpoint(&app, "Sweep Scene");
    let err = match queue_settings_sweep_inner(
        &app,
        "Sweep Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string(), "upside-down".to_string()],
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected an out-of-choices refusal"),
    };
    assert!(err.contains("isn't one of"), "{err}");
}

/// The happy path: a scene swept across a set of a setting's values queues as
/// one tracked suite, marked `Sweep`, and the first value is on its way.
#[test]
fn queue_settings_sweep_queues_the_scene_across_values() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    let ini_path = dir.path().join("settings.ini");
    set_sweep_runner(&app, &ini_path);
    add_scene_with_checkpoint(&app, "Sweep Scene");

    queue_settings_sweep_inner(
        &app,
        "Sweep Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string(), "borderless".to_string()],
    )
    .unwrap();

    let guard = app.lock().unwrap();
    assert!(guard.suite_active, "the sweep must activate a suite");
    assert_eq!(
        guard.suite_kind,
        Some(crate::app::SuiteKind::Sweep("display_mode".to_string())),
        "the suite must be marked as a settings sweep"
    );
    assert_eq!(guard.suite_total, 2, "one pass per swept value");
    assert_eq!(guard.suite_queue.len(), 1, "the first pass has started");
    assert_eq!(
        guard.suite_queue[0].sweep_setting,
        Some(("display_mode".to_string(), "borderless".to_string()))
    );
    let pending = guard.pending_creator_run.as_ref().expect("a launch");
    assert_eq!(
        pending.creator.as_ref().unwrap().values["display_mode"],
        "windowed",
        "the first pass launches the game with its value"
    );
    assert!(guard.settings_pending.is_empty(), "nobody's edits");
}

// ── Weather × settings matrix ────────────────────────────────────────────

/// A scene with both a captured scene state (for the weather axis) and the
/// sweep runner pointed at an isolated settings.ini (for the setting axis) —
/// every weather-settings-matrix happy-path/gate test needs both, since a
/// pass needs to apply each.
fn setup_weather_settings_matrix_scene(
    app: &Arc<Mutex<App>>,
    name: &str,
    ini_path: &std::path::Path,
) {
    add_scene_with_state(app, name);
    set_plugin_dir(app);
    set_sweep_runner(app, ini_path);
}

/// The busy gate: a replay in flight means the matrix's first pass would
/// start on top of whatever is already injecting input.
#[test]
fn queue_weather_settings_matrix_refuses_while_a_replay_is_active() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    setup_weather_settings_matrix_scene(&app, "Wx Scene", &dir.path().join("settings.ini"));
    app.lock().unwrap().input.set_playback_active_for_test(true);
    let err = match queue_weather_settings_matrix_inner(
        &app,
        "Wx Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string()],
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a busy-gate refusal"),
    };
    assert!(err.contains("already running"), "{err}");
    assert!(!app.lock().unwrap().suite_active);
}

/// The checkpoint gate: a scene still being set up must finish before a
/// matrix is queued on top of it.
#[test]
fn queue_weather_settings_matrix_refuses_while_a_checkpoint_is_in_flight() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    setup_weather_settings_matrix_scene(&app, "Wx Scene", &dir.path().join("settings.ini"));
    app.lock().unwrap().checkpoint_apply_in_flight = true;
    let err = match queue_weather_settings_matrix_inner(
        &app,
        "Wx Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string()],
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a checkpoint-gate refusal"),
    };
    assert!(err.contains("checkpoint"), "{err}");
}

/// A suite already running: queueing a matrix on top of it would interleave
/// two queues.
#[test]
fn queue_weather_settings_matrix_refuses_while_a_suite_is_active() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    setup_weather_settings_matrix_scene(&app, "Wx Scene", &dir.path().join("settings.ini"));
    app.lock().unwrap().suite_active = true;
    let err = match queue_weather_settings_matrix_inner(
        &app,
        "Wx Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string()],
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a suite-active refusal"),
    };
    assert!(err.contains("suite"), "{err}");
}

/// The plugin gate: the weather axis needs the companion plugin folder.
#[test]
fn queue_weather_settings_matrix_refuses_without_a_plugin_folder() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    add_scene_with_state(&app, "Wx Scene");
    set_sweep_runner(&app, &dir.path().join("settings.ini"));
    // No plugin dir configured.
    let err = match queue_weather_settings_matrix_inner(
        &app,
        "Wx Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string()],
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a plugin-gate refusal"),
    };
    assert!(err.contains("plugin folder"), "{err}");
}

/// The scene gate: a scene that's gone can't be matrixed.
#[test]
fn queue_weather_settings_matrix_refuses_a_scene_that_is_gone() {
    let app = hermetic_app();
    set_plugin_dir(&app);
    let err = match queue_weather_settings_matrix_inner(
        &app,
        "No Such Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string()],
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a missing-scene refusal"),
    };
    assert!(err.contains("not found"), "{err}");
}

/// The captured-state gate: the weather axis needs a captured scene state.
#[test]
fn queue_weather_settings_matrix_refuses_a_scene_without_a_captured_state() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    add_scene(&app, "No State Scene", vec![]); // no scene_state
    set_plugin_dir(&app);
    set_sweep_runner(&app, &dir.path().join("settings.ini"));
    let err = match queue_weather_settings_matrix_inner(
        &app,
        "No State Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string()],
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a no-captured-state refusal"),
    };
    assert!(err.contains("no captured scene state"), "{err}");
}

/// An unknown setting key is refused — the same check `queue_settings_sweep`
/// does on its own axis.
#[test]
fn queue_weather_settings_matrix_refuses_an_unknown_setting_key() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    setup_weather_settings_matrix_scene(&app, "Wx Scene", &dir.path().join("settings.ini"));
    let err = match queue_weather_settings_matrix_inner(
        &app,
        "Wx Scene".to_string(),
        "no_such_setting".to_string(),
        vec!["windowed".to_string()],
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected an unknown-setting refusal"),
    };
    assert!(err.contains("isn't a setting"), "{err}");
}

/// Empty values are refused rather than starting a suite that runs nothing.
#[test]
fn queue_weather_settings_matrix_refuses_empty_values() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    setup_weather_settings_matrix_scene(&app, "Wx Scene", &dir.path().join("settings.ini"));
    let err = match queue_weather_settings_matrix_inner(
        &app,
        "Wx Scene".to_string(),
        "display_mode".to_string(),
        vec![],
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected an empty-values refusal"),
    };
    assert!(err.contains("at least one value"), "{err}");
}

/// A value outside the setting's choices is refused.
#[test]
fn queue_weather_settings_matrix_refuses_a_value_outside_the_choices() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    setup_weather_settings_matrix_scene(&app, "Wx Scene", &dir.path().join("settings.ini"));
    let err = match queue_weather_settings_matrix_inner(
        &app,
        "Wx Scene".to_string(),
        "display_mode".to_string(),
        vec!["upside-down".to_string()],
        vec!["am_clear".to_string()],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected an out-of-choices refusal"),
    };
    assert!(err.contains("isn't one of"), "{err}");
}

/// Empty weathers (or zero repetitions) are refused the same way an empty
/// plain matrix is.
#[test]
fn queue_weather_settings_matrix_refuses_an_empty_matrix() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    setup_weather_settings_matrix_scene(&app, "Wx Scene", &dir.path().join("settings.ini"));
    let err = match queue_weather_settings_matrix_inner(
        &app,
        "Wx Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string()],
        vec![],
        2,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected an empty-weather refusal"),
    };
    assert!(err.contains("at least one weather"), "{err}");
    let err = match queue_weather_settings_matrix_inner(
        &app,
        "Wx Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string()],
        vec!["am_clear".to_string()],
        0,
    ) {
        Err(e) => e,
        Ok(_) => panic!("expected a zero-repetition refusal"),
    };
    assert!(err.contains("at least one weather"), "{err}");
}

/// The happy path: a scene matrixed across weather × values queues as one
/// tracked suite, marked `WeatherSettingsMatrix`. The first pass launches the
/// game with its value and has its weather staged for when it's up.
#[test]
fn queue_weather_settings_matrix_queues_the_scene_across_both_axes() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    let ini_path = dir.path().join("settings.ini");
    setup_weather_settings_matrix_scene(&app, "Wx Scene", &ini_path);

    queue_weather_settings_matrix_inner(
        &app,
        "Wx Scene".to_string(),
        "display_mode".to_string(),
        vec!["windowed".to_string(), "borderless".to_string()],
        vec!["am_clear".to_string(), "am_rain".to_string()],
        1,
    )
    .unwrap();

    let guard = app.lock().unwrap();
    assert!(guard.suite_active, "the matrix must activate a suite");
    assert_eq!(
        guard.suite_kind,
        Some(crate::app::SuiteKind::WeatherSettingsMatrix(
            "display_mode".to_string()
        )),
        "the suite must be marked as a weather x settings matrix"
    );
    assert_eq!(
        guard.suite_total, 4,
        "2 weathers x 2 values x 1 repetition = 4 passes"
    );
    assert_eq!(guard.suite_queue.len(), 3, "the first pass has started");
    assert_eq!(guard.pending_matrix_weather.as_deref(), Some("am_clear"));
    let pending = guard.pending_creator_run.as_ref().expect("a launch");
    assert_eq!(
        pending.creator.as_ref().unwrap().values["display_mode"],
        "windowed",
        "the first pass launches the game with its value"
    );
    assert!(guard.settings_pending.is_empty(), "nobody's edits");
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

fn cam_waypoint(t_ms: u64, x: f32) -> crate::input_macro::CamWaypoint {
    crate::input_macro::CamWaypoint {
        above_ground: None,
        t_ms,
        x,
        y: 0.0,
        z: 0.0,
        pitch: 0.0,
        yaw: 0.0,
        leg_ms_override: None,
        label: None,
    }
}

/// `x` doubles as a stable identity marker through these tests — distinct
/// from `t_ms`, which `remove_cam_waypoint`/`move_cam_waypoint_*` rewrite on
/// every call — so assertions can tell which stop ended up where without
/// depending on the very field being recomputed.
fn pending_with_waypoints(app: &Arc<Mutex<App>>, xs: &[f32]) {
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro {
        category: "Freecam".to_string(),
        cam_waypoints: xs
            .iter()
            .enumerate()
            .map(|(i, &x)| cam_waypoint(i as u64 * 3_000, x))
            .collect(),
        ..Default::default()
    });
}

#[test]
fn remove_cam_waypoint_deletes_by_index_and_renumbers_t_ms() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);

    let state = remove_cam_waypoint_inner(&app, 1).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 2);
    let guard = app.lock().unwrap();
    let remaining = &guard.pending_macro.as_ref().unwrap().cam_waypoints;
    assert_eq!(
        remaining.iter().map(|w| w.x).collect::<Vec<_>>(),
        vec![1.0, 3.0]
    );
    assert_eq!(
        remaining.iter().map(|w| w.t_ms).collect::<Vec<_>>(),
        vec![0, 3_000]
    );
}

#[test]
fn remove_cam_waypoint_out_of_range_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    let state = remove_cam_waypoint_inner(&app, 5).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 2);
}

#[test]
fn remove_cam_waypoint_with_no_pending_scene_is_a_no_op() {
    let app = hermetic_app();
    let state = remove_cam_waypoint_inner(&app, 0).unwrap();
    assert!(state.pending.is_none());
}

#[test]
fn move_cam_waypoint_up_swaps_with_the_previous_stop() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);

    move_cam_waypoint_up_inner(&app, 2).unwrap();
    let order = app
        .lock()
        .unwrap()
        .pending_macro
        .as_ref()
        .unwrap()
        .cam_waypoints
        .iter()
        .map(|w| w.x)
        .collect::<Vec<_>>();
    assert_eq!(order, vec![1.0, 3.0, 2.0]);
}

#[test]
fn move_cam_waypoint_up_on_the_first_stop_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    move_cam_waypoint_up_inner(&app, 0).unwrap();
    let order = app
        .lock()
        .unwrap()
        .pending_macro
        .as_ref()
        .unwrap()
        .cam_waypoints
        .iter()
        .map(|w| w.x)
        .collect::<Vec<_>>();
    assert_eq!(order, vec![1.0, 2.0]);
}

#[test]
fn move_cam_waypoint_down_swaps_with_the_next_stop() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);

    move_cam_waypoint_down_inner(&app, 0).unwrap();
    let order = app
        .lock()
        .unwrap()
        .pending_macro
        .as_ref()
        .unwrap()
        .cam_waypoints
        .iter()
        .map(|w| w.x)
        .collect::<Vec<_>>();
    assert_eq!(order, vec![2.0, 1.0, 3.0]);
}

#[test]
fn move_cam_waypoint_down_on_the_last_stop_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    move_cam_waypoint_down_inner(&app, 1).unwrap();
    let order = app
        .lock()
        .unwrap()
        .pending_macro
        .as_ref()
        .unwrap()
        .cam_waypoints
        .iter()
        .map(|w| w.x)
        .collect::<Vec<_>>();
    assert_eq!(order, vec![1.0, 2.0]);
}

#[test]
fn move_cam_waypoint_down_on_an_empty_list_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[]);

    // `index >= len - 1` would underflow on an empty Vec if len() - 1 were
    // computed unconditionally — this guards that the `is_empty` short
    // circuit actually runs first.
    let state = move_cam_waypoint_down_inner(&app, 0).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 0);
}

// ── Freecam start toast ───────────────────────────────────────────────────

#[test]
fn freecam_start_toast_names_the_configured_hotkey() {
    assert_eq!(
        freecam_start_toast(Some("F8")),
        "Freecam scene started — press F8 to add a waypoint"
    );
}

#[test]
fn freecam_start_toast_warns_when_no_hotkey_is_set() {
    let toast = freecam_start_toast(None);
    assert!(toast.contains("no waypoint hotkey set"));
    assert!(toast.contains("+ Add camera waypoint"));
    assert!(toast.contains("App settings"));
}

#[test]
fn undo_cam_waypoint_removes_the_last_stop_and_renumbers() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);

    let state = undo_cam_waypoint_inner(&app).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 2);
    let guard = app.lock().unwrap();
    let remaining = &guard.pending_macro.as_ref().unwrap().cam_waypoints;
    assert_eq!(
        remaining.iter().map(|w| w.x).collect::<Vec<_>>(),
        vec![1.0, 2.0]
    );
}

#[test]
fn undo_cam_waypoint_on_an_empty_flythrough_is_a_silent_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[]);

    let state = undo_cam_waypoint_inner(&app).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 0);
    assert!(
        state.message.is_none(),
        "nothing to undo mid-flythrough shouldn't warn"
    );
}

#[test]
fn undo_cam_waypoint_with_no_pending_scene_warns() {
    let app = hermetic_app();
    let state = undo_cam_waypoint_inner(&app).unwrap();
    assert!(state.pending.is_none());
    let msg = state
        .message
        .expect("pressing undo with nothing being authored should say so");
    assert!(msg.text.contains("No freecam flythrough is being authored"));
}

// ── Per-leg authored duration ────────────────────────────────────────────

#[test]
fn set_cam_waypoint_leg_overrides_just_that_stop_and_renumbers() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);

    let state = set_cam_waypoint_leg_inner(&app, 1, 1_500).unwrap();
    assert_eq!(state.pending.unwrap().last_cam_waypoint_leg_ms, Some(3_000));
    let guard = app.lock().unwrap();
    let wps = &guard.pending_macro.as_ref().unwrap().cam_waypoints;
    // Stop 1's own override shortens the gap feeding into it; stop 2's own
    // (still-default) leg is untouched, so it adds the same 3_000 after the
    // new, shorter t_ms — not blanket-renumbered back to even spacing.
    assert_eq!(
        wps.iter().map(|w| w.t_ms).collect::<Vec<_>>(),
        vec![0, 1_500, 4_500]
    );
}

#[test]
fn set_cam_waypoint_leg_clamps_to_the_authorable_range() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    set_cam_waypoint_leg_inner(&app, 1, 999_999).unwrap();
    let guard = app.lock().unwrap();
    assert_eq!(
        guard.pending_macro.as_ref().unwrap().cam_waypoints[1].t_ms,
        MAX_LEG_MS
    );
}

#[test]
fn set_cam_waypoint_leg_on_the_first_stop_warns_instead_of_setting() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    let state = set_cam_waypoint_leg_inner(&app, 0, 1_000).unwrap();
    let msg = state.message.expect("index 0 has no leg of its own");
    assert!(msg.text.contains("first stop has no travel time"));
    let guard = app.lock().unwrap();
    assert_eq!(
        guard.pending_macro.as_ref().unwrap().cam_waypoints[0].t_ms,
        0
    );
}

#[test]
fn set_cam_waypoint_leg_out_of_range_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    let state = set_cam_waypoint_leg_inner(&app, 5, 1_000).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 2);
}

/// An override travels with its stop through a later remove — the whole
/// point of storing it on the waypoint itself instead of recomputing
/// everything from scratch.
#[test]
fn a_leg_override_survives_removing_an_earlier_stop() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);
    set_cam_waypoint_leg_inner(&app, 2, 5_000).unwrap();

    remove_cam_waypoint_inner(&app, 0).unwrap();
    let guard = app.lock().unwrap();
    let wps = &guard.pending_macro.as_ref().unwrap().cam_waypoints;
    assert_eq!(wps.iter().map(|w| w.x).collect::<Vec<_>>(), vec![2.0, 3.0]);
    // Stop "3.0" kept its own 5_000ms override even though its index and the
    // stop before it both changed.
    assert_eq!(wps[1].t_ms, 5_000);
}

#[test]
fn adjust_last_cam_waypoint_leg_nudges_up_and_down() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    let state = adjust_last_cam_waypoint_leg_inner(&app, 250).unwrap();
    assert_eq!(state.pending.unwrap().last_cam_waypoint_leg_ms, Some(3_250));
    let state = adjust_last_cam_waypoint_leg_inner(&app, -500).unwrap();
    assert_eq!(state.pending.unwrap().last_cam_waypoint_leg_ms, Some(2_750));
}

#[test]
fn adjust_last_cam_waypoint_leg_clamps_at_the_floor() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    adjust_last_cam_waypoint_leg_inner(&app, -10_000).unwrap();
    let guard = app.lock().unwrap();
    assert_eq!(
        guard.pending_macro.as_ref().unwrap().cam_waypoints[1].t_ms,
        MIN_LEG_MS
    );
}

#[test]
fn adjust_last_cam_waypoint_leg_with_only_one_stop_warns() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0]);

    let state = adjust_last_cam_waypoint_leg_inner(&app, 250).unwrap();
    let msg = state
        .message
        .expect("the first stop has no travel time to adjust");
    assert!(msg.text.contains("Add a second waypoint"));
}

#[test]
fn adjust_last_cam_waypoint_leg_with_no_pending_scene_warns() {
    let app = hermetic_app();
    let state = adjust_last_cam_waypoint_leg_inner(&app, 250).unwrap();
    let msg = state
        .message
        .expect("nudging with nothing being authored should say so");
    assert!(msg.text.contains("No freecam flythrough is being authored"));
}

// ── Vehicle/weapon catalog listing (picker data) ─────────────────────────

#[test]
fn list_vehicle_catalog_returns_every_row() {
    let rows = list_vehicle_catalog().unwrap();
    assert_eq!(rows.len(), crate::vehicle_catalog::all().len());
}

#[test]
fn every_vehicle_in_the_list_can_be_picked() {
    assert!(list_vehicle_catalog().unwrap().iter().all(|r| r.resolvable));
}

#[test]
fn list_vehicle_catalog_display_falls_back_to_name() {
    let rows = list_vehicle_catalog().unwrap();
    // Every display label is non-empty, whether it came from `title=` or the
    // bare `name` fallback.
    assert!(rows.iter().all(|r| !r.display.is_empty()));
}

#[test]
fn list_weapon_catalog_returns_every_row() {
    let rows = list_weapon_catalog().unwrap();
    assert_eq!(rows.len(), crate::weapon_catalog::all().len());
}

#[test]
fn list_weapon_catalog_flags_weapons_resolvable_and_variants_not() {
    let rows = list_weapon_catalog().unwrap();
    let resolvable = rows.iter().filter(|r| r.resolvable).count();
    // Mirrors weapon_catalog's own "130 weapons / 130 variants" split.
    assert_eq!(resolvable, 130);

    let duke = rows
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case("Duke 1922"))
        .expect("Duke 1922 is a plain weapon");
    assert!(duke.resolvable);

    let variant = rows
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case("The Silver 1922"))
        .expect("The Silver 1922 is a unique variant");
    assert!(!variant.resolvable);
}

// ── Give/spawn-by-name (the picker's "do it now" action) ─────────────────

#[test]
fn give_weapon_by_name_warns_with_no_plugin_dir_configured() {
    let app = hermetic_app();
    let state = give_weapon_by_name_inner(&app, "Duke 1922".to_string()).unwrap();
    let msg = state.message.expect("should warn about the missing dir");
    assert!(
        msg.text
            .contains("no ViceBenchNatives plugin folder configured")
    );
}

#[test]
fn give_weapon_by_name_rejects_an_unresolvable_name_without_touching_the_plugin() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    app.lock().unwrap().config.vicehook_plugin_dir = Some(dir.path().to_path_buf());

    let state = give_weapon_by_name_inner(&app, "not-a-weapon".to_string()).unwrap();
    let msg = state.message.expect("should report the resolve failure");
    assert!(msg.text.contains("Can't give"));
    assert!(
        !dir.path().join("vicebench-command.json").exists(),
        "a resolve failure must never write a plugin command file"
    );
}

#[test]
fn give_weapon_by_name_rejects_a_unique_variant_without_touching_the_plugin() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    app.lock().unwrap().config.vicehook_plugin_dir = Some(dir.path().to_path_buf());

    // "The Silver 1922" is a unique variant (see weapon_catalog's module
    // docs) — resolve() errors for it, naming the base weapon instead.
    let state = give_weapon_by_name_inner(&app, "The Silver 1922".to_string()).unwrap();
    let msg = state.message.expect("should report the resolve failure");
    assert!(
        msg.text.contains("Duke 1922"),
        "unexpected message: {}",
        msg.text
    );
    assert!(!dir.path().join("vicebench-command.json").exists());
}

#[test]
fn give_weapon_by_name_resolves_then_gives_on_the_happy_path() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    app.lock().unwrap().config.vicehook_plugin_dir = Some(dir.path().to_path_buf());

    let plugin = crate::vicehook_plugin::fake_plugin(dir.path().to_path_buf(), 1, r#"{"ok":true}"#);
    let state = give_weapon_by_name_inner(&app, "Duke 1922".to_string()).unwrap();
    let recorded = plugin.join().unwrap();

    let msg = state.message.expect("should confirm the give");
    assert!(
        msg.text.contains("Gave"),
        "unexpected message: {}",
        msg.text
    );
    let command: serde_json::Value = serde_json::from_str(&recorded[0]).unwrap();
    assert_eq!(command["action"], "give_weapon");
    assert_eq!(command["weapon_hash"], 0x6370_1876u32);
}

#[test]
fn spawn_vehicle_by_name_warns_with_no_plugin_dirs_configured() {
    let app = hermetic_app();
    let state = spawn_vehicle_by_name_inner(&app, "tempesta".to_string()).unwrap();
    let msg = state.message.expect("should warn about the missing dirs");
    assert!(msg.text.contains("Can't spawn a vehicle"));
}

#[test]
fn spawn_vehicle_by_name_rejects_an_unresolvable_name_without_touching_either_plugin() {
    let vicehook_dir = tempfile::tempdir().unwrap();
    let kerosene_dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.vicehook_plugin_dir = Some(vicehook_dir.path().to_path_buf());
        guard.config.kerosene_addon_dir = Some(kerosene_dir.path().to_path_buf());
    }

    let state = spawn_vehicle_by_name_inner(&app, "not-a-vehicle".to_string()).unwrap();
    let msg = state.message.expect("should report the resolve failure");
    assert!(msg.text.contains("Can't spawn"));
    assert!(!vicehook_dir.path().join("vicebench-command.json").exists());
    assert!(!kerosene_dir.path().join("vicebench-command.json").exists());
}

#[test]
fn spawn_vehicle_by_name_reads_position_then_spawns_on_the_happy_path() {
    let vicehook_dir = tempfile::tempdir().unwrap();
    let kerosene_dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.vicehook_plugin_dir = Some(vicehook_dir.path().to_path_buf());
        guard.config.kerosene_addon_dir = Some(kerosene_dir.path().to_path_buf());
    }

    let position_plugin = crate::vicehook_plugin::fake_plugin(
        vicehook_dir.path().to_path_buf(),
        1,
        r#"{"ok":true,"x":11.0,"y":22.0,"z":33.0,"heading":1.5}"#,
    );
    let spawn_plugin =
        crate::vicehook_plugin::fake_plugin(kerosene_dir.path().to_path_buf(), 1, r#"{"ok":true}"#);

    let state = spawn_vehicle_by_name_inner(&app, "tempesta".to_string()).unwrap();

    let position_recorded = position_plugin.join().unwrap();
    let spawn_recorded = spawn_plugin.join().unwrap();

    let msg = state.message.expect("should confirm the spawn");
    assert!(
        msg.text.contains("Spawned"),
        "unexpected message: {}",
        msg.text
    );

    let position_cmd: serde_json::Value = serde_json::from_str(&position_recorded[0]).unwrap();
    assert_eq!(position_cmd["action"], "get_position");

    let spawn_cmd: serde_json::Value = serde_json::from_str(&spawn_recorded[0]).unwrap();
    assert_eq!(spawn_cmd["x"], 11.0);
    assert_eq!(spawn_cmd["y"], 22.0);
    assert_eq!(spawn_cmd["z"], 33.0);
    assert_eq!(spawn_cmd["heading"], 1.5);
}

#[test]
fn spawn_vehicle_by_name_reports_a_position_read_failure_without_spawning() {
    let vicehook_dir = tempfile::tempdir().unwrap();
    let kerosene_dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    {
        let mut guard = app.lock().unwrap();
        guard.config.vicehook_plugin_dir = Some(vicehook_dir.path().to_path_buf());
        guard.config.kerosene_addon_dir = Some(kerosene_dir.path().to_path_buf());
    }

    // The position plugin answers but reports failure — the spawn must never
    // be attempted (no model key goes anywhere near the kerosene dir).
    let position_plugin = crate::vicehook_plugin::fake_plugin(
        vicehook_dir.path().to_path_buf(),
        1,
        r#"{"ok":false,"message":"no player"}"#,
    );

    let state = spawn_vehicle_by_name_inner(&app, "tempesta".to_string()).unwrap();
    position_plugin.join().unwrap();

    let msg = state.message.expect("should report the position failure");
    assert!(
        msg.text.contains("position"),
        "unexpected message: {}",
        msg.text
    );
    assert!(!kerosene_dir.path().join("vicebench-command.json").exists());
}

// ── Adversarial / boundary-condition coverage ────────────────────────────
//
// The tests below target boundary and degenerate inputs across the command
// surface (empty/garbage catalog queries, large waypoint batches, duplicate
// and Unicode labels, zero-length legs, and the give/spawn-now-must-never-
// touch-SceneState guardrail) rather than new feature behavior. See the PR
// description for the full rationale per group.

// ── Catalog resolution: empty / unknown / case / whitespace / garbage ────

#[test]
fn resolve_vehicle_name_rejects_the_empty_string() {
    let err = resolve_vehicle_name(String::new()).unwrap_err();
    assert!(err.contains("no vehicle named"), "unexpected error: {err}");
}

#[test]
fn resolve_vehicle_name_rejects_a_whitespace_only_string() {
    let err = resolve_vehicle_name("   ".to_string()).unwrap_err();
    assert!(err.contains("no vehicle named"), "unexpected error: {err}");
}

#[test]
fn resolve_vehicle_name_rejects_an_unknown_name() {
    let err = resolve_vehicle_name("totally-not-a-vehicle".to_string()).unwrap_err();
    assert!(err.contains("no vehicle named"), "unexpected error: {err}");
}

#[test]
fn resolve_vehicle_name_is_case_and_whitespace_insensitive_through_the_command() {
    // "tempesta" is a verified, override-keyed row (used elsewhere in this
    // file's spawn_vehicle_by_name tests) — same key regardless of case/pad.
    let plain = resolve_vehicle_name("tempesta".to_string()).unwrap();
    let padded_mixed = resolve_vehicle_name("  TeMpEsTa  ".to_string()).unwrap();
    assert_eq!(plain, padded_mixed);
}

#[test]
fn resolve_vehicle_name_rejects_an_extremely_long_garbage_string_without_panicking() {
    let garbage = "z".repeat(200_000);
    let err = resolve_vehicle_name(garbage).unwrap_err();
    assert!(err.contains("no vehicle named"));
}

#[test]
fn resolve_weapon_name_rejects_the_empty_string() {
    let err = resolve_weapon_name(String::new()).unwrap_err();
    assert!(err.contains("no weapon named"), "unexpected error: {err}");
}

#[test]
fn resolve_weapon_name_rejects_an_unknown_name() {
    let err = resolve_weapon_name("not-a-weapon".to_string()).unwrap_err();
    assert!(err.contains("no weapon named"), "unexpected error: {err}");
}

#[test]
fn resolve_weapon_name_is_case_and_whitespace_insensitive_through_the_command() {
    let plain = resolve_weapon_name("Duke 1922".to_string()).unwrap();
    let padded_mixed = resolve_weapon_name("  duke 1922  ".to_string()).unwrap();
    assert_eq!(plain, padded_mixed);
}

#[test]
fn resolve_weapon_name_rejects_an_extremely_long_unicode_garbage_string_without_panicking() {
    // Multi-byte chars repeated well past any reasonable name length — must
    // not panic on a char-boundary slice or similar while formatting the
    // "no weapon named {name:?}" error.
    let garbage = "🔫".repeat(50_000);
    let err = resolve_weapon_name(garbage).unwrap_err();
    assert!(err.contains("no weapon named"));
}

// ── Large waypoint counts: batch remove / reorder at scale ───────────────

#[test]
fn remove_cam_waypoints_handles_a_large_batch_with_duplicate_and_out_of_order_indices() {
    let app = hermetic_app();
    let n = 250usize;
    let xs: Vec<f32> = (0..n).map(|i| i as f32).collect();
    pending_with_waypoints(&app, &xs);

    // Deliberately out of order and with duplicates, mixing first/middle/last
    // positions — the exact shape `remove_cam_waypoints_inner`'s own doc
    // comment says highest-index-first removal makes safe.
    let indices = vec![249, 0, 100, 100, 5, 0, 200, 249, 1, 248];
    let state = remove_cam_waypoints_inner(&app, indices.clone()).unwrap();

    let mut unique_sorted = indices.clone();
    unique_sorted.sort_unstable();
    unique_sorted.dedup();
    let expected_remaining = n - unique_sorted.len();
    assert_eq!(
        state.pending.unwrap().cam_waypoint_count,
        expected_remaining
    );

    let guard = app.lock().unwrap();
    let wps = &guard.pending_macro.as_ref().unwrap().cam_waypoints;
    let remaining_xs: Vec<f32> = wps.iter().map(|w| w.x).collect();
    let expected_xs: Vec<f32> = xs
        .iter()
        .enumerate()
        .filter(|(i, _)| !unique_sorted.contains(i))
        .map(|(_, &x)| x)
        .collect();
    assert_eq!(
        remaining_xs, expected_xs,
        "every originally-selected index (deduped) must be gone, and nothing else"
    );

    // Renumbering ran over the whole surviving list: t_ms starts at 0 and is
    // strictly increasing, with no gap or overlap introduced by the batch
    // removal (would show up as an O(n^2) index-shift bug).
    let t_ms: Vec<u64> = wps.iter().map(|w| w.t_ms).collect();
    assert_eq!(t_ms[0], 0);
    assert!(t_ms.windows(2).all(|w| w[1] > w[0]));
}

#[test]
fn remove_cam_waypoints_with_every_index_out_of_range_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);
    let state = remove_cam_waypoints_inner(&app, vec![50, 51, 52]).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 3);
}

#[test]
fn remove_cam_waypoints_with_an_empty_index_list_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);
    let state = remove_cam_waypoints_inner(&app, vec![]).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 3);
}

#[test]
fn reorder_cam_waypoints_handles_a_large_waypoint_count() {
    let app = hermetic_app();
    let n = 220usize;
    let xs: Vec<f32> = (0..n).map(|i| i as f32).collect();
    pending_with_waypoints(&app, &xs);

    // Full reversal: the stop that was at position `n - 1 - i` moves to `i`.
    let new_order: Vec<usize> = (0..n).rev().collect();
    let state = reorder_cam_waypoints_inner(&app, new_order).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, n);

    let guard = app.lock().unwrap();
    let wps = &guard.pending_macro.as_ref().unwrap().cam_waypoints;
    let order: Vec<f32> = wps.iter().map(|w| w.x).collect();
    let expected: Vec<f32> = (0..n).rev().map(|i| i as f32).collect();
    assert_eq!(order, expected);

    let t_ms: Vec<u64> = wps.iter().map(|w| w.t_ms).collect();
    assert_eq!(t_ms[0], 0);
    assert!(t_ms.windows(2).all(|w| w[1] > w[0]));
}

#[test]
fn reorder_cam_waypoints_refuses_a_permutation_with_a_duplicate_index() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);
    let state = reorder_cam_waypoints_inner(&app, vec![0, 0, 2]).unwrap();
    let msg = state.message.expect("a malformed reorder must warn");
    assert!(msg.text.contains("didn't match the list"));
    // Refused, so the original order must be untouched.
    let guard = app.lock().unwrap();
    let order: Vec<f32> = guard
        .pending_macro
        .as_ref()
        .unwrap()
        .cam_waypoints
        .iter()
        .map(|w| w.x)
        .collect();
    assert_eq!(order, vec![1.0, 2.0, 3.0]);
}

#[test]
fn reorder_cam_waypoints_refuses_a_permutation_that_is_the_wrong_length() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);
    let state = reorder_cam_waypoints_inner(&app, vec![0, 1]).unwrap();
    let msg = state.message.expect("a short permutation must warn");
    assert!(msg.text.contains("didn't match the list"));
}

#[test]
fn reorder_cam_waypoints_refuses_an_out_of_range_entry() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);
    let state = reorder_cam_waypoints_inner(&app, vec![0, 1, 9]).unwrap();
    let msg = state.message.expect("an out-of-range entry must warn");
    assert!(msg.text.contains("didn't match the list"));
}

// ── Labels: empty / duplicate / Unicode ──────────────────────────────────

#[test]
fn set_cam_waypoint_label_blank_clears_it_back_to_none() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    set_cam_waypoint_label_inner(&app, 0, "Rooftop".to_string()).unwrap();
    set_cam_waypoint_label_inner(&app, 0, "   ".to_string()).unwrap();
    let guard = app.lock().unwrap();
    assert_eq!(
        guard.pending_macro.as_ref().unwrap().cam_waypoints[0].label,
        None
    );
}

#[test]
fn set_cam_waypoint_label_allows_a_label_identical_to_another_stops() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    set_cam_waypoint_label_inner(&app, 0, "Start".to_string()).unwrap();
    let state = set_cam_waypoint_label_inner(&app, 1, "Start".to_string()).unwrap();
    let rows = state.pending.unwrap().cam_waypoints;
    assert_eq!(rows[0].label.as_deref(), Some("Start"));
    assert_eq!(rows[1].label.as_deref(), Some("Start"));
}

#[test]
fn set_cam_waypoint_label_accepts_unicode_and_emoji_without_panicking() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    let label = "🚀 展望台 café — über-cool spot";
    let state = set_cam_waypoint_label_inner(&app, 0, label.to_string()).unwrap();
    let rows = state.pending.unwrap().cam_waypoints;
    assert_eq!(rows[0].label.as_deref(), Some(label));
}

#[test]
fn set_cam_waypoint_label_out_of_range_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    let state = set_cam_waypoint_label_inner(&app, 5, "whatever".to_string()).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 2);
}

#[test]
fn set_cam_waypoint_label_with_no_pending_scene_warns() {
    let app = hermetic_app();
    let state = set_cam_waypoint_label_inner(&app, 0, "x".to_string()).unwrap();
    let msg = state
        .message
        .expect("labeling with nothing being authored should say so");
    assert!(msg.text.contains("No freecam flythrough is being authored"));
}

// ── Zero-length legs ──────────────────────────────────────────────────────

#[test]
fn set_cam_waypoint_leg_zero_clamps_to_the_floor_instead_of_a_zero_length_leg() {
    // `leg_ms` is unsigned, so "negative" isn't representable at this
    // boundary — 0 is the actual adversarial floor here, and it must clamp
    // to MIN_LEG_MS rather than produce a zero-length leg that could divide
    // by zero in any downstream timing/playback math.
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    let state = set_cam_waypoint_leg_inner(&app, 1, 0).unwrap();
    assert_eq!(
        state.pending.unwrap().last_cam_waypoint_leg_ms,
        Some(MIN_LEG_MS)
    );
    let guard = app.lock().unwrap();
    assert_eq!(
        guard.pending_macro.as_ref().unwrap().cam_waypoints[1].t_ms,
        MIN_LEG_MS
    );
}

#[test]
fn adjust_last_cam_waypoint_leg_with_an_extreme_negative_delta_clamps_not_panics() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    // i64::MIN never overflows here (the current leg is a small positive
    // u64 cast to i64, and adding a very negative number only brings it
    // closer to zero) — this pins that the clamp, not the addition, is what
    // keeps this panic-free.
    let state = adjust_last_cam_waypoint_leg_inner(&app, i64::MIN).unwrap();
    assert_eq!(
        state.pending.unwrap().last_cam_waypoint_leg_ms,
        Some(MIN_LEG_MS)
    );
}

#[test]
fn adjust_last_cam_waypoint_leg_with_an_extreme_positive_delta_clamps_not_panics() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    let state = adjust_last_cam_waypoint_leg_inner(&app, i64::MAX).unwrap();
    assert_eq!(
        state.pending.unwrap().last_cam_waypoint_leg_ms,
        Some(MAX_LEG_MS)
    );
}

// ── Give/spawn-now must never mutate SceneState ──────────────────────────

/// The hard guardrail from the catalog-picker PR: `give_weapon_by_name`/
/// `spawn_vehicle_by_name` arm/spawn in-game immediately but must NEVER touch
/// the pending scene's `SceneState` — only the capture-flow commands do. This
/// interleaves a `capture_scene_state` call, a `give_weapon_by_name` call,
/// and a second `capture_scene_state` call, and confirms the give in the
/// middle left the captured scene_state completely alone (same fields, same
/// values) even though it ran against the same pending scene and the same
/// ViceHook plugin directory.
#[test]
fn give_weapon_by_name_between_two_captures_never_mutates_scene_state() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    app.lock().unwrap().config.vicehook_plugin_dir = Some(dir.path().to_path_buf());
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro {
        name: "Beach Patrol".to_string(),
        ..Default::default()
    });

    // First capture: position + weapon + wanted level land on scene_state.
    let capture_plugin = crate::vicehook_plugin::fake_plugin(
        dir.path().to_path_buf(),
        3,
        r#"{"ok":true,"x":1.0,"y":2.0,"z":3.0,"heading":90.0,"weapon_hash":111,"wanted_level":2}"#,
    );
    capture_scene_state_inner(&app).unwrap();
    capture_plugin.join().unwrap();

    let state_after_first_capture = app
        .lock()
        .unwrap()
        .pending_macro
        .as_ref()
        .unwrap()
        .scene_state
        .clone();
    assert!(state_after_first_capture.is_some());

    // "Give now" in between — arms a weapon immediately, must not touch
    // scene_state at all (not even the captured weapon_hash field).
    let give_plugin =
        crate::vicehook_plugin::fake_plugin(dir.path().to_path_buf(), 1, r#"{"ok":true}"#);
    give_weapon_by_name_inner(&app, "Duke 1922".to_string()).unwrap();
    give_plugin.join().unwrap();

    let state_after_give = app
        .lock()
        .unwrap()
        .pending_macro
        .as_ref()
        .unwrap()
        .scene_state
        .clone();
    assert_eq!(
        serde_json::to_string(&state_after_first_capture).unwrap(),
        serde_json::to_string(&state_after_give).unwrap(),
        "give_weapon_by_name must never mutate the pending scene's SceneState"
    );

    // Second capture, same payload: scene_state must land unchanged (not
    // double-applied, not corrupted by the intervening give call).
    let capture_plugin_2 = crate::vicehook_plugin::fake_plugin(
        dir.path().to_path_buf(),
        3,
        r#"{"ok":true,"x":1.0,"y":2.0,"z":3.0,"heading":90.0,"weapon_hash":111,"wanted_level":2}"#,
    );
    capture_scene_state_inner(&app).unwrap();
    capture_plugin_2.join().unwrap();

    let state_after_second_capture = app
        .lock()
        .unwrap()
        .pending_macro
        .as_ref()
        .unwrap()
        .scene_state
        .clone();
    assert_eq!(
        serde_json::to_string(&state_after_first_capture).unwrap(),
        serde_json::to_string(&state_after_second_capture).unwrap(),
        "repeated captures of the same state must be idempotent"
    );
}

const LANDED: &str = r#"{"ok":true,"x":101.5,"y":202.5,"z":63.2,"heading":1.25,"water":false,"message":"teleported"}"#;

/// The scene's start is where the player really landed, height included, not
/// the catalog's flat point.
#[test]
fn teleporting_to_a_location_records_the_landing_as_the_scenes_start() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    {
        let mut a = app.lock().unwrap();
        a.config.vicehook_plugin_dir = Some(dir.path().to_path_buf());
        a.pending_macro = Some(Macro::default());
    }
    let plugin = crate::vicehook_plugin::fake_plugin(dir.path().to_path_buf(), 2, LANDED);
    teleport_to_catalog_location_inner(&app, 101.0, 202.0, "place-1".to_string()).unwrap();
    plugin.join().unwrap();

    let a = app.lock().unwrap();
    let state = a
        .pending_macro
        .as_ref()
        .unwrap()
        .scene_state
        .as_ref()
        .unwrap();
    assert_eq!(
        (state.x, state.y, state.z, state.heading),
        (101.5, 202.5, 63.2, 1.25)
    );
    assert_eq!(state.location_catalog_id.as_deref(), Some("place-1"));
}

/// Without a landing the old height belongs to some other place, so it goes.
#[test]
fn a_location_that_could_not_be_reached_drops_the_scenes_old_height() {
    let app = hermetic_app();
    app.lock().unwrap().pending_macro = Some(Macro {
        scene_state: Some(SceneState {
            z: 88.0,
            ..SceneState::default()
        }),
        ..Macro::default()
    });
    let state =
        teleport_to_catalog_location_inner(&app, 101.0, 202.0, "place-1".to_string()).unwrap();
    assert!(state.message.unwrap().text.contains("Can't teleport"));

    let a = app.lock().unwrap();
    let state = a
        .pending_macro
        .as_ref()
        .unwrap()
        .scene_state
        .as_ref()
        .unwrap();
    assert_eq!((state.x, state.y, state.z), (101.0, 202.0, 0.0));
}

#[test]
fn teleporting_works_with_no_scene_being_built() {
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    app.lock().unwrap().config.vicehook_plugin_dir = Some(dir.path().to_path_buf());
    let plugin = crate::vicehook_plugin::fake_plugin(dir.path().to_path_buf(), 2, LANDED);
    let state =
        teleport_to_catalog_location_inner(&app, 101.0, 202.0, "place-1".to_string()).unwrap();
    plugin.join().unwrap();
    assert_eq!(state.message.unwrap().text, "Teleported.");
    assert!(app.lock().unwrap().pending_macro.is_none());
}
