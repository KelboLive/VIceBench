use super::*;

use tauri::{AppHandle, Manager, State};

use crate::plugin_install::{KEROSENE, VICEBENCH_PLUGIN, needs_plugin};
use crate::{
    app::MessageKind,
    input_macro::{
        CompileOptions, CreatorSettings, DriveOptions, DriveStyle, FlyOptions, Hotkey, Macro,
        SceneState, compile,
    },
    scene_files::OpenedScene,
    scene_plan::PlanPoint,
};

/// Best-effort in-game confirmation for any scene-creation step below — every
/// capture, record start/stop, waypoint add and save should confirm itself
/// in-game, not just in the app's own toast list, which the player usually
/// isn't looking at while they're the one out walking/driving/flying around
/// to build the scene. Reads the plugin dir fresh on each call (a short,
/// uncontended lock) rather than threading it through every caller, so each
/// call site stays a one-liner. Silently does nothing when the dir isn't
/// configured or the plugin round-trip fails — a dropped toast is cosmetic
/// and must never turn the action it's confirming into a reported failure.
pub(crate) fn toast_in_game(app: &SharedApp, text: impl Into<String>) {
    if let Ok(Some(dir)) = extract(app, |a| a.config.vicehook_plugin_dir.clone()) {
        let _ = crate::vicehook_plugin::show_toast(&dir, &text.into());
    }
}

// ── Scenes ──────────────────────────────────────────────────────────────

pub(crate) fn select_scene_inner(
    app: &SharedApp,
    index: Option<usize>,
) -> Result<AppState, String> {
    let mut refused = false;
    let state = mutate(app, |a| {
        if a.selected_scene == index {
            return;
        }
        if a.suite_active {
            refused = true;
            return;
        }
        // What's being set up in the game is the other scene. A game that's
        // being launched for one keeps it: that has its own copy.
        if a.pending_creator_run.is_none() {
            a.drop_setup();
        }
        a.selected_scene = index;
    })?;
    if refused {
        return Err(
            "Several runs are going one after the other. Cancel them first, or let them finish."
                .to_string(),
        );
    }
    Ok(state)
}

#[tauri::command]
pub fn select_scene(app: State<'_, SharedApp>, index: Option<usize>) -> Result<AppState, String> {
    select_scene_inner(&app, index)
}

pub(crate) fn delete_scene_inner(app: &SharedApp, index: usize) -> Result<AppState, String> {
    let mut guard = crate::commands::lock_app(app);
    // A stale snapshot's index (scene deleted elsewhere) lands here as a silent
    // no-op rather than an error — the frontend just re-renders the unchanged
    // list. (Pinned by the demo-parity contract.)
    if index >= guard.scenes.len() {
        return Ok(snapshot(&guard));
    }
    let (path, _) = guard.scenes[index].clone();
    // Report a failed delete instead of silently doing nothing: if the file
    // can't be removed (locked, permissions, gone), the scene stays in the list
    // and the user hears why, rather than the click appearing to work.
    std::fs::remove_file(&path).map_err(|e| format!("Couldn't delete the scene file: {e}"))?;
    // Keep the selection pointing at the SAME scene: removing an entry
    // shifts every later scene down by one, so a selection past the
    // deleted index must follow it down (and one that IS the deleted
    // index clears). Without this, the highlight jumps to a different
    // scene — or past the end of the list.
    if guard.selected_scene == Some(index) {
        guard.selected_scene = None;
    } else if let Some(sel) = guard.selected_scene
        && sel > index
    {
        guard.selected_scene = Some(sel - 1);
    }
    // The suite queue stores scene names (not indices), so it survives
    // the re-sort from refresh_scenes. If the deleted scene was in the
    // queue, advance_suite_if_active will skip it and notify the user.
    guard.refresh_scenes();
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn delete_scene(app: State<'_, SharedApp>, index: usize) -> Result<AppState, String> {
    delete_scene_inner(&app, index)
}

/// Renames a saved scene: updates the stored name (the display name lives in
/// the JSON's `name` field, not the file name), moves the `.vmacro.json` to its
/// new file-name form, and refreshes the list. Refuses while a benchmark,
/// replay or recording is driving the game, and when the old scene is gone or
/// the new name is already taken. The frontend sends `{ oldName, newName }`
/// (Tauri maps camelCase → snake_case); refusals come back as `Err` so the
/// Scenes tab's `commit` helper surfaces them as an error toast.
pub(crate) fn rename_scene_inner(
    app: &SharedApp,
    old_name: String,
    new_name: String,
) -> Result<AppState, String> {
    let new_name = new_name.trim().to_string();
    if new_name.is_empty() {
        return Err("Name it before renaming.".to_string());
    }
    let mut guard = crate::commands::lock_app(app);
    // Renaming swaps the file out from under the scene list, so don't do it
    // while a benchmark, replay or recording is driving the game (same busy
    // gate as the preview/start guards above).
    // Runs still to come go by its name.
    if guard.active_run.is_some()
        || guard.suite_active
        || guard.input.is_playing()
        || guard.input.is_recording()
    {
        return Err(
            "A benchmark, replay or recording is in progress — let it finish first.".to_string(),
        );
    }
    // Locate the scene by its current name; the frontend sends the name it
    // rendered, so a stale snapshot (scene deleted elsewhere) lands here as
    // "not found" rather than renaming the wrong file.
    let Some(idx) = guard.scenes.iter().position(|(_, m)| m.name == old_name) else {
        return Err("That scene is no longer in your scenes folder.".to_string());
    };
    let old_path = guard.scenes[idx].0.clone();
    if !old_path.exists() {
        return Err("That scene is no longer in your scenes folder.".to_string());
    }
    // Same sanitizing rules `Macro::save` uses, so the new file name can't
    // escape the scenes folder or carry path-unsafe characters.
    let new_stem = crate::input_macro::sanitize_filename(&new_name);
    let new_path = guard
        .config
        .scenes_dir_abs()
        .join(format!("{new_stem}.vmacro.json"));
    // Only the spelling changed: that's its own file, not another scene's.
    let same_file = old_path
        .file_name()
        .zip(new_path.file_name())
        .is_some_and(|(old, new)| old.eq_ignore_ascii_case(new));
    if !same_file && new_path.exists() {
        return Err(format!("A scene named {new_name} already exists."));
    }
    // The display name is the JSON's `name` field, not the file name, so update
    // it in place first, then move the file to its new name. Doing the content
    // update before the rename means a failed rename leaves the file at its old
    // path (recoverable) rather than a file at the new path still carrying the
    // old name.
    let mut macro_ = Macro::load(&old_path).map_err(|e| format!("{e:#}"))?;
    macro_.name = new_name.clone();
    let text = serde_json::to_string_pretty(&macro_).map_err(|e| e.to_string())?;
    crate::store_util::write_atomic(&old_path, text.as_bytes()).map_err(|e| format!("{e:#}"))?;
    std::fs::rename(&old_path, &new_path).map_err(|e| format!("{e:#}"))?;
    // A rename keeps the scene at the SAME index — the list is ordered by
    // `created_at`, which the rename doesn't touch — so `selected_scene` and
    // `suite_queue` stay valid and need no repair (unlike `delete_scene`).
    guard.refresh_scenes();
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn rename_scene(
    app: State<'_, SharedApp>,
    old_name: String,
    new_name: String,
) -> Result<AppState, String> {
    rename_scene_inner(&app, old_name, new_name)
}

pub(crate) fn select_template_inner(
    app: &SharedApp,
    index: Option<usize>,
) -> Result<AppState, String> {
    mutate(app, |a| {
        a.selected_template = index;
    })
}

#[tauri::command]
pub fn select_template(
    app: State<'_, SharedApp>,
    index: Option<usize>,
) -> Result<AppState, String> {
    select_template_inner(&app, index)
}

/// Collision guard shared by scene save and import: `sanitize_filename` maps
/// distinct names to one stem ("Beach Patrol" and "Beach_Patrol" both →
/// "Beach_Patrol"), so saving a scene whose sanitized name matches an existing
/// scene's file would silently replace it. Refuse when the
/// target file exists under a DIFFERENT stored scene name (mirroring
/// `rename_scene_inner`'s `new_path.exists()` guard); allow the overwrite only
/// when the stored name matches, i.e. a re-save of the scene already there.
pub(crate) fn scene_name_collision(a: &App, name: &str) -> Option<String> {
    let target = a.config.scenes_dir_abs().join(format!(
        "{}.vmacro.json",
        crate::input_macro::sanitize_filename(name)
    ));
    if !target.exists() {
        return None;
    }
    match Macro::load(&target) {
        Ok(existing) if existing.name == name => None,
        Ok(existing) => Some(format!(
            "A scene named \"{}\" already exists — \"{}\" would replace it. Pick a different name.",
            existing.name, name
        )),
        // Surface the load failure instead of dropping it, so the toast (and
        // the error log, via notify) says WHY the file can't be read.
        Err(e) => Some(format!(
            "A scene file for \"{}\" already exists but can't be read ({e:#}) — pick a different name.",
            name
        )),
    }
}

/// Saves the pending scene with its full draft metadata in ONE call: the name
/// plus the category/checkpoint/requires the pending card's fields hold.
/// Replaces the four former commands (`save_pending_scene` + the three
/// `set_pending_*` blur-commit setters) — the Save click carries everything
/// the card shows, so a field can no longer be lost to a blur that never
/// landed. The drafts replace whatever the pending macro still holds; the
/// scene-state fields (captured position/weapon/vehicle, weather, etc.) are
/// NOT part of this command — they live on the pending macro already.
type CapturedSettings = Option<(
    crate::runner::LayerId,
    anyhow::Result<crate::run_record::EffectiveSettings>,
)>;

/// The settings in effect right now, for [`stamp_creator`]. Reads files, so
/// never under the lock.
fn capture_creator_settings(app: &SharedApp) -> Result<CapturedSettings, String> {
    let runner_and_paths = extract(app, |a| {
        a.config.active_runner().map(|runner| {
            (
                runner,
                a.config.resolve_settings_ini_path(),
                a.config.active_root().map(|p| p.to_path_buf()),
            )
        })
    })?;
    Ok(runner_and_paths.map(|(runner, ini_path, runner_root)| {
        (
            runner,
            crate::settings_ini::capture_effective(
                runner,
                ini_path.as_deref(),
                runner_root.as_deref(),
            ),
        )
    }))
}

/// Notes in `scene` which layer and settings it was made with.
fn stamp_creator(a: &mut App, scene: &mut Macro, captured: CapturedSettings) {
    // Record the layer this scene was recorded on, so Start can launch that
    // same layer for consistency between benchmarks. Captured independently
    // of the settings picture below — the layer in effect is always known,
    // even when the best-effort settings capture fails.
    scene.created_on = a.config.active_runner();
    // Apply the creator's graphical settings captured above (unlocked) into
    // the scene, so a different runner can reproduce this run 1:1 (see
    // `CreatorSettings`). Best effort: a scene saved with no layer in effect
    // carries none, and a settings.ini that can't be read is announced but
    // doesn't block the save.
    if let Some((runner, result)) = captured {
        match result {
            Ok(effective) => {
                scene.creator_settings = Some(CreatorSettings::from_effective(
                    runner,
                    effective,
                    chrono::Local::now().to_rfc3339(),
                ));
            }
            Err(e) => a.notify(
                format!("Couldn't capture the creator's settings into the scene: {e:#}"),
                MessageKind::Warn,
            ),
        }
    }
}

/// Saves a scene planned on the map (see [`crate::scene_plan`]). Its own
/// `Err` when the plan can't be used, for the map screen to show.
pub(crate) fn plan_scene_inner(
    app: &SharedApp,
    plan: crate::scene_plan::ScenePlan,
) -> Result<AppState, String> {
    let mut scene =
        crate::scene_plan::build(&plan).map_err(|e| format!("This can't be saved: {e:#}."))?;
    if scene.name.is_empty() {
        return Err("Name it before saving.".to_string());
    }
    let captured = capture_creator_settings(app)?;
    let mut refused = None;
    let state = mutate(app, |a| {
        // Never over another scene, not even one with the same name: this is
        // always a new one.
        if a.scenes.iter().any(|(_, m)| m.name == scene.name) {
            refused = Some(format!(
                "There's already a scene called \"{}\".",
                scene.name
            ));
            return;
        }
        if let Some(collision) = scene_name_collision(a, &scene.name) {
            refused = Some(collision);
            return;
        }
        scene.created_at = chrono::Local::now().to_rfc3339();
        stamp_creator(a, &mut scene, captured);
        match scene.save(&a.config.scenes_dir_abs()) {
            Ok(()) => {
                a.refresh_scenes_preserving_selection();
                a.notify(format!("\"{}\" is saved.", scene.name), MessageKind::Info);
            }
            Err(e) => refused = Some(format!("Couldn't save the scene: {e:#}")),
        }
    })?;
    match refused {
        Some(why) => Err(why),
        None => Ok(state),
    }
}

#[tauri::command]
pub fn plan_scene(
    app: State<'_, SharedApp>,
    plan: crate::scene_plan::ScenePlan,
) -> Result<AppState, String> {
    plan_scene_inner(&app, plan)
}

pub(crate) fn save_scene_inner(
    app: &SharedApp,
    name: String,
    category: String,
    checkpoint: String,
    requires: Vec<String>,
    cam_ease_override: Option<f32>,
) -> Result<AppState, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Name it before saving.".to_string());
    }
    // The creator-settings capture below is a `settings.ini` file read — real
    // I/O with no reason to hold the shared lock across it. Same
    // extract-then-unlocked-then-mutate split as `capture_vehicle_inner`:
    // read the layer/path under a short lock, capture UNLOCKED, then re-lock
    // via `mutate` to apply it alongside the rest of the save. The layer in
    // effect could in principle change between the extract and the mutate
    // (same inherent race the capture siblings accept); `created_on` below is
    // re-read fresh in the mutate so it can never disagree with what was
    // actually captured.
    let captured = capture_creator_settings(app)?;

    let mut saved_name: Option<String> = None;
    let result = mutate(app, |a| {
        let Some(mut to_save) = a.pending_macro.clone() else {
            return;
        };
        to_save.name = name.clone();
        // The card's drafts ride along with the save — they replace whatever
        // the pending macro still holds (the former setters staged them on
        // blur; a lost blur no longer loses the field).
        to_save.category = category;
        to_save.starting_checkpoint = checkpoint;
        to_save.requires_mods = requires;
        // Clamped the same way App Settings' global default is (see
        // `AppConfig::sanitize`) — a scene file is just as externally
        // editable as app_config.json, so an out-of-range value typed or
        // pasted in there shouldn't reach the native plugin unclamped.
        to_save.cam_ease_override = cam_ease_override.map(|e| {
            e.clamp(
                crate::app_config::FREECAM_EASE_MIN,
                crate::app_config::FREECAM_EASE_MAX,
            )
        });
        // Two distinct names can sanitize to the same file name; saving one
        // over an existing scene's file would silently destroy that scene.
        // Refuse when the target file belongs to a different scene (a
        // same-name re-save is allowed) and keep the pending scene so the
        // user can rename and retry.
        if let Some(collision) = scene_name_collision(a, &name) {
            a.notify(collision, MessageKind::Error);
            return;
        }
        stamp_creator(a, &mut to_save, captured);
        match to_save.save(&a.config.scenes_dir_abs()) {
            Ok(()) => {
                a.pending_macro = None;
                a.recording_name.clear();
                // Selection-preserving refresh: the new scene sorts to the top
                // (newest first), so a plain refresh would shift every existing
                // index down and leave `selected_scene` on a different scene.
                a.refresh_scenes_preserving_selection();
                a.notify("Scene saved.", MessageKind::Info);
                saved_name = Some(name.clone());
            }
            Err(e) => a.notify(
                format!("Couldn't save the scene: {e:#}"),
                MessageKind::Error,
            ),
        }
    });
    if let Some(name) = saved_name {
        toast_in_game(app, format!("Scene saved: {name}"));
    }
    result
}

