#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]

use super::*;
use crate::app::App;
use crate::commands::*;
use std::sync::{Arc, Mutex};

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
    let waypoints = [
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
    crate::input_macro::Macro {
        name: "Downtown Loop".to_string(),
        category: "Driving (route)".to_string(),
        scene_state: waypoints.first().map(|at| SceneState {
            x: at.x,
            y: at.y,
            z: at.z,
            heading: at.heading,
            ..Default::default()
        }),
        waypoints: waypoints.to_vec(),
        ..Default::default()
    }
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
            .contains("An orbit needs the VIceBench plugin"),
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

/// Scenes name themselves, so someone else's is easily called the same as one
/// of yours. Importing it must never replace yours.
#[test]
fn importing_never_replaces_a_scene_of_yours() {
    use crate::input_macro::{Macro, Waypoint};
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    let scene = |name: &str, x: f32| Macro {
        name: name.to_string(),
        waypoints: vec![Waypoint {
            t_ms: 0,
            x,
            y: 0.0,
            z: 0.0,
            heading: 0.0,
        }],
        ..Macro::default()
    };
    scene("Beach Patrol", 1.0).save(dir.path()).unwrap();
    {
        let mut a = app.lock().unwrap();
        a.config.scenes_dir = dir.path().to_path_buf();
        a.refresh_scenes();
    }
    let import =
        |theirs: &Macro| add_scene_inner(&app, &serde_json::to_string(theirs).unwrap()).unwrap();
    let names = |state: &AppState| {
        let mut names: Vec<_> = state.scenes.iter().map(|s| s.name.clone()).collect();
        names.sort();
        names
    };

    // The very same name, another route.
    let state = import(&scene("Beach Patrol", 2.0));
    assert_eq!(names(&state), ["Beach Patrol", "Beach Patrol 2"]);
    assert!(state.message.unwrap().text.contains("\"Beach Patrol 2\""));
    // One that would only end up as the same file.
    let state = import(&scene("Beach_Patrol", 3.0));
    assert_eq!(state.scenes.len(), 3);
    // The same file again adds nothing.
    let state = import(&scene("Beach Patrol", 1.0));
    assert_eq!(state.scenes.len(), 3);
    assert!(state.message.unwrap().text.contains("already have"));
    // Nor does one that got a number here.
    let state = import(&scene("Beach Patrol", 2.0));
    assert_eq!(state.scenes.len(), 3);
    assert!(state.message.unwrap().text.contains("\"Beach Patrol 2\""));

    let mine = Macro::load(&dir.path().join("Beach_Patrol.vmacro.json")).unwrap();
    assert_eq!(
        (mine.name.as_str(), mine.waypoints[0].x),
        ("Beach Patrol", 1.0)
    );
}

/// What's shown before a scene somebody sent is added.
#[test]
fn a_shared_scene_can_be_looked_at_first() {
    use crate::input_macro::{Macro, Waypoint};
    let dir = tempfile::tempdir().unwrap();
    let app = hermetic_app();
    app.lock().unwrap().config.scenes_dir = dir.path().to_path_buf();
    let look = |text: &str| look_at_scene_inner(&app, text);

    assert!(look("").is_err());
    assert!(look("[1, 2]").is_err());
    assert!(look(r#"{"name": " "}"#).is_err());

    // A long recorded route keeps its ends.
    let route = Macro {
        name: "Coast drive".to_string(),
        duration_ms: 120_000,
        waypoints: (0..5000u16)
            .map(|i| Waypoint {
                t_ms: u64::from(i) * 24,
                x: f32::from(i),
                y: 0.0,
                z: 0.0,
                heading: 0.0,
            })
            .collect(),
        ..Macro::default()
    };
    let text = serde_json::to_string(&route).unwrap();
    // As some editors save it.
    let seen = look(&format!("\u{feff}{text}")).unwrap();
    assert_eq!(seen.kind, SharedKind::Drive);
    assert!(seen.can_try && !seen.already);
    assert_eq!(seen.added_as, "Coast drive");
    assert!(seen.path.len() < 700, "{}", seen.path.len());
    assert!((seen.path.last().unwrap().x - 4999.0).abs() < 0.1);
    assert!((seen.duration_s - 120.0).abs() < 0.01);
    // Looking at it adds nothing.
    assert!(app.lock().unwrap().scenes.is_empty());

    add_scene_inner(&app, &text).unwrap();
    assert!(look(&text).unwrap().already);
    let other = Macro {
        duration_ms: 60_000,
        ..route
    };
    let seen = look(&serde_json::to_string(&other).unwrap()).unwrap();
    assert_eq!(
        (seen.already, seen.added_as.as_str()),
        (false, "Coast drive 2")
    );
}

/// The export/import loop must actually close: a scene exported with
/// [`export_scene_inner`] and imported back with [`add_scene_inner`]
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
                ..CamWaypoint::default()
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
                ..CamWaypoint::default()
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
    let exported = crate::scene_files::read(&exported_path).unwrap();
    let state = add_scene_inner(&recipient, &exported.text).unwrap();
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
