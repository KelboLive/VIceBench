#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]

use super::*;
use crate::app::App;
use crate::commands::*;
use std::sync::{Arc, Mutex};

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

/// A saved scene is slotted into the list without reading the others again.
#[test]
fn a_saved_scene_takes_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let scene = |name: &str, day: u32| crate::input_macro::Macro {
        name: name.to_string(),
        created_at: format!("2026-01-{day:02}T12:00:00+00:00"),
        ..Default::default()
    };
    let app = hermetic_app();
    let mut a = app.lock().unwrap();
    a.config.scenes_dir = dir.path().to_path_buf();
    for (name, day) in [("old", 1), ("newer", 5)] {
        scene(name, day).save(dir.path()).unwrap();
    }
    a.refresh_scenes();
    a.selected_scene = Some(1);

    let names = |a: &crate::app::App| -> Vec<String> {
        a.scenes.iter().map(|(_, m)| m.name.clone()).collect()
    };
    let path = scene("between", 3).save(dir.path()).unwrap();
    a.scene_saved(path);
    assert_eq!(names(&a), ["newer", "between", "old"]);
    assert_eq!(a.selected_scene, Some(2), "still on the old one");

    // Saved again: the same scene, not a second one.
    let path = scene("old", 9).save(dir.path()).unwrap();
    a.scene_saved(path);
    assert_eq!(names(&a), ["old", "newer", "between"]);
    assert_eq!(a.selected_scene, Some(0));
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
            cam_smooth: false,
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
            .contains("Capturing a weapon needs the VIceBench plugin"),
        "unexpected message: {}",
        msg.text
    );
    assert!(
        msg.text.contains("Capturing a vehicle needs Kerosene"),
        "unexpected message: {}",
        msg.text
    );
    assert!(
        msg.text
            .contains("Capturing the wanted level needs the VIceBench plugin"),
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
            .contains("Capturing the wanted level needs the VIceBench plugin"),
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