#[tauri::command(async)]
pub fn save_scene(
    app: State<'_, SharedApp>,
    name: String,
    category: String,
    checkpoint: String,
    requires: Vec<String>,
    cam_ease_override: Option<f32>,
) -> Result<AppState, String> {
    save_scene_inner(
        &app,
        name,
        category,
        checkpoint,
        requires,
        cam_ease_override,
    )
}

pub(crate) fn discard_pending_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        a.pending_macro = None;
    })
}

#[tauri::command(async)]
pub fn discard_pending(app: State<'_, SharedApp>) -> Result<AppState, String> {
    discard_pending_inner(&app)
}

pub(crate) fn start_recording_inner(app: &SharedApp) -> Result<AppState, String> {
    let mut started = false;
    let result = mutate(app, |a| {
        // A benchmark or replay is driving the game right now: its scene macro
        // is injected via `rdev::simulate` (SendInput on Windows), and the
        // recording hook is a low-level listener that sees injected events too.
        // A recording started here would capture the replay's synthetic input
        // instead of the user's. Every other game-driving mutation refuses while
        // a run/replay is active (benchmark start, scene preview, scene rename,
        // the settings/hardware paths) - this was the exception. The UI hides
        // the Start button while a run is active, but the global hotkey (always
        // reachable) and a stale-snapshot race can still land here, so refuse.
        if a.active_run.is_some() || a.input.is_playing() {
            a.notify(
                "A benchmark or replay is already running — let it finish first.",
                MessageKind::Warn,
            );
            return;
        }
        // A pending scene waiting on a name/save would be silently overwritten
        // by `stop_recording` (which assigns `pending_macro` outright), and a
        // hotkey-stopped recording awaiting the next telemetry poll is about to
        // become one. The UI hides the Start button while a pending exists, but
        // the global hotkey and a stale-snapshot race can still land here —
        // refuse instead of destroying the recording.
        if a.pending_macro.is_some()
            || a.input.recording_blocked()
            || a.input.has_pending_hotkey_stop()
        {
            a.notify(
                "Finish or discard the pending scene before starting a new recording.",
                MessageKind::Warn,
            );
            return;
        }
        // A recording already in progress would be silently thrown away —
        // `start_recording` clears the buffer and re-stamps the start time.
        // The UI hides the Start button while recording, but the global
        // hotkey and a stale-snapshot race can still land here, so refuse
        // instead of clobbering the running recording (same busy-gate style
        // as the benchmark/replay guards above).
        if a.input.start_recording() {
            started = true;
        } else {
            a.notify(
                "A recording is already in progress — stop it first.",
                MessageKind::Warn,
            );
        }
    });
    if started {
        toast_in_game(app, "Recording started");
    }
    result
}

#[tauri::command(async)]
pub fn start_recording(app: State<'_, SharedApp>) -> Result<AppState, String> {
    start_recording_inner(&app)
}

pub(crate) fn stop_recording_inner(app: &SharedApp) -> Result<AppState, String> {
    let mut event_count: Option<usize> = None;
    let result = mutate(app, |a| {
        // Block a concurrent hotkey start before releasing the recorder lock,
        // so the stop-to-pending gap can't start a second capture on top of
        // the one being stopped. The mutate wrapper re-syncs after this
        // closure (clears it again when the stop captured no events).
        a.input.set_recording_blocked(true);
        let macro_ = a.input.stop_recording(String::new());
        if macro_.events.is_empty() {
            a.notify(
                "No input was captured — make sure the game (or any window) had focus while recording.",
                MessageKind::Warn,
            );
            return;
        }
        // Compile the raw recording into a replayable route: the engine already
        // trimmed idle gaps, so this pass is idempotent on the timeline; what
        // it adds is the speed-scale retime (VIrage's walk/fly model). Options
        // derive from the same config knob the engine uses, so the two trims
        // always agree.
        let opts = CompileOptions {
            max_gap_ms: (a.config.mid_recording_idle_trim_s.max(0.0) * 1000.0) as u64,
            speed_scale: 1.0,
        };
        let mut macro_ = compile(&macro_, &opts);
        // Auto-stamp the starting position from the position sampler's first
        // waypoint, so the recording carries where the player began without a
        // manual "Capture position" step (a no-op when no plugin dir is set, so
        // the recording simply stays position-less).
        macro_.stamp_starting_position();
        event_count = Some(macro_.events.len());
        a.pending_macro = Some(macro_);
        a.apply_selected_template();
        a.notify(
            "Recording stopped — name and save it here.",
            MessageKind::Info,
        );
    });
    if let Some(count) = event_count {
        toast_in_game(app, format!("Recording stopped — {count} events"));
    }
    result
}

#[tauri::command(async)]
pub fn stop_recording(app: State<'_, SharedApp>) -> Result<AppState, String> {
    stop_recording_inner(&app)
}

/// Starts authoring a freecam flythrough: a scene with no recorded input at
/// all, just an ordered list of camera stops built up by walking/driving
/// around and pressing [`add_cam_waypoint`] at each one (see
/// [`crate::input_macro::CamWaypoint`]). Deliberately bypasses the ordinary
/// recorder entirely — there's no key/mouse replay to capture, so going
/// through `a.input.start_recording()`/`stop_recording()` (which refuses an
/// events-empty result, see `stop_recording_inner` above) would be fighting
/// the wrong tool for the job. This creates the same `pending_macro` the
/// ordinary flow produces after a stop, so every downstream step — naming,
/// saving, discarding — is the exact same UI already used for any other
/// scene.
pub(crate) fn start_freecam_scene_inner(app: &SharedApp) -> Result<AppState, String> {
    let cam_waypoint_hotkey = extract(app, |a| a.input.hotkeys().label(Hotkey::AddStop))?;
    let mut started = false;
    let result = mutate(app, |a| {
        // Same re-entry guards as `start_recording_inner` above, minus the
        // ones specific to the key/mouse recorder (recording_blocked,
        // has_pending_hotkey_stop), which this path never touches.
        if a.active_run.is_some() || a.input.is_playing() {
            a.notify(
                "A benchmark or replay is already running — let it finish first.",
                MessageKind::Warn,
            );
            return;
        }
        if a.pending_macro.is_some() {
            a.notify(
                "Finish or discard the pending scene before starting a new freecam flythrough.",
                MessageKind::Warn,
            );
            return;
        }
        a.pending_macro = Some(Macro {
            category: "Freecam".to_string(),
            cam_smooth: true,
            ..Macro::default()
        });
        a.notify(
            "Camera route started. In the game, fly to each view and add a stop there.",
            MessageKind::Info,
        );
        started = true;
    });
    if started {
        toast_in_game(app, freecam_start_toast(cam_waypoint_hotkey.as_deref()));
    }
    result
}

/// The in-game toast shown the moment a freecam flythrough starts — the only
/// feedback the player sees without alt-tabbing out of the game, so unlike
/// the old hardcoded "Freecam scene started", it has to carry enough on its
/// own that a first-time player isn't left guessing what to press next. A
/// free function (not inlined above) so it's testable without a fake plugin
/// round-trip — `toast_in_game` itself is fire-and-forget.
pub(crate) fn freecam_start_toast(cam_waypoint_hotkey: Option<&str>) -> String {
    match cam_waypoint_hotkey {
        Some(key) => format!("Fly to a view and press {key} to add a stop"),
        None => "Fly to a view, then add a stop in the app. App settings can give that a key."
            .to_string(),
    }
}

#[tauri::command(async)]
pub fn start_freecam_scene(app: State<'_, SharedApp>) -> Result<AppState, String> {
    start_freecam_scene_inner(&app)
}

