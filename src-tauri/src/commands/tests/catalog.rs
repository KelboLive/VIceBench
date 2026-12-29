#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]

use super::*;
use crate::app::App;
use crate::commands::*;
use std::sync::{Arc, Mutex};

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
    assert!(msg.text.contains("needs the VIceBench plugin"));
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
    assert!(msg.text.contains("Spawning a vehicle needs Kerosene"));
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
    assert!(
        state
            .message
            .unwrap()
            .text
            .contains("Teleporting there needs")
    );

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

/// Updating closes VIceBench, so it waits for anything that would be lost.
#[test]
fn an_update_waits_for_what_is_going_on() {
    let app = hermetic_app();
    assert_eq!(update_has_to_wait(&app.lock().unwrap()), None);
    app.lock().unwrap().pending_macro = Some(crate::input_macro::Macro::default());
    assert!(
        update_has_to_wait(&app.lock().unwrap())
            .unwrap()
            .contains("isn't saved")
    );
    app.lock().unwrap().pending_macro = None;
    app.lock().unwrap().suite_active = true;
    assert!(
        update_has_to_wait(&app.lock().unwrap())
            .unwrap()
            .contains("running")
    );
    app.lock().unwrap().suite_active = false;
    app.lock().unwrap().plugin_install_in_flight = true;
    assert!(update_has_to_wait(&app.lock().unwrap()).is_some());
}

/// Runs, tests and watches move with the output folder, all of them.
#[test]
fn a_new_output_folder_is_used_for_everything() {
    let app = hermetic_app();
    let dir = tempfile::tempdir().unwrap();
    let mut guard = app.lock().unwrap();
    guard.config.output_dir = dir.path().to_path_buf();
    guard.open_stores();
    std::fs::create_dir_all(dir.path().join("watches").join("broken")).unwrap();
    std::fs::write(
        dir.path().join("watches").join("broken").join("watch.json"),
        "{",
    )
    .unwrap();
    std::fs::create_dir_all(dir.path().join("ab-tests").join("broken")).unwrap();
    std::fs::write(
        dir.path().join("ab-tests").join("broken").join("ab.json"),
        "{",
    )
    .unwrap();
    guard.refresh_watches();
    guard.refresh_ab_tests();
    assert_eq!(guard.watches_unreadable, 1);
    assert_eq!(guard.ab_tests_unreadable, 1);
}

/// What's set up in the game is the scene that was picked then.
#[test]
fn picking_another_scene_calls_off_the_one_being_set_up() {
    let app = hermetic_app();
    {
        let mut a = app.lock().unwrap();
        a.selected_scene = Some(0);
        a.checkpoint_confirm_pending = true;
        a.checkpoint_settle_until = Some(std::time::Instant::now());
    }
    select_scene_inner(&app, Some(0)).unwrap();
    assert!(app.lock().unwrap().checkpoint_confirm_pending);
    select_scene_inner(&app, Some(1)).unwrap();
    {
        let mut a = app.lock().unwrap();
        assert!(!a.checkpoint_confirm_pending && !a.checkpoint_settle_due());
        a.suite_active = true;
    }
    assert!(select_scene_inner(&app, Some(2)).is_err());
    assert!(set_runner_pick_inner(&app, Some(LayerId::VODKA)).is_err());
}