/// Generates a freecam flythrough around the player's current position with
/// no manual waypoint-by-waypoint capture at all — the built-in-generator
/// half of freecam authoring, alongside the fully manual Add camera waypoint
/// flow. One
/// plugin round-trip reads the player's current position as the orbit's
/// center; `input_macro::generate_orbit` (pure, no I/O, no map knowledge
/// needed — see its own doc comment) builds the waypoint ring around it.
/// `radius`/`height`/`point_count` default when omitted, so the one-click
/// path (no arguments at all) produces a sensible establishing-shot orbit
/// without the caller tuning anything first.
pub(crate) fn generate_freecam_orbit_inner(
    app: &SharedApp,
    radius: Option<f32>,
    height: Option<f32>,
    point_count: Option<u32>,
    leg_ms: Option<u64>,
) -> Result<AppState, String> {
    // Same authorable range as a hand-edited stop's duration (`set_cam_waypoint_leg`)
    // — an orbit is still a freecam flythrough once generated, so its pacing
    // knob shouldn't have a wider range than the one the editor enforces.
    let leg_ms = leg_ms.map(|ms| ms.clamp(MIN_LEG_MS, MAX_LEG_MS));
    let dir = extract(app, |a| a.config.vicehook_plugin_dir.clone())?;
    let Some(dir) = dir else {
        return mutate(app, |a| {
            a.notify(
                needs_plugin("An orbit", VICEBENCH_PLUGIN),
                MessageKind::Warn,
            );
        });
    };
    // Blocking plugin round-trip — no lock held, so telemetry keeps streaming.
    let captured = crate::vicehook_plugin::get_position(&dir);
    let mut generated_count: Option<usize> = None;
    let result = mutate(app, |a| match captured {
        Ok((x, y, z, _heading)) => {
            // Same re-entry guards as `start_freecam_scene_inner` — this
            // creates a pending scene too.
            if a.active_run.is_some() || a.input.is_playing() {
                a.notify(
                    "A benchmark or replay is already running — let it finish first.",
                    MessageKind::Warn,
                );
                return;
            }
            if a.pending_macro.is_some() {
                a.notify(
                    "Finish or discard the pending scene before generating a new freecam orbit.",
                    MessageKind::Warn,
                );
                return;
            }
            let waypoints = crate::input_macro::generate_orbit(
                x,
                y,
                z,
                radius.unwrap_or(crate::input_macro::DEFAULT_ORBIT_RADIUS),
                height.unwrap_or(crate::input_macro::DEFAULT_ORBIT_HEIGHT),
                point_count.unwrap_or(crate::input_macro::DEFAULT_ORBIT_POINT_COUNT),
                leg_ms,
            );
            let count = waypoints.len();
            a.pending_macro = Some(Macro {
                category: "Freecam".to_string(),
                cam_smooth: true,
                cam_waypoints: waypoints,
                ..Macro::default()
            });
            a.notify(
                format!("Freecam orbit generated — {count} waypoints. Name and save it here."),
                MessageKind::Info,
            );
            generated_count = Some(count);
        }
        Err(e) => a.notify(
            format!("Couldn't read your position to center the orbit: {e:#}"),
            MessageKind::Error,
        ),
    });
    if let Some(count) = generated_count {
        toast_in_game(app, format!("Freecam orbit generated — {count} waypoints"));
    }
    result
}

#[tauri::command(async)]
pub fn generate_freecam_orbit(
    app: State<'_, SharedApp>,
    radius: Option<f32>,
    height: Option<f32>,
    point_count: Option<u32>,
    leg_ms: Option<u64>,
) -> Result<AppState, String> {
    generate_freecam_orbit_inner(&app, radius, height, point_count, leg_ms)
}

/// How long, by default, the camera takes to travel from one waypoint to the
/// next and linger there before moving on. Fixed and even rather than timed
/// from how long the person actually took to walk between the two spots
/// while authoring — a glide duration tied to authoring pace would be
/// unpredictable (a two-minute walk shouldn't become a two-minute glide),
/// and even spacing is also what a generated flythrough would want by
/// default too.
const DEFAULT_CAM_WAYPOINT_LEG_MS: u64 = 3_000;

/// Bounds on an authored leg duration — both the in-game nudge hotkeys and
/// the app's own duration field clamp to this range. Matches
/// `FlyOptions::default()`'s `min_leg`/`max_leg` (see `input_macro/freecam.rs`)
/// so nothing authorable here gets silently re-clamped at playback time.
pub(crate) const MIN_LEG_MS: u64 = 500;
pub(crate) const MAX_LEG_MS: u64 = 30_000;
/// How much one press of a leg-nudge hotkey changes the last stop's leg
/// duration. Small enough to feel like a nudge, large enough that a few taps
/// covers the useful range (500ms-30s is 118 steps at this size). Exposed on
/// [`AppState`] (see `commands.rs`) so the frontend's hotkey listener and the
/// backend agree on the step size without a second hardcoded copy.
pub(crate) const LEG_NUDGE_STEP_MS: u64 = 250;

/// Puts down the next stop of a freecam flythrough (see
/// [`start_freecam_scene`]): what the camera being flown shows, or without one
/// where the player stands and faces, level (see
/// [`crate::vicehook_plugin::get_view`]).
pub(crate) fn add_cam_waypoint_inner(app: &SharedApp) -> Result<AppState, String> {
    let dir = extract(app, |a| a.config.vicehook_plugin_dir.clone())?;
    let Some(dir) = dir else {
        return mutate(app, |a| {
            a.notify(
                needs_plugin("Adding a camera stop", VICEBENCH_PLUGIN),
                MessageKind::Warn,
            );
        });
    };
    // Blocking plugin round-trip — no lock held, so telemetry keeps streaming.
    let captured = crate::vicehook_plugin::get_view(&dir);
    // Set inside the mutate closure below when a waypoint actually lands, then
    // sent as an in-game toast after the lock is released (a second blocking
    // plugin round-trip — see `show_toast`'s own doc comment on why it's
    // fire-and-forget and kept outside this command's success/failure path).
    let mut toast_text: Option<String> = None;
    let result = mutate(app, |a| match captured {
        Ok(view) => {
            let Some(pending) = &mut a.pending_macro else {
                a.notify(
                    "Start a freecam flythrough before adding a camera waypoint.",
                    MessageKind::Warn,
                );
                return;
            };
            // The very first stop has no leg of its own (the camera starts
            // there directly) — its t_ms stays 0. Every later stop gets the
            // default spacing here; `renumber_cam_waypoints` is what turns
            // this (and any later per-stop override) into the authoritative
            // absolute schedule.
            let t_ms = if pending.cam_waypoints.is_empty() {
                0
            } else {
                DEFAULT_CAM_WAYPOINT_LEG_MS
            };
            pending.cam_waypoints.push(crate::input_macro::CamWaypoint {
                above_ground: None,
                t_ms,
                x: view.x,
                y: view.y,
                z: view.z,
                pitch: view.pitch,
                yaw: view.yaw,
                leg_ms_override: None,
                label: None,
                ..Default::default()
            });
            renumber_cam_waypoints(&mut pending.cam_waypoints);
            let count = pending.cam_waypoints.len();
            a.notify(format!("Camera waypoint {count} added."), MessageKind::Info);
            toast_text = Some(format!("Waypoint {count} added"));
        }
        Err(e) => a.notify(
            format!("Couldn't add camera waypoint: {e:#}"),
            MessageKind::Error,
        ),
    });
    if let Some(text) = toast_text {
        // Best-effort: the waypoint already landed above, so a dropped toast
        // (plugin not loaded, write failed) must not turn this call into a
        // reported failure.
        let _ = crate::vicehook_plugin::show_toast(&dir, &text);
    }
    result
}

#[tauri::command(async)]
pub fn add_cam_waypoint(app: State<'_, SharedApp>) -> Result<AppState, String> {
    add_cam_waypoint_inner(&app)
}

/// Rebuilds every stop's absolute `t_ms` from the list's current order,
/// accumulating each stop's own [`CamWaypoint::leg_ms_override`] where one's
/// been set and the default even spacing everywhere else. A stop's original
/// capture-order timing is meaningless once the list has been edited — this
/// is what keeps dwell time sane (and any custom per-leg timing intact,
/// since an override lives on the stop itself and travels with it) after a
/// remove or reorder. With no overrides anywhere this produces exactly the
/// old even-spacing schedule (`i * DEFAULT_CAM_WAYPOINT_LEG_MS`), so every
/// scene that predates per-leg timing keeps playing back identically.
fn renumber_cam_waypoints(waypoints: &mut [crate::input_macro::CamWaypoint]) {
    let mut t = 0u64;
    for (i, wp) in waypoints.iter_mut().enumerate() {
        if i > 0 {
            t += wp.leg_ms_override.unwrap_or(DEFAULT_CAM_WAYPOINT_LEG_MS);
        }
        wp.t_ms = t;
    }
}

/// The last stop's current effective leg duration — the gap between its
/// `t_ms` and the previous stop's, which is always up to date immediately
/// after any mutation (every one of them ends by calling
/// [`renumber_cam_waypoints`]). `None` when there's no second stop yet (the
/// first stop has no leg of its own).
pub(crate) fn last_leg_ms(waypoints: &[crate::input_macro::CamWaypoint]) -> Option<u64> {
    let last = waypoints.len().checked_sub(1)?;
    if last == 0 {
        return None;
    }
    Some(
        waypoints[last]
            .t_ms
            .saturating_sub(waypoints[last - 1].t_ms),
    )
}

/// Deletes one stop from the freecam flythrough being authored, by its
/// position in display order (0-based — the same order [`PendingSummary::
/// cam_waypoint_count`] counts and the pending card lists them in). There's
/// no undo: a capture is the only way to add a stop back, so the frontend
/// confirms before calling this. Out-of-range silently no-ops rather than
/// erroring — a stale index from a list that changed under the caller
/// shouldn't surface as a hard failure, it just does nothing.
/// Shared body for [`remove_cam_waypoint_inner`] and
/// [`undo_cam_waypoint_inner`] — the two differ only in how `index` is
/// resolved (an explicit row from the editor list vs. always-the-last-one
/// for the undo hotkey), everything after that is identical.
fn remove_cam_waypoint_at(a: &mut crate::app::App, index: usize) {
    let Some(pending) = &mut a.pending_macro else {
        a.notify(
            "No freecam flythrough is being authored.",
            MessageKind::Warn,
        );
        return;
    };
    if index >= pending.cam_waypoints.len() {
        return;
    }
    pending.cam_waypoints.remove(index);
    renumber_cam_waypoints(&mut pending.cam_waypoints);
    let count = pending.cam_waypoints.len();
    a.notify(
        format!("Camera waypoint removed — {count} left."),
        MessageKind::Info,
    );
}

pub(crate) fn remove_cam_waypoint_inner(app: &SharedApp, index: usize) -> Result<AppState, String> {
    mutate(app, |a| remove_cam_waypoint_at(a, index))
}

/// Removes the most recently added camera waypoint — the hotkey-driven
/// counterpart to [`add_cam_waypoint_inner`], for undoing a stop captured in
/// the wrong spot without alt-tabbing back to the app. Deliberately takes no
/// index: resolving "the last one" happens here, at the moment the command
/// actually runs, rather than in the frontend reading a possibly-stale
/// count off an earlier event — the one genuinely safe way to target "the
/// last stop" from a blind in-game keypress. A no-op (via
/// [`remove_cam_waypoint_at`]'s own bounds check) when there are no stops to
/// undo.
pub(crate) fn undo_cam_waypoint_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        // `None` (no pending scene at all) resolves to index 0, which lands
        // `remove_cam_waypoint_at` on its own "No freecam flythrough" warning
        // branch — the right message for that case. `Some` with zero stops
        // also resolves to 0, which is out of range (`0 >= 0`) and silently
        // no-ops — correct too: mid-flythrough with nothing yet to undo
        // isn't worth a warning.
        let last = a
            .pending_macro
            .as_ref()
            .map_or(0, |m| m.cam_waypoints.len().saturating_sub(1));
        remove_cam_waypoint_at(a, last);
    })
}

#[tauri::command]
pub fn undo_cam_waypoint(app: State<'_, SharedApp>) -> Result<AppState, String> {
    undo_cam_waypoint_inner(&app)
}

#[tauri::command]
pub fn remove_cam_waypoint(app: State<'_, SharedApp>, index: usize) -> Result<AppState, String> {
    remove_cam_waypoint_inner(&app, index)
}

/// Swaps one stop earlier in the flythrough's playback order. `index` is the
/// stop to move; it trades places with `index - 1`. A no-op (not an error)
/// if `index` is already first or out of range, so a stale/edge-case index
/// from the frontend just does nothing instead of failing the call.
pub(crate) fn move_cam_waypoint_up_inner(
    app: &SharedApp,
    index: usize,
) -> Result<AppState, String> {
    mutate(app, |a| {
        let Some(pending) = &mut a.pending_macro else {
            a.notify(
                "No freecam flythrough is being authored.",
                MessageKind::Warn,
            );
            return;
        };
        if index == 0 || index >= pending.cam_waypoints.len() {
            return;
        }
        pending.cam_waypoints.swap(index, index - 1);
        renumber_cam_waypoints(&mut pending.cam_waypoints);
    })
}

#[tauri::command]
pub fn move_cam_waypoint_up(app: State<'_, SharedApp>, index: usize) -> Result<AppState, String> {
    move_cam_waypoint_up_inner(&app, index)
}

/// Swaps one stop later in the flythrough's playback order — the mirror of
/// [`move_cam_waypoint_up_inner`]. A no-op if `index` is already last or out
/// of range.
pub(crate) fn move_cam_waypoint_down_inner(
    app: &SharedApp,
    index: usize,
) -> Result<AppState, String> {
    mutate(app, |a| {
        let Some(pending) = &mut a.pending_macro else {
            a.notify(
                "No freecam flythrough is being authored.",
                MessageKind::Warn,
            );
            return;
        };
        if pending.cam_waypoints.is_empty() || index >= pending.cam_waypoints.len() - 1 {
            return;
        }
        pending.cam_waypoints.swap(index, index + 1);
        renumber_cam_waypoints(&mut pending.cam_waypoints);
    })
}

#[tauri::command]
pub fn move_cam_waypoint_down(app: State<'_, SharedApp>, index: usize) -> Result<AppState, String> {
    move_cam_waypoint_down_inner(&app, index)
}

/// Sets one stop's own leg duration explicitly — the app editor list's
/// duration field. `index == 0` is a no-op-with-a-warning (the first stop
/// has no leg of its own); any other in-range index clamps `leg_ms` to
/// [`MIN_LEG_MS`]..=[`MAX_LEG_MS`] and stores it as that stop's
/// [`crate::input_macro::CamWaypoint::leg_ms_override`], then renumbers so
/// `t_ms` picks it up immediately.
pub(crate) fn set_cam_waypoint_leg_inner(
    app: &SharedApp,
    index: usize,
    leg_ms: u64,
) -> Result<AppState, String> {
    mutate(app, |a| {
        let Some(pending) = &mut a.pending_macro else {
            a.notify(
                "No freecam flythrough is being authored.",
                MessageKind::Warn,
            );
            return;
        };
        if index == 0 {
            a.notify(
                "The first stop has no travel time of its own — it's where the camera starts.",
                MessageKind::Warn,
            );
            return;
        }
        if index >= pending.cam_waypoints.len() {
            return;
        }
        let clamped = leg_ms.clamp(MIN_LEG_MS, MAX_LEG_MS);
        pending.cam_waypoints[index].leg_ms_override = Some(clamped);
        renumber_cam_waypoints(&mut pending.cam_waypoints);
        a.notify(
            format!(
                "Stop {}: {:.1}s to reach it.",
                index + 1,
                clamped as f64 / 1000.0
            ),
            MessageKind::Info,
        );
    })
}

#[tauri::command]
pub fn set_cam_waypoint_leg(
    app: State<'_, SharedApp>,
    index: usize,
    leg_ms: u64,
) -> Result<AppState, String> {
    set_cam_waypoint_leg_inner(&app, index, leg_ms)
}

/// Nudges the most recently added stop's leg duration — the hotkey-driven
/// counterpart to [`set_cam_waypoint_leg_inner`], for fine-tuning pacing
/// without alt-tabbing back to the app. `delta_ms` is signed so one command
/// covers both the increase and decrease hotkeys; resolves "the last stop"
/// here, at the moment the command runs, same reasoning as
/// [`undo_cam_waypoint_inner`]. A no-op (with the same two warnings
/// [`set_cam_waypoint_leg_inner`] gives) when there's no pending flythrough
/// or only one stop so far.
pub(crate) fn adjust_last_cam_waypoint_leg_inner(
    app: &SharedApp,
    delta_ms: i64,
) -> Result<AppState, String> {
    mutate(app, |a| {
        let Some(pending) = &a.pending_macro else {
            a.notify(
                "No freecam flythrough is being authored.",
                MessageKind::Warn,
            );
            return;
        };
        let Some(last) = pending.cam_waypoints.len().checked_sub(1) else {
            return;
        };
        if last == 0 {
            a.notify(
                "Add a second waypoint before adjusting travel time — the first stop has no travel time of its own.",
                MessageKind::Warn,
            );
            return;
        }
        let current = last_leg_ms(&pending.cam_waypoints).unwrap_or(DEFAULT_CAM_WAYPOINT_LEG_MS);
        // saturating_add so an extreme delta (e.g. i64::MAX from a runaway
        // hotkey) clamps to the bound instead of overflowing and panicking.
        let new_leg = (current as i64)
            .saturating_add(delta_ms)
            .clamp(MIN_LEG_MS as i64, MAX_LEG_MS as i64) as u64;
        let pending = a.pending_macro.as_mut().expect("checked above");
        pending.cam_waypoints[last].leg_ms_override = Some(new_leg);
        renumber_cam_waypoints(&mut pending.cam_waypoints);
        a.notify(
            format!("Last leg: {:.1}s", new_leg as f64 / 1000.0),
            MessageKind::Info,
        );
    })
}

#[tauri::command]
pub fn adjust_last_cam_waypoint_leg(
    app: State<'_, SharedApp>,
    delta_ms: i64,
) -> Result<AppState, String> {
    adjust_last_cam_waypoint_leg_inner(&app, delta_ms)
}

/// Deletes several stops from the freecam flythrough being authored in one
/// go — the waypoint editor's "Remove selected" action, so a multi-stop
/// cleanup needs one confirm dialog instead of one per stop. Same no-undo,
/// out-of-range-silently-ignored rules as [`remove_cam_waypoint_at`]; indices
/// are resolved against the list BEFORE any removal (not re-resolved as it
/// shrinks), so the caller can pass whatever set of rows it had selected
/// without worrying about shifting positions — removing highest-index-first
/// internally is what makes that safe.
pub(crate) fn remove_cam_waypoints_inner(
    app: &SharedApp,
    mut indices: Vec<usize>,
) -> Result<AppState, String> {
    mutate(app, |a| {
        let Some(pending) = &mut a.pending_macro else {
            a.notify(
                "No freecam flythrough is being authored.",
                MessageKind::Warn,
            );
            return;
        };
        // Highest index first, so removing one never shifts the position of
        // another index still waiting to be removed.
        indices.sort_unstable_by(|a, b| b.cmp(a));
        indices.dedup();
        let mut removed = 0usize;
        for index in indices {
            if index < pending.cam_waypoints.len() {
                pending.cam_waypoints.remove(index);
                removed += 1;
            }
        }
        if removed == 0 {
            return;
        }
        renumber_cam_waypoints(&mut pending.cam_waypoints);
        let count = pending.cam_waypoints.len();
        a.notify(
            format!("{removed} camera waypoint(s) removed — {count} left."),
            MessageKind::Info,
        );
    })
}

#[tauri::command]
pub fn remove_cam_waypoints(
    app: State<'_, SharedApp>,
    indices: Vec<usize>,
) -> Result<AppState, String> {
    remove_cam_waypoints_inner(&app, indices)
}

/// Reorders every stop in the freecam flythrough being authored at once —
/// the waypoint editor's drag-and-drop reorder, alongside the existing
/// one-at-a-time move-up/move-down commands (kept for keyboard/accessibility
/// use — see `pending-card.tsx`). `new_order` is a permutation of
/// `0..cam_waypoints.len()`, read as "the stop that was at `new_order[i]`
/// moves to position `i`" — exactly what a drag-and-drop list already knows
/// after a drop (its own final order, by original index), so the frontend
/// doesn't have to translate that into a sequence of swaps itself. Refuses
/// (rather than silently no-op, unlike the single-index commands above) when
/// `new_order` isn't a valid permutation of the current list — a malformed
/// reorder would otherwise silently drop or duplicate a stop, which is a lot
/// more surprising than an out-of-range single index already is.
pub(crate) fn reorder_cam_waypoints_inner(
    app: &SharedApp,
    new_order: Vec<usize>,
) -> Result<AppState, String> {
    mutate(app, |a| {
        let Some(pending) = &mut a.pending_macro else {
            a.notify(
                "No freecam flythrough is being authored.",
                MessageKind::Warn,
            );
            return;
        };
        let len = pending.cam_waypoints.len();
        let mut seen = vec![false; len];
        let valid = new_order.len() == len
            && new_order.iter().all(|&i| {
                let ok = i < len && !seen[i];
                if i < len {
                    seen[i] = true;
                }
                ok
            });
        if !valid {
            a.notify(
                "Couldn't reorder the camera waypoints — the new order didn't match the list.",
                MessageKind::Warn,
            );
            return;
        }
        pending.cam_waypoints = new_order
            .into_iter()
            .map(|i| pending.cam_waypoints[i].clone())
            .collect();
        renumber_cam_waypoints(&mut pending.cam_waypoints);
    })
}

#[tauri::command]
pub fn reorder_cam_waypoints(
    app: State<'_, SharedApp>,
    new_order: Vec<usize>,
) -> Result<AppState, String> {
    reorder_cam_waypoints_inner(&app, new_order)
}

/// Sets (or clears) one stop's display label — the waypoint editor's inline
/// name field. `label.trim().is_empty()` clears it back to `None` (the
/// editor's "Stop N" fallback), so backspacing a label all the way out
/// behaves the same as never having set one, rather than persisting an
/// empty string. Doesn't affect [`Macro::content_hash`] (see
/// [`crate::input_macro::CamWaypoint::label`]'s own doc comment).
pub(crate) fn set_cam_waypoint_label_inner(
    app: &SharedApp,
    index: usize,
    label: String,
) -> Result<AppState, String> {
    mutate(app, |a| {
        let Some(pending) = &mut a.pending_macro else {
            a.notify(
                "No freecam flythrough is being authored.",
                MessageKind::Warn,
            );
            return;
        };
        if index >= pending.cam_waypoints.len() {
            return;
        }
        let trimmed = label.trim();
        pending.cam_waypoints[index].label = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    })
}

#[tauri::command]
pub fn set_cam_waypoint_label(
    app: State<'_, SharedApp>,
    index: usize,
    label: String,
) -> Result<AppState, String> {
    set_cam_waypoint_label_inner(&app, index, label)
}

/// Jumps the Freecam camera straight to one already-authored stop's
/// position/rotation, without re-flying there — lets the person editing a
/// flythrough jump around to check or redo a stop. Reuses `freecam_set` (the
/// same native call `fly_loop` drives between waypoints on playback, see
/// `input_macro/freecam.rs`) rather than `freecam_start`: the camera is
/// assumed already detached (the person is mid-Freecam-session, the same
/// precondition `add_cam_waypoint` itself relies on — there is no
/// app-visible "is Freecam active" flag beyond a flythrough being authored,
/// see that command's own doc comment), so this only ever *moves* it, never
/// detaches/reattaches it. Gated the same way `add_cam_waypoint` is: refused
/// when there's no pending freecam flythrough being authored at all, since
/// that's the only state this app can tell Freecam is probably active in.
pub(crate) fn jump_cam_waypoint_to_inner(
    app: &SharedApp,
    index: usize,
) -> Result<AppState, String> {
    let dir = extract(app, |a| a.config.vicehook_plugin_dir.clone())?;
    let Some(dir) = dir else {
        return mutate(app, |a| {
            a.notify(
                needs_plugin("Moving the camera", VICEBENCH_PLUGIN),
                MessageKind::Warn,
            );
        });
    };
    let pose = extract(app, |a| {
        let pending = a.pending_macro.as_ref()?;
        let stop = pending.cam_waypoints.get(index)?;
        Some(crate::input_macro::pose_at(stop))
    })?;
    let Some(pose) = pose else {
        return mutate(app, |a| {
            if a.pending_macro.is_none() {
                a.notify(
                    "No freecam flythrough is being authored.",
                    MessageKind::Warn,
                );
            }
            // An out-of-range index silently no-ops, same as the other
            // per-index waypoint commands above.
        });
    };
    if let Err(e) =
        crate::vicehook_plugin::freecam_set(&dir, pose, crate::vicehook_plugin::CamMove::Cut)
    {
        return mutate(app, |a| {
            a.notify(
                format!("Couldn't jump the camera to that stop: {e:#}"),
                MessageKind::Error,
            );
        });
    }
    mutate(app, |a| {
        a.notify(
            format!("Camera jumped to stop {}.", index + 1),
            MessageKind::Info,
        );
    })
}

#[tauri::command(async)]
pub fn jump_cam_waypoint_to(app: State<'_, SharedApp>, index: usize) -> Result<AppState, String> {
    jump_cam_waypoint_to_inner(&app, index)
}

pub(crate) fn preview_pending_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        let Some(pending) = a.pending_macro.clone() else {
            return;
        };
        // Re-entry guard: don't replay into a game that's already being driven
        // by a benchmark or another preview — two player threads would inject
        // the same keys at once.
        if a.active_run.is_some() || a.input.is_playing() {
            a.notify(
                "A benchmark or replay is already running — let it finish first.",
                MessageKind::Warn,
            );
            return;
        }
        // A suite is equally off-limits, even between its scenes: the unlocked
        // run-save window (and a checkpoint's wait) leaves `active_run` None and
        // playback idle, so the busy gate above passes — but a preview started
        // there makes `publish_run_save` skip the suite's next scene (its
        // advance guard is `!is_playing()`), and nothing re-triggers the
        // advance, so the suite silently stalls with scenes still queued. The
        // A/B queue path refuses on `suite_active` for the same reason.
        if a.suite_active {
            a.notify(
                "A suite is already running — let it finish or cancel it first.",
                MessageKind::Warn,
            );
            return;
        }
        if a.monitor.is_attached() {
            // A freecam-pending scene carries camera waypoints and no
            // events (see start_freecam_scene_inner) — the ordinary player
            // has nothing to replay, so Preview routes it through the same
            // flythrough Fly uses for a saved one, rather than teaching the
            // person two different buttons for the same action.
            if !pending.cam_waypoints.is_empty() {
                let count = pending.cam_waypoints.len();
                let ease = pending.cam_ease_override.unwrap_or(a.config.freecam_ease);
                if let Err(e) = a.input.fly(
                    pending.cam_waypoints.clone(),
                    FlyOptions {
                        ease: Some(ease),
                        smooth: pending.cam_smooth,
                        ..FlyOptions::default()
                    },
                ) {
                    a.notify(
                        format!("Could not start the freecam preview: {e:#}"),
                        MessageKind::Error,
                    );
                    return;
                }
                a.notify(
                    format!(
                        "Previewing the flythrough through its {count} camera waypoints — watch it, then come back here to save or discard."
                    ),
                    MessageKind::Info,
                );
                return;
            }
            let hwnd = a
                .monitor
                .pid()
                .and_then(crate::window_util::find_window_for_pid);
            if let Err(e) = a.input.play(pending, a.config.pre_roll(), None, hwnd) {
                a.notify(
                    format!("Could not start the preview replay: {e:#}"),
                    MessageKind::Error,
                );
                return;
            }
            a.notify(
                "Replaying the recording once — watch it, then come back here to save or discard.",
                MessageKind::Info,
            );
        } else {
            a.notify(
                "Launch the game first — Preview replays the recording into it, same as a real run.",
                MessageKind::Warn,
            );
        }
    })
}

#[tauri::command(async)]
pub fn preview_pending(app: State<'_, SharedApp>) -> Result<AppState, String> {
    preview_pending_inner(&app)
}

pub(crate) fn stop_preview_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        a.input.stop_playback();
    })
}

#[tauri::command(async)]
pub fn stop_preview(app: State<'_, SharedApp>) -> Result<AppState, String> {
    stop_preview_inner(&app)
}

/// Drives the named scene's scouted waypoints with the game's own driver: the
/// companion plugin's `drive_to`/`walk_to` natives put the game's AI behind the
/// wheel and follow the roads (the same driver a benchmark's route scene uses).
/// This is NOT a benchmark run — no telemetry, no `run.json`;
/// it's a way to traverse a route (the execution half of the autonomous
/// pipeline, and the user-facing entry point for a scouted path). Resolves the
/// scene by its stable name identity (the list may have re-sorted since the
/// snapshot), refuses while a benchmark, replay, drive or suite is already
/// driving the game, and when the scene has no scouted waypoints or the game
/// isn't up. `Stop` ends a drive (it shares playback's stop/active flags).
pub(crate) fn drive_scene_inner(app: &SharedApp, scene_name: String) -> Result<AppState, String> {
    mutate(app, |a| {
        if busy(a) {
            return;
        }
        // By name: the list may have been sorted again since. Cloned, so the
        // borrow of it ends before the notes below.
        let Some(scene) = saved(a, &scene_name) else {
            return;
        };
        start_drive(a, &scene);
    })
}

/// One driver at a time: a benchmark, a replay or another drive already has
/// the keys, and a suite has them even between its scenes (its next one would
/// skip and stall).
fn busy(a: &mut App) -> bool {
    let why = if a.active_run.is_some() || a.input.is_playing() {
        "A benchmark or replay is already running — let it finish first."
    } else if a.suite_active {
        "A suite is already running — let it finish or cancel it first."
    } else {
        return false;
    };
    a.notify(why, MessageKind::Warn);
    true
}

fn saved(a: &mut App, name: &str) -> Option<Macro> {
    let found = a
        .scenes
        .iter()
        .find(|(_, m)| m.name == name)
        .map(|(_, m)| m.clone());
    if found.is_none() {
        a.notify(
            format!("Scene \"{name}\" is no longer in your scenes folder."),
            MessageKind::Warn,
        );
    }
    found
}

fn start_drive(a: &mut App, scene: &Macro) {
    let name = &scene.name;
    if scene.waypoints.is_empty() {
        a.notify(
            format!(
                "Scene \"{name}\" has no scouted waypoints — record it with the position plugin enabled (or install a route pack) before driving it."
            ),
            MessageKind::Warn,
        );
        return;
    }
    if !a.monitor.is_attached() {
        a.notify(
            "Launch the game first — Drive steers the route into it.",
            MessageKind::Warn,
        );
        return;
    }
    let options = DriveOptions {
        on_foot: scene.on_foot,
        style: scene.drive_style,
        // Planned on the map: nobody was ever there to begin with.
        start: scene.scene_state.clone().filter(|s| s.from_map),
        ..DriveOptions::default()
    };
    let doing = match (options.start.is_some(), options.on_foot) {
        (true, _) => "Getting you to the start of",
        (false, true) => "Walking",
        (false, false) => "Driving",
    };
    // `drive` starts a thread and returns. It needs the plugin, and says so
    // itself when there is none.
    if let Err(e) = a.input.drive(scene.waypoints.clone(), options) {
        a.notify(
            format!("Could not start the route drive: {e:#}"),
            MessageKind::Error,
        );
        return;
    }
    a.notify(
        format!(
            "{doing} \"{name}\", {} waypoints. Stop ends it.",
            scene.waypoints.len()
        ),
        MessageKind::Info,
    );
}

#[tauri::command(async)]
pub fn drive_scene(app: State<'_, SharedApp>, scene_name: String) -> Result<AppState, String> {
    drive_scene_inner(&app, scene_name)
}

/// Starts a freecam flythrough for a saved scene — the "Fly" counterpart to
/// [`drive_scene`]'s "Drive" (same busy guards, same by-name resolution
/// pattern, same "Stop ends it" semantics via the shared playback flags).
pub(crate) fn fly_scene_inner(app: &SharedApp, scene_name: String) -> Result<AppState, String> {
    let shared = app.clone();
    mutate(app, |a| {
        if busy(a) {
            return;
        }
        let Some(scene) = saved(a, &scene_name) else {
            return;
        };
        start_flight(a, scene, Some(shared));
    })
}

/// `keep` is where the heights go once they're measured, for a scene that's
/// saved.
fn start_flight(a: &mut App, scene: Macro, keep: Option<SharedApp>) {
    let measure = scene.needs_heights();
    let name = scene.name;
    let count = scene.cam_waypoints.len();
    if count == 0 {
        a.notify(
            format!(
                "Scene \"{name}\" carries no camera waypoints — make one with Start a camera route first."
            ),
            MessageKind::Warn,
        );
        return;
    }
    if !a.monitor.is_attached() {
        a.notify(
            "Launch the game first — Fly flies the camera into it.",
            MessageKind::Warn,
        );
        return;
    }
    let options = FlyOptions {
        ease: Some(scene.cam_ease_override.unwrap_or(a.config.freecam_ease)),
        smooth: scene.cam_smooth,
        ..FlyOptions::default()
    };
    let started = if measure {
        let scene_name = name.clone();
        a.input
            .measure_and_fly(scene.cam_waypoints, options, move |stops| {
                if let Some(app) = keep {
                    lock_app(&app).keep_heights(&scene_name, stops);
                }
            })
    } else {
        a.input.fly(scene.cam_waypoints, options)
    };
    if let Err(e) = started {
        a.notify(
            format!("Could not start the freecam flythrough: {e:#}"),
            MessageKind::Error,
        );
        return;
    }
    let text = if measure {
        format!(
            "Measuring the ground under \"{name}\" first. That takes you to {count} places along it, once. Then it flies."
        )
    } else {
        format!(
            "Flying \"{name}\" through its {count} camera waypoints — Stop ends the flythrough."
        )
    };
    a.notify(text, MessageKind::Info);
}

/// Runs a route planned on the map once, without saving it: for trying it out
/// before it's worth keeping.
pub(crate) fn try_plan_inner(
    app: &SharedApp,
    plan: crate::scene_plan::ScenePlan,
) -> Result<AppState, String> {
    let scene =
        crate::scene_plan::build(&plan).map_err(|e| format!("This can't be tried: {e:#}."))?;
    try_scene_inner(app, scene)
}

fn try_scene_inner(app: &SharedApp, scene: Macro) -> Result<AppState, String> {
    mutate(app, |a| {
        if busy(a) {
            return;
        }
        if scene.cam_waypoints.is_empty() {
            start_drive(a, &scene);
        } else {
            start_flight(a, scene, None);
        }
    })
}

#[tauri::command(async)]
pub fn try_plan(
    app: State<'_, SharedApp>,
    plan: crate::scene_plan::ScenePlan,
) -> Result<AppState, String> {
    try_plan_inner(&app, plan)
}

#[tauri::command(async)]
pub fn fly_scene(app: State<'_, SharedApp>, scene_name: String) -> Result<AppState, String> {
    fly_scene_inner(&app, scene_name)
}

pub(crate) fn capture_position_inner(app: &SharedApp) -> Result<AppState, String> {
    let dir = extract(app, |a| a.config.vicehook_plugin_dir.clone())?;
    let Some(dir) = dir else {
        return snapshot_only(app);
    };
    // Blocking plugin round-trip — no lock held, so telemetry keeps streaming.
    let captured = crate::vicehook_plugin::get_position(&dir);
    let ok = captured.is_ok();
    let result = mutate(app, |a| match captured {
        Ok((x, y, z, heading)) => {
            if let Some(pending) = &mut a.pending_macro {
                let state = pending.scene_state.get_or_insert_with(Default::default);
                state.x = x;
                state.y = y;
                state.z = z;
                state.heading = heading;
                // A fresh manual capture supersedes whatever catalog pick the
                // position may have started from.
                state.location_catalog_id = None;
            }
            a.notify("Position captured.", MessageKind::Info);
        }
        Err(e) => a.notify(
            format!("Couldn't capture position: {e:#}"),
            MessageKind::Error,
        ),
    });
    if ok {
        // Best-effort, after the lock is released — see `toast_in_game`.
        let _ = crate::vicehook_plugin::show_toast(&dir, "Position captured");
    }
    result
}

#[tauri::command(async)]
pub fn capture_position(app: State<'_, SharedApp>) -> Result<AppState, String> {
    capture_position_inner(&app)
}

/// The location picker's per-row action: moves the player to a catalog
/// location right now and, when a scene is being built, makes it that
/// scene's start.
///
/// The catalog has no heights, so the plugin finds the ground
/// ([`crate::vicehook_plugin::teleport_to_ground`]) and answers with where the
/// player really ended up. That whole answer — z and heading included — goes
/// onto the scene, so its start is a spot somebody actually stood on.
///
/// Without a plugin, or when the teleport fails, the scene still gets the
/// catalog's `(x, y)`, and its z goes back to `0.0`: whatever height it had
/// belonged to a different place. [`crate::vicehook_plugin::apply_scene_state`]
/// knows to look for the ground when it meets that combination. The message
/// says which of these happened, so "teleported" is never claimed for a form
/// that was only filled in.
pub(crate) fn teleport_to_catalog_location_inner(
    app: &SharedApp,
    x: f32,
    y: f32,
    source_id: String,
) -> Result<AppState, String> {
    let dir = extract(app, |a| a.config.vicehook_plugin_dir.clone())?;
    // Blocking plugin round-trip — no lock held, so telemetry keeps streaming.
    let landed = dir
        .as_deref()
        .map(|dir| crate::vicehook_plugin::teleport_to_ground(dir, x, y));
    let ok = matches!(landed, Some(Ok(_)));
    let result = mutate(app, |a| {
        let recorded = if let Some(pending) = &mut a.pending_macro {
            let state = pending.scene_state.get_or_insert_with(Default::default);
            match &landed {
                Some(Ok((x, y, z, heading))) => {
                    (state.x, state.y, state.z, state.heading) = (*x, *y, *z, *heading);
                }
                _ => (state.x, state.y, state.z) = (x, y, 0.0),
            }
            state.location_catalog_id = Some(source_id);
            true
        } else {
            false
        };
        match (landed, recorded) {
            (Some(Ok(_)), true) => a.notify(
                "Teleported. This is now the scene's start.",
                MessageKind::Info,
            ),
            (Some(Ok(_)), false) => a.notify("Teleported.", MessageKind::Info),
            (Some(Err(e)), true) => a.notify(
                format!("Saved as the scene's start, but the teleport failed: {e:#}"),
                MessageKind::Error,
            ),
            (Some(Err(e)), false) => {
                a.notify(format!("Couldn't teleport: {e:#}"), MessageKind::Error)
            }
            (None, true) => a.notify(
                needs_plugin(
                    "Saved as the scene's start. Teleporting there",
                    VICEBENCH_PLUGIN,
                ),
                MessageKind::Warn,
            ),
            (None, false) => a.notify(
                needs_plugin("Teleporting", VICEBENCH_PLUGIN),
                MessageKind::Warn,
            ),
        }
    });
    if ok && let Some(dir) = dir {
        let _ = crate::vicehook_plugin::show_toast(&dir, "Teleported");
    }
    result
}

#[tauri::command(async)]
pub fn teleport_to_catalog_location(
    app: State<'_, SharedApp>,
    x: f32,
    y: f32,
    source_id: String,
) -> Result<AppState, String> {
    teleport_to_catalog_location_inner(&app, x, y, source_id)
}

pub(crate) fn capture_weapon_inner(app: &SharedApp) -> Result<AppState, String> {
    let dir = extract(app, |a| a.config.vicehook_plugin_dir.clone())?;
    let Some(dir) = dir else {
        // Notify and return the snapshot in one lock acquisition.
        return mutate(app, |a| {
            a.notify(
                needs_plugin("Capturing a weapon", VICEBENCH_PLUGIN),
                MessageKind::Warn,
            );
        });
    };
    let captured = crate::vicehook_plugin::get_weapon(&dir);
    let ok = captured.is_ok();
    let result = mutate(app, |a| match captured {
        Ok(hash) => {
            if let Some(pending) = &mut a.pending_macro {
                pending
                    .scene_state
                    .get_or_insert_with(Default::default)
                    .weapon_hash = Some(hash);
            }
            a.notify("Weapon captured.", MessageKind::Info);
        }
        Err(e) => a.notify(
            format!("Couldn't capture weapon: {e:#}"),
            MessageKind::Error,
        ),
    });
    if ok {
        let _ = crate::vicehook_plugin::show_toast(&dir, "Weapon captured");
    }
    result
}

#[tauri::command(async)]
pub fn capture_weapon(app: State<'_, SharedApp>) -> Result<AppState, String> {
    capture_weapon_inner(&app)
}

pub(crate) fn capture_wanted_level_inner(app: &SharedApp) -> Result<AppState, String> {
    let dir = extract(app, |a| a.config.vicehook_plugin_dir.clone())?;
    let Some(dir) = dir else {
        // Notify and return the snapshot in one lock acquisition.
        return mutate(app, |a| {
            a.notify(
                needs_plugin("Capturing the wanted level", VICEBENCH_PLUGIN),
                MessageKind::Warn,
            );
        });
    };
    let captured = crate::vicehook_plugin::get_wanted_level(&dir);
    let ok = captured.is_ok();
    let result = mutate(app, |a| match captured {
        Ok(level) => {
            if let Some(pending) = &mut a.pending_macro {
                pending
                    .scene_state
                    .get_or_insert_with(Default::default)
                    .captured_wanted_level = Some(level);
            }
            a.notify("Wanted level captured.", MessageKind::Info);
        }
        Err(e) => a.notify(
            format!("Couldn't capture wanted level: {e:#}"),
            MessageKind::Error,
        ),
    });
    if ok {
        let _ = crate::vicehook_plugin::show_toast(&dir, "Wanted level captured");
    }
    result
}

#[tauri::command(async)]
pub fn capture_wanted_level(app: State<'_, SharedApp>) -> Result<AppState, String> {
    capture_wanted_level_inner(&app)
}

pub(crate) fn capture_vehicle_inner(app: &SharedApp) -> Result<AppState, String> {
    let dir = extract(app, |a| a.config.kerosene_addon_dir.clone())?;
    let Some(dir) = dir else {
        return mutate(app, |a| {
            a.notify(
                needs_plugin("Capturing a vehicle", KEROSENE),
                MessageKind::Warn,
            );
        });
    };
    // `capture_vehicle` is a plain file read (unlike `get_position`/
    // `get_weapon`, which poll a plugin command/result round-trip up to a
    // 5s timeout), but it's still real I/O with no reason to hold the shared
    // lock across it — same extract-then-unlocked-then-mutate split as its
    // two siblings above, so it stays correct if it ever grows a slower path.
    let captured = crate::kerosene_addon_plugin::capture_vehicle(&dir);
    let ok = captured.is_ok();
    let result = mutate(app, |a| match captured {
        Ok(key) => {
            if let Some(pending) = &mut a.pending_macro {
                pending
                    .scene_state
                    .get_or_insert_with(Default::default)
                    .vehicle_model_key = Some(key);
            }
            a.notify("Vehicle captured.", MessageKind::Info);
        }
        Err(e) => a.notify(
            format!("Couldn't capture vehicle: {e:#}"),
            MessageKind::Error,
        ),
    });
    if ok {
        // Vehicle capture reads the Kerosene addon dir above, but the toast
        // itself always goes out through the ViceHook plugin (the only one
        // that can draw in-game text) — a separate dir, read fresh here.
        toast_in_game(app, "Vehicle captured");
    }
    result
}

#[tauri::command(async)]
pub fn capture_vehicle(app: State<'_, SharedApp>) -> Result<AppState, String> {
    capture_vehicle_inner(&app)
}

/// Captures the full starting state in ONE call — position, weapon and
/// vehicle — as the fast path next to the three individual Capture buttons
/// (which stay). Each part keeps its own success/failure/unset-dir message,
/// so the bundle never says less than the three single captures would;
/// `notify` is a single slot (last write wins), so the per-part messages are
/// joined into one. Every part that succeeded is applied in one mutate.
///
/// Lock discipline mirrors the three single captures: both dirs are read in
/// one short lock hold, the plugin round-trips and the addon file read all
/// run UNLOCKED (each can block up to its timeout), then one mutate applies
/// whatever succeeded. A part whose dir is unset is skipped exactly like its
/// single counterpart: position silently (no message), weapon/vehicle warn
/// with the same "Set one in App settings." text.
pub(crate) fn capture_scene_state_inner(app: &SharedApp) -> Result<AppState, String> {
    let dirs = extract(app, |a| {
        (
            a.config.vicehook_plugin_dir.clone(),
            a.config.kerosene_addon_dir.clone(),
        )
    })?;
    let (vicehook_dir, kerosene_dir) = dirs;

    // Unlocked I/O — the three single captures' round-trips, in one window.
    let position = vicehook_dir
        .as_ref()
        .map(|dir| crate::vicehook_plugin::get_position(dir));
    let weapon = vicehook_dir
        .as_ref()
        .map(|dir| crate::vicehook_plugin::get_weapon(dir));
    let vehicle = kerosene_dir
        .as_ref()
        .map(|dir| crate::kerosene_addon_plugin::capture_vehicle(dir));
    let wanted_level = vicehook_dir
        .as_ref()
        .map(|dir| crate::vicehook_plugin::get_wanted_level(dir));

    // Read before `mutate` moves `position`/`weapon`/`vehicle`/`wanted_level`
    // into its match arms below, so the toast after it can say which parts
    // actually landed.
    let mut captured_parts: Vec<&str> = Vec::new();
    if matches!(position, Some(Ok(_))) {
        captured_parts.push("position");
    }
    if matches!(weapon, Some(Ok(_))) {
        captured_parts.push("weapon");
    }
    if matches!(vehicle, Some(Ok(_))) {
        captured_parts.push("vehicle");
    }
    if matches!(wanted_level, Some(Ok(_))) {
        captured_parts.push("wanted level");
    }

    let result = mutate(app, |a| {
        let mut messages: Vec<(String, MessageKind)> = Vec::new();

        // Position: dir unset → silent skip (mirrors capture_position).
        match position {
            Some(Ok((x, y, z, heading))) => {
                if let Some(pending) = &mut a.pending_macro {
                    let state = pending.scene_state.get_or_insert_with(Default::default);
                    state.x = x;
                    state.y = y;
                    state.z = z;
                    state.heading = heading;
                    state.location_catalog_id = None;
                }
                messages.push(("Position captured.".to_string(), MessageKind::Info));
            }
            Some(Err(e)) => messages.push((
                format!("Couldn't capture position: {e:#}"),
                MessageKind::Error,
            )),
            None => {}
        }

        // Weapon: dir unset → the same warn the single capture gives.
        match weapon {
            Some(Ok(hash)) => {
                if let Some(pending) = &mut a.pending_macro {
                    pending
                        .scene_state
                        .get_or_insert_with(Default::default)
                        .weapon_hash = Some(hash);
                }
                messages.push(("Weapon captured.".to_string(), MessageKind::Info));
            }
            Some(Err(e)) => messages.push((
                format!("Couldn't capture weapon: {e:#}"),
                MessageKind::Error,
            )),
            None => messages.push((
                needs_plugin("Capturing a weapon", VICEBENCH_PLUGIN),
                MessageKind::Warn,
            )),
        }

        // Vehicle: dir unset → the same warn the single capture gives.
        match vehicle {
            Some(Ok(key)) => {
                if let Some(pending) = &mut a.pending_macro {
                    let state = pending.scene_state.get_or_insert_with(Default::default);
                    // Not over the one the recording was driven in.
                    if !state.seated {
                        state.vehicle_model_key = Some(key);
                    }
                }
                messages.push(("Vehicle captured.".to_string(), MessageKind::Info));
            }
            Some(Err(e)) => messages.push((
                format!("Couldn't capture vehicle: {e:#}"),
                MessageKind::Error,
            )),
            None => messages.push((
                needs_plugin("Capturing a vehicle", KEROSENE),
                MessageKind::Warn,
            )),
        }

        // Wanted level: dir unset → the same warn the single capture gives.
        match wanted_level {
            Some(Ok(level)) => {
                if let Some(pending) = &mut a.pending_macro {
                    pending
                        .scene_state
                        .get_or_insert_with(Default::default)
                        .captured_wanted_level = Some(level);
                }
                messages.push(("Wanted level captured.".to_string(), MessageKind::Info));
            }
            Some(Err(e)) => messages.push((
                format!("Couldn't capture wanted level: {e:#}"),
                MessageKind::Error,
            )),
            None => messages.push((
                needs_plugin("Capturing the wanted level", VICEBENCH_PLUGIN),
                MessageKind::Warn,
            )),
        }

        // One notify for the whole bundle: the worst kind wins (Error over
        // Warn over Info) so a partial failure isn't dressed up as a success.
        let kind = if messages.iter().any(|(_, k)| *k == MessageKind::Error) {
            MessageKind::Error
        } else if messages.iter().any(|(_, k)| *k == MessageKind::Warn) {
            MessageKind::Warn
        } else {
            MessageKind::Info
        };
        let text = messages
            .into_iter()
            .map(|(m, _)| m)
            .collect::<Vec<_>>()
            .join(" ");
        if !text.is_empty() {
            a.notify(text, kind);
        }
    });
    if !captured_parts.is_empty() {
        toast_in_game(app, format!("Captured: {}", captured_parts.join(", ")));
    }
    result
}

#[tauri::command(async)]
pub fn capture_scene_state(app: State<'_, SharedApp>) -> Result<AppState, String> {
    capture_scene_state_inner(&app)
}

pub(crate) fn clear_scene_state_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        if let Some(pending) = &mut a.pending_macro {
            pending.scene_state = None;
        }
    })
}

#[tauri::command]
pub fn clear_scene_state(app: State<'_, SharedApp>) -> Result<AppState, String> {
    clear_scene_state_inner(&app)
}

/// Edits the pending scene's captured starting state by hand (weather id,
/// frozen weather, clear wanted level, god mode) — everything "Capture"
/// can't read back from the game.
pub(crate) fn update_scene_state_inner(
    app: &SharedApp,
    state: SceneState,
) -> Result<AppState, String> {
    mutate(app, |a| match &mut a.pending_macro {
        Some(pending) => pending.scene_state = Some(state),
        None => a.notify(
            "Nothing to edit — start a recording first, then set its starting state.",
            MessageKind::Warn,
        ),
    })
}

#[tauri::command]
pub fn update_scene_state(
    app: State<'_, SharedApp>,
    state: SceneState,
) -> Result<AppState, String> {
    update_scene_state_inner(&app, state)
}

/// Resolves a typed vehicle display name to its 64-bit model key via the
/// verified catalog, so the frontend's vehicle picker can confirm a name
/// before saving it into a scene's `vehicle_name`. Errors for unknown names
/// or names without a verified key. The key comes back as a decimal string:
/// it's a 64-bit value that JavaScript numbers can't hold exactly, and the
/// frontend only needs it to confirm the name resolves (the scene stores the
/// name and the backend re-resolves it at apply time).
#[tauri::command]
pub fn resolve_vehicle_name(name: String) -> Result<String, String> {
    crate::vehicle_catalog::resolve(&name).map(|key| key.to_string())
}

/// Resolves a typed weapon display name to its 32-bit item-catalog hash via
/// the verified catalog, so the frontend's weapon picker can confirm a name
/// before saving it into a scene's `weapon_name`. Errors for unknown names
/// and for unique variants (a variant needs Kerosene to fit its part onto the
/// base gun; the error names the base weapon instead). The hash comes back as
/// a decimal string like the vehicle key: the frontend only needs it to
/// confirm the name resolves (the scene stores the name and the backend
/// re-resolves it at apply time).
#[tauri::command]
pub fn resolve_weapon_name(name: String) -> Result<String, String> {
    crate::weapon_catalog::resolve(&name).map(|hash| hash.to_string())
}

/// Lists the verified vehicle catalog for the frontend's vehicle picker — a
/// read-only browse/search surface that sits in front of
/// `resolve_vehicle_name`, which still does the real validate-before-stamp
/// round trip when a row is picked. Infallible (no disk/plugin I/O), but
/// wrapped in `Ok` like every other command, so the generator's
/// `Result<T, String>` convention stays uniform across the command surface.
#[tauri::command]
pub fn list_vehicle_catalog() -> Result<Vec<VehicleCatalogEntry>, String> {
    Ok(crate::vehicle_catalog::all()
        .iter()
        .map(|r| VehicleCatalogEntry {
            name: r.name.clone(),
            display: r.title.clone().unwrap_or_else(|| r.name.clone()),
            category: r.category.clone(),
            resolvable: true,
        })
        .collect())
}

/// Lists the verified weapon catalog for the frontend's weapon picker — same
/// read-only role as [`list_vehicle_catalog`], in front of
/// `resolve_weapon_name`.
#[tauri::command]
pub fn list_weapon_catalog() -> Result<Vec<WeaponCatalogEntry>, String> {
    Ok(crate::weapon_catalog::all()
        .iter()
        .map(|r| WeaponCatalogEntry {
            name: r.name.clone(),
            category: r.category.clone(),
            maker: r.maker.clone(),
            class: r.class.clone(),
            caliber: r.caliber.clone(),
            resolvable: r.kind == crate::weapon_catalog::WeaponKind::Weapon,
        })
        .collect())
}

/// Lists the bundled location catalog for the frontend's location picker —
/// same read-only browse/group/search role as [`list_vehicle_catalog`]/
/// [`list_weapon_catalog`], but there is no `resolve_location_name`/apply-time
/// resolution step behind it: picking a row stamps its own `(x, y)` straight
/// onto the scene (`update_scene_state`), which already needs no further
/// lookup — see `crate::location_catalog`'s module docs for why there's no
/// `z`/heading to resolve either.
#[tauri::command]
pub fn list_location_catalog(
    app: State<'_, SharedApp>,
) -> Result<Vec<LocationCatalogEntry>, String> {
    let confirmations = extract(&app, |a| a.location_confirmations.clone())?;
    Ok(crate::location_catalog::all()
        .iter()
        .map(|r| LocationCatalogEntry {
            region: (!r.region.is_empty()).then(|| r.region.clone()),
            raw_address: (!r.raw_address.is_empty()).then(|| r.raw_address.clone()),
            category: r.category.clone(),
            name: r.name.clone(),
            x: r.position.map(|(x, _)| x),
            y: r.position.map(|(_, y)| y),
            status: if confirmations.is_confirmed(&r.source_id) {
                LocationStatus::Confirmed
            } else {
                LocationStatus::Approximate
            },
            source_id: r.source_id.clone(),
        })
        .collect())
}

/// Gives a resolved, armable weapon by name RIGHT NOW — the picker's "Give
/// now" action, an immediate native call so the person can confirm the
/// weapon is actually in hand before building the rest of the scene around
/// it. Resolves through the same verified catalog as `resolve_weapon_name`;
/// a resolve failure (unknown name, or a unique variant — see
/// `crate::weapon_catalog`'s module docs) is reported WITHOUT ever reaching
/// the plugin. Distinct from "use for this scene" (`resolve_weapon_name` +
/// `update_scene_state`, unchanged): that only stamps the name onto the
/// pending scene for the checkpoint-apply path to re-resolve and arm on
/// every future run; this arms it in-game immediately and doesn't touch the
/// scene state at all.
pub(crate) fn give_weapon_by_name_inner(app: &SharedApp, name: String) -> Result<AppState, String> {
    let dir = extract(app, |a| a.config.vicehook_plugin_dir.clone())?;
    let Some(dir) = dir else {
        return mutate(app, |a| {
            a.notify(
                needs_plugin("Giving a weapon", VICEBENCH_PLUGIN),
                MessageKind::Warn,
            );
        });
    };
    let hash = match crate::weapon_catalog::resolve(&name) {
        Ok(hash) => hash,
        Err(e) => {
            return mutate(app, |a| {
                a.notify(format!("Can't give \"{name}\": {e}"), MessageKind::Error);
            });
        }
    };
    let given = crate::vicehook_plugin::give_weapon(&dir, hash);
    let ok = given.is_ok();
    let result = mutate(app, |a| match &given {
        Ok(()) => a.notify(format!("Gave \"{name}\"."), MessageKind::Info),
        Err(e) => a.notify(
            format!("Couldn't give \"{name}\": {e:#}"),
            MessageKind::Error,
        ),
    });
    if ok {
        let _ = crate::vicehook_plugin::show_toast(&dir, &format!("Gave {name}"));
    }
    result
}

#[tauri::command(async)]
pub fn give_weapon_by_name(app: State<'_, SharedApp>, name: String) -> Result<AppState, String> {
    give_weapon_by_name_inner(&app, name)
}

/// Spawns a resolved, keyed vehicle by name RIGHT NOW, next to the player —
/// the picker's "Spawn now" action, mirroring [`give_weapon_by_name_inner`].
/// Needs BOTH plugin folders: the ViceHook plugin to read the player's
/// current position (there's no captured scene position to spawn at yet —
/// the whole point of this action is spawning the vehicle BEFORE the rest of
/// the scene is built around it) and the Kerosene addon to spawn the vehicle
/// itself. A resolve failure (unknown name, or a row with no verified model
/// key — see `crate::vehicle_catalog`'s module docs) is reported WITHOUT
/// reaching either plugin. Distinct from "use for this scene"
/// (`resolve_vehicle_name` + `update_scene_state`, unchanged): that only
/// stamps the name for the checkpoint-apply path to re-resolve and respawn
/// at the scene's captured position on every future run; this spawns it
/// in-game immediately, at wherever the player happens to be standing right
/// now, and doesn't touch the scene state at all.
pub(crate) fn spawn_vehicle_by_name_inner(
    app: &SharedApp,
    name: String,
) -> Result<AppState, String> {
    let (vicehook_dir, kerosene_dir) = extract(app, |a| {
        (
            a.config.vicehook_plugin_dir.clone(),
            a.config.kerosene_addon_dir.clone(),
        )
    })?;
    let (Some(vicehook_dir), Some(kerosene_dir)) = (vicehook_dir, kerosene_dir) else {
        return mutate(app, |a| {
            a.notify(
                needs_plugin("Spawning a vehicle", KEROSENE),
                MessageKind::Warn,
            );
        });
    };
    let key = match crate::vehicle_catalog::resolve(&name) {
        Ok(key) => key,
        Err(e) => {
            return mutate(app, |a| {
                a.notify(format!("Can't spawn \"{name}\": {e}"), MessageKind::Error);
            });
        }
    };
    let spawned = match crate::vicehook_plugin::get_position(&vicehook_dir) {
        Ok((x, y, z, heading)) => {
            crate::kerosene_addon_plugin::spawn_vehicle(&kerosene_dir, key, x, y, z, heading)
                .map_err(|e| format!("{e:#}"))
        }
        Err(e) => Err(format!("couldn't read the player's position: {e:#}")),
    };
    let ok = spawned.is_ok();
    let result = mutate(app, |a| match &spawned {
        Ok(()) => a.notify(format!("Spawned \"{name}\"."), MessageKind::Info),
        Err(e) => a.notify(
            format!("Couldn't spawn \"{name}\": {e}"),
            MessageKind::Error,
        ),
    });
    if ok {
        let _ = crate::vicehook_plugin::show_toast(&vicehook_dir, &format!("Spawned {name}"));
    }
    result
}

#[tauri::command(async)]
pub fn spawn_vehicle_by_name(app: State<'_, SharedApp>, name: String) -> Result<AppState, String> {
    spawn_vehicle_by_name_inner(&app, name)
}

// ── Scene dialogs (combined: pick + act + notify) ───────────────────────

/// Whether two scenes are one and the same, whoever has them and whatever they
/// call it: one of yours may have got a number when it was added.
fn same_scene(a: &Macro, b: &Macro) -> bool {
    let plain = |scene: &Macro| {
        let mut scene = scene.clone();
        scene.imported = false;
        scene.name.clear();
        serde_json::to_value(scene).ok()
    };
    plain(a).is_some_and(|a| Some(a) == plain(b))
}

/// `name`, or with a number after it when that one's taken: "Coast drive 2".
fn unused_name(a: &App, name: &str) -> Option<String> {
    let dir = a.config.scenes_dir_abs();
    let taken = |name: &str| {
        // By file too: two names can end up as the same one.
        a.scenes
            .iter()
            .any(|(_, m)| m.name.eq_ignore_ascii_case(name))
            || dir
                .join(format!(
                    "{}.vmacro.json",
                    crate::input_macro::sanitize_filename(name)
                ))
                .exists()
    };
    std::iter::once(name.to_string())
        .chain((2..1000).map(|n| format!("{name} {n}")))
        .find(|name| !taken(name))
}

/// What a scene in a file is, before it's one of yours.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub enum SharedKind {
    /// Somebody's own keys and mouse.
    Recording,
    Drive,
    Walk,
    Flight,
}

/// All there is to show about a scene that's sent or has been sent.
#[derive(Clone, Debug, Serialize)]
pub struct SharedScene {
    pub name: String,
    /// What it would be called here, when there's another with its name.
    pub added_as: String,
    /// This very scene is here already.
    pub already: bool,
    pub kind: SharedKind,
    /// Its way over the map, in the game's coordinates.
    pub path: Vec<PlanPoint>,
    /// Planned on the map: between two places of `path` it follows the roads.
    pub from_map: bool,
    /// Flown like a drone, through every stop without a corner.
    pub smooth: bool,
    pub duration_s: f64,
    /// By the name the game has for it.
    pub vehicle: Option<String>,
    pub style: DriveStyle,
    /// A weather id, or empty.
    pub weather: String,
    /// It carries its maker's game settings, for runs to use.
    pub has_settings: bool,
    /// A flight nobody has flown yet.
    pub needs_heights: bool,
    pub vehicle_needs_kerosene: bool,
    pub requires_mods: Vec<String>,
    /// The layer it was made on.
    pub layer: Option<LayerId>,
    /// It can be run once without being added. A recording can't: it needs
    /// its start set up.
    pub can_try: bool,
    pub bytes: usize,
}

/// Enough for a line on a small map.
const MOST_POINTS: usize = 600;

fn shared_scene(a: &App, scene: &Macro, bytes: usize) -> SharedScene {
    let kind = if !scene.cam_waypoints.is_empty() {
        SharedKind::Flight
    } else if !scene.events.is_empty() || scene.waypoints.is_empty() {
        SharedKind::Recording
    } else if scene.on_foot {
        SharedKind::Walk
    } else {
        SharedKind::Drive
    };
    let all: Vec<PlanPoint> = if kind == SharedKind::Flight {
        scene
            .cam_waypoints
            .iter()
            .map(|w| PlanPoint { x: w.x, y: w.y })
            .collect()
    } else {
        scene
            .waypoints
            .iter()
            .map(|w| PlanPoint { x: w.x, y: w.y })
            .collect()
    };
    let every = all.len().div_ceil(MOST_POINTS).max(1);
    let mut path: Vec<PlanPoint> = all.iter().copied().step_by(every).collect();
    if let (Some(last), Some(end)) = (path.last().copied(), all.last().copied())
        && last != end
    {
        path.push(end);
    }
    let state = scene.scene_state.as_ref();
    if path.is_empty()
        && let Some(s) = state
    {
        path.push(PlanPoint { x: s.x, y: s.y });
    }
    let vehicle = state.and_then(|s| {
        let row = crate::vehicle_catalog::all().iter().find(|v| {
            s.vehicle_model_key == Some(v.model_key)
                || (s.vehicle_model_key.is_none() && s.vehicle_name.as_deref() == Some(&v.name))
        });
        match row {
            Some(v) => Some(v.title.clone().unwrap_or_else(|| v.name.clone())),
            None => s.vehicle_name.clone(),
        }
    });
    let name = scene.name.trim().to_string();
    SharedScene {
        already: a.scenes.iter().any(|(_, mine)| same_scene(mine, scene)),
        added_as: unused_name(a, &name).unwrap_or_else(|| name.clone()),
        name,
        can_try: kind != SharedKind::Recording,
        kind,
        path,
        from_map: state.is_some_and(|s| s.from_map),
        smooth: scene.cam_smooth,
        duration_s: scene.length_ms() as f64 / 1000.0,
        vehicle,
        style: scene.drive_style,
        weather: state.map(|s| s.weather.clone()).unwrap_or_default(),
        has_settings: scene.creator_settings.is_some(),
        needs_heights: scene.needs_heights(),
        vehicle_needs_kerosene: state.is_some_and(|s| {
            crate::checkpoint::vehicle_needs_kerosene(s, a.config.kerosene_addon_dir.as_deref())
        }),
        requires_mods: scene.requires_mods.clone(),
        layer: scene.layer(),
        bytes,
    }
}

fn parse_scene(text: &str) -> Result<Macro, String> {
    let scene: Macro = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| "This isn't a VIceBench scene, or it's damaged.".to_string())?;
    // It would save as a nameless ghost in the list.
    if scene.name.trim().is_empty() {
        return Err("This scene has no name, so it can't be used.".to_string());
    }
    Ok(scene)
}

pub(crate) fn look_at_scene_inner(app: &SharedApp, text: &str) -> Result<SharedScene, String> {
    let scene = parse_scene(text)?;
    extract(app, |a| shared_scene(a, &scene, text.len()))
}

/// What's in a scene file somebody sent.
#[tauri::command(async)]
pub fn look_at_scene(app: State<'_, SharedApp>, text: String) -> Result<SharedScene, String> {
    look_at_scene_inner(&app, &text)
}

fn scene_text(app: &SharedApp, name: &str) -> Result<(Macro, String), String> {
    let scene = extract(app, |a| {
        a.scenes
            .iter()
            .find(|(_, m)| m.name == name)
            .map(|(_, m)| m.clone())
    })?
    .ok_or_else(|| format!("Scene \"{name}\" is no longer in your scenes folder."))?;
    let text = serde_json::to_string_pretty(&scene).map_err(|e| e.to_string())?;
    Ok((scene, text))
}

/// The same about one of yours, for sharing it.
#[tauri::command(async)]
pub fn scene_details(app: State<'_, SharedApp>, name: String) -> Result<SharedScene, String> {
    let (scene, text) = scene_text(&app, &name)?;
    extract(&app, |a| shared_scene(a, &scene, text.len()))
}

/// Puts a scene somebody sent among yours.
pub(crate) fn add_scene_inner(app: &SharedApp, text: &str) -> Result<AppState, String> {
    let mut scene = parse_scene(text)?;
    // Whoever made it had their own settings: runs borrow those.
    scene.imported = true;
    mutate(app, |a| {
        let theirs = scene.name.trim().to_string();
        // The same file twice is one scene.
        if let Some((_, mine)) = a.scenes.iter().find(|(_, mine)| same_scene(mine, &scene)) {
            let text = format!("You already have \"{}\".", mine.name);
            a.notify(text, MessageKind::Info);
            return;
        }
        // Never over one already here: scenes name
        // themselves, so two people's can easily be called the same.
        let Some(name) = unused_name(a, &theirs) else {
            a.notify(
                format!("There are too many scenes called \"{theirs}\" already."),
                MessageKind::Error,
            );
            return;
        };
        scene.name.clone_from(&name);
        if let Err(e) = scene.save(&a.config.scenes_dir_abs()) {
            a.notify(
                format!("Couldn't import the scene: {e:#}"),
                MessageKind::Error,
            );
            return;
        }
        // Selection-preserving refresh: the imported scene sorts to the
        // top (newest first), so a plain refresh would shift every
        // existing index down and leave `selected_scene` on a different
        // scene.
        a.refresh_scenes_preserving_selection();
        a.notify(
            if name == theirs {
                format!("\"{name}\" is in your scenes.")
            } else {
                format!("You already have a scene called \"{theirs}\", so this one is \"{name}\".")
            },
            MessageKind::Info,
        );
    })
}

#[tauri::command(async)]
pub fn add_scene(app: State<'_, SharedApp>, text: String) -> Result<AppState, String> {
    add_scene_inner(&app, &text)
}

/// Runs one once without adding it.
#[tauri::command(async)]
pub fn try_scene(app: State<'_, SharedApp>, text: String) -> Result<AppState, String> {
    let scene = parse_scene(&text)?;
    try_scene_inner(&app, scene)
}

/// Files that were double-clicked, once each.
#[tauri::command]
pub fn take_opened_scenes() -> Result<Vec<OpenedScene>, String> {
    Ok(crate::scene_files::take())
}

/// Asks for scene files, as many as you like. None when nothing was picked.
#[tauri::command]
pub async fn pick_scene_files(app: AppHandle) -> Result<Vec<OpenedScene>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .set_title("Add scenes from files")
        .add_filter("Scenes", &[crate::scene_files::ENDING, "json"])
        .pick_files(move |paths| {
            let _ = tx.send(paths.unwrap_or_default());
        });
    let picked = tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    picked
        .into_iter()
        .filter_map(|p| p.into_path().ok())
        .map(|path| crate::scene_files::read(&path).map_err(|e| format!("{e:#}")))
        .collect()
}

/// Copies a scene as a file, to be pasted into a chat or a folder.
pub(crate) fn copy_scene_file_inner(app: &SharedApp, name: &str) -> Result<(), String> {
    let (_, text) = scene_text(app, name)?;
    let path = crate::scene_files::write_copy(name, &text).map_err(|e| format!("{e:#}"))?;
    crate::scene_files::copy_file(&path).map_err(|e| format!("Couldn't copy the scene: {e:#}"))
}

#[tauri::command(async)]
pub fn copy_scene_file(app: State<'_, SharedApp>, name: String) -> Result<(), String> {
    copy_scene_file_inner(&app, &name)
}

/// The act half of `export_scene_dialog` (resolve + act + notify), split out
/// so the export path is testable without a Tauri runtime — the mirror of
/// [`add_scene_inner`]. Resolves the scene by its stable name identity
/// (same reasoning as `drive_scene_inner`/`fly_scene_inner`: the list may
/// have re-sorted since the frontend's snapshot), then writes the scene's
/// `Macro` — the SAME struct `Macro::save` serializes, full macro/waypoint/
/// camera-waypoint data included, not just metadata — to the caller-picked
/// path in exactly the format `add_scene_inner` reads back (round-tripped
/// in `scene_export_import_round_trip_is_equivalent` below).
pub(crate) fn export_scene_inner(
    app: &SharedApp,
    scene_name: &str,
    path: &std::path::Path,
) -> Result<AppState, String> {
    mutate(app, |a| {
        let Some(scene) = a
            .scenes
            .iter()
            .find(|(_, m)| m.name == scene_name)
            .map(|(_, m)| m.clone())
        else {
            a.notify(
                format!("Scene \"{scene_name}\" is no longer in your scenes folder."),
                MessageKind::Warn,
            );
            return;
        };
        let text = match serde_json::to_string_pretty(&scene) {
            Ok(text) => text,
            Err(e) => {
                a.notify(
                    format!("Couldn't export the scene: {e}"),
                    MessageKind::Error,
                );
                return;
            }
        };
        if let Err(e) = crate::store_util::write_atomic(path, text.as_bytes()) {
            a.notify(
                format!("Couldn't export the scene: {e:#}"),
                MessageKind::Error,
            );
            return;
        }
        a.notify(
            format!("\"{scene_name}\" is saved as a file."),
            MessageKind::Info,
        );
    })
}

/// "Save it somewhere…": picks a save-file path (pre-filled with the scene's
/// own name), then writes the scene there via [`export_scene_inner`].
#[tauri::command]
pub async fn export_scene_dialog(app: AppHandle, scene_name: String) -> Result<AppState, String> {
    let state = app.state::<SharedApp>().inner().clone();
    let default_name = crate::scene_files::file_name(&scene_name);
    let picked = crate::commands::pick_save_file_named_inner(app, default_name).await?;
    let Some(file) = picked else {
        let guard = crate::commands::lock_app(&state);
        return Ok(snapshot(&guard));
    };
    export_scene_inner(&state, &scene_name, std::path::Path::new(&file))
}
