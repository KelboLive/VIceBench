use super::*;

use tauri::{AppHandle, Manager, State};

use crate::{
    app::MessageKind,
    checkpoint::{CheckpointApply, apply_checkpoint},
};

// ── Dashboard: benchmark control ────────────────────────────────────────

/// The Start button: a scene with no starting checkpoint starts right
/// away; one that declares a checkpoint arms the "in position?" gate
/// instead (auto-applying its captured state first, if possible).
pub(crate) fn request_start_benchmark_inner(app: &SharedApp) -> Result<AppState, String> {
    // Phase 1 (locked): the re-entry guard, then decide how this start proceeds.
    // A benchmark or replay already injecting input would be doubled by a second
    // player thread, corrupting the run — so refuse. (The reference suite starts
    // its next scene by calling `App::start_benchmark` directly, so it isn't
    // subject to this gate.) A non-checkpointed scene starts right away; a
    // checkpointed one arms the gate and, if there's a captured state, hands back
    // the plugin I/O to run outside the lock.
    enum Plan {
        Busy,
        Begin,
        // Boxed: CheckpointApply carries a whole scene state, and the other
        // variants are trivial; this enum is short-lived control flow, so
        // boxing keeps it small at no real cost.
        Checkpoint(Option<Box<CheckpointApply>>),
    }
    let plan = {
        let mut guard = crate::commands::lock_app(app);
        if guard.active_run.is_some() || guard.input.is_playing() {
            guard.notify(
                "A benchmark or replay is already running — let it finish first.",
                MessageKind::Warn,
            );
            Plan::Busy
        } else if guard.plugin_install_in_flight {
            // A companion-plugin install is still writing its `.asi` files and
            // config off the lock; starting now would let the config fill-in
            // land mid-run and the run be scored against a half-installed layer.
            guard.notify(
                "A plugin install is in progress — wait for it to finish before starting.",
                MessageKind::Warn,
            );
            Plan::Busy
        } else if guard.checkpoint_apply_in_flight || guard.pending_checkpoint_apply.is_some() {
            // A previous checkpoint's teleport is still running unlocked.
            // Preparing a second apply would let both plugin sequences
            // interleave, and a stale finish could clear the marker while the
            // newer teleport is still landing.
            guard.notify(
                "Still setting up the scene — give it a moment, then confirm.",
                MessageKind::Warn,
            );
            Plan::Busy
        } else {
            let checkpoint = guard
                .selected_scene
                .and_then(|i| guard.scenes.get(i))
                .map(|(_, m)| m.starting_checkpoint.clone())
                .unwrap_or_default();
            if checkpoint.trim().is_empty() {
                guard.start_benchmark();
                Plan::Begin
            } else {
                let apply = guard.checkpoint_prepare();
                // Mark the upcoming unlocked teleport as in-flight so a Confirm
                // landing during the round-trip is refused instead of starting a
                // benchmark the teleport would then corrupt mid-run.
                if let Some(apply) = &apply {
                    guard.mark_checkpoint_apply_in_flight(apply.epoch);
                }
                Plan::Checkpoint(apply.map(Box::new))
            }
        }
    };
    match plan {
        // Phase 2 (UNLOCKED): the blocking plugin round-trip — telemetry keeps
        // streaming and other commands stay responsive while the game is set up.
        Plan::Checkpoint(Some(apply)) => {
            let result = apply_checkpoint(&apply);
            // Phase 3 (locked): record the outcome for the confirm row, but
            // only if this attempt's epoch is still the current one (a Cancel
            // or a newer Start during the unlocked round-trip moved it past).
            mutate(app, |a| a.checkpoint_finish(apply.epoch, result))
        }
        // Nothing further to do; phase 1 already released the lock.
        Plan::Busy | Plan::Begin | Plan::Checkpoint(None) => snapshot_only(app),
    }
}

#[tauri::command]
pub fn request_start_benchmark(app: State<'_, SharedApp>) -> Result<AppState, String> {
    request_start_benchmark_inner(&app)
}

pub(crate) fn confirm_checkpoint_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        // Same re-entry guard as `request_start_benchmark` — this is the
        // "Yes, Start" half of a checkpointed Start (manual or mid-suite). By
        // the time a person clicks it, the previous scene's player thread has
        // exited, so the suite's checkpointed path still passes the gate.
        if a.active_run.is_some() || a.input.is_playing() {
            a.notify(
                "A benchmark or replay is already running — let it finish first.",
                MessageKind::Warn,
            );
            return;
        }
        // Only meaningful while the "in position?" gate is actually armed — a
        // stale or double click must not start a benchmark on its own.
        if !a.checkpoint_confirm_pending {
            return;
        }
        // The scene's captured state may still be teleporting in (the unlocked
        // plugin round-trip). Starting now would let that teleport land mid-run
        // and corrupt the recording — wait for it to finish first.
        if a.checkpoint_apply_in_flight {
            a.notify(
                "Still setting up the scene — give it a moment, then confirm.",
                MessageKind::Warn,
            );
            return;
        }
        // Same in-flight guard as `request_start_benchmark`: a plugin install
        // is still writing off the lock, so Confirm must not start a run yet.
        if a.plugin_install_in_flight {
            a.notify(
                "A plugin install is in progress — wait for it to finish before starting.",
                MessageKind::Warn,
            );
            return;
        }
        // The manual-confirm half of the location-promotion rule — this is
        // the ONE path that counts as "a human looked at the screen and
        // confirmed it" (see `crate::location_confirmations`'s module docs);
        // `settle_complete_start`, the auto-confirm path, never calls this.
        a.promote_selected_scene_location();
        a.checkpoint_confirm_pending = false;
        // A stray confirm during a settle window starts now; drop the deadline
        // so the telemetry thread's auto-start doesn't fire a second time.
        a.checkpoint_settle_until = None;
        a.start_benchmark();
        a.fail_suite_if_start_failed();
    })
}

#[tauri::command]
pub fn confirm_checkpoint(app: State<'_, SharedApp>) -> Result<AppState, String> {
    confirm_checkpoint_inner(&app)
}

pub(crate) fn cancel_checkpoint_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        // Bump the checkpoint epoch so any in-flight attempt's `checkpoint_finish`
        // (which runs after the unlocked plugin round-trip) sees its stamp as
        // stale and drops the result instead of recording one for a checkpoint
        // the user just backed out of.
        a.checkpoint_gen += 1;
        // A cancel landing between prepare and apply must not leave a stale
        // plan that the telemetry thread still applies — drop it either way.
        // Dropping an actual stash also retires its in-flight marker: that
        // plan's round-trip will never happen, so nothing will clear the flag
        // later (a stuck marker would refuse every future Confirm). When the
        // telemetry thread already took the plan, the marker stays until its
        // `checkpoint_finish` clears it.
        if a.pending_checkpoint_apply.take().is_some() {
            a.checkpoint_apply_in_flight = false;
            a.checkpoint_apply_epoch = None;
        }
        // Backing out also cancels any settle window a verified apply armed.
        a.checkpoint_settle_until = None;
        if a.suite_active {
            a.cancel_suite();
        } else {
            a.checkpoint_confirm_pending = false;
        }
    })
}

#[tauri::command]
pub fn cancel_checkpoint(app: State<'_, SharedApp>) -> Result<AppState, String> {
    cancel_checkpoint_inner(&app)
}

pub(crate) fn stop_benchmark_inner(app: &SharedApp) -> Result<AppState, String> {
    // Phase 1 (locked): take the finished run and snapshot what the save needs.
    let pending = {
        let mut guard = crate::commands::lock_app(app);
        guard.stop_benchmark(true)
    };
    // Phase 2 (UNLOCKED): the blocking save — the git/exe-hash probe, the
    // config reads, and the file writes. Telemetry keeps streaming and every
    // other command stays responsive while a ~100 MB executable is hashed.
    // Phase 2b (UNLOCKED): the History rescan the publish needs — O(every
    // saved run) and growing unboundedly, so it must not run under the lock
    // (same split as `delete_run_inner`). Only when the save succeeded; the
    // publish ignores it otherwise.
    // Phase 3 (locked): publish the outcome (toast, last-finished-run, History,
    // suite advance) — same three-phase split as `request_start_benchmark`.
    match pending {
        None => snapshot_only(app),
        Some(pending) => {
            let store = pending.store();
            let (record, result) = pending.save();
            let history = if result.is_ok() {
                Some(store.list_with_failures())
            } else {
                None
            };
            mutate(app, move |a| a.publish_run_save(record, result, history))
        }
    }
}

#[tauri::command]
pub fn stop_benchmark(app: State<'_, SharedApp>) -> Result<AppState, String> {
    stop_benchmark_inner(&app)
}

pub(crate) fn queue_reference_suite_inner(app: &SharedApp) -> Result<AppState, String> {
    // Gate at QUEUE time, like the H2 fixes: a suite queued mid-run or
    // mid-preview would have its first scene start on top of whatever is
    // already injecting input (the advance path bypasses the Start gate).
    // Between scenes `active_run` is None and `is_playing()` is false, so
    // the suite still advances normally.
    //
    // The busy check and the queueing happen under the SAME lock hold: the
    // check in a separate acquisition and the queueing in another would let a
    // concurrent Start slip a benchmark in between, and the suite's first
    // scene would then start on top of it. The auto-install below releases
    // the lock for its file I/O, so phase 3 re-checks both gates under the
    // queueing hold — the check-and-queue invariant still holds.
    //
    // Phase 1 (locked): busy gate + checkpoint gate + missing-scene check.
    let missing = {
        let guard = crate::commands::lock_app(app);
        if guard.active_run.is_some() || guard.input.is_playing() {
            return Err(
                "A benchmark or replay is already running — let it finish first.".to_string(),
            );
        }
        if guard.checkpoint_apply_in_flight || guard.pending_checkpoint_apply.is_some() {
            return Err(
                "A checkpoint scene is still being set up — give it a moment, then try the suite again."
                    .to_string(),
            );
        }
        crate::scene_templates::SCENE_TEMPLATES
            .iter()
            .any(|tpl| !guard.scenes.iter().any(|(_, m)| m.name == tpl.name))
    };

    // Phase 2 (UNLOCKED): when a template scene is missing, try installing the
    // bundled reference pack first — the file copy runs OFF the lock (same
    // discipline as the plugin installs). A missing/empty pack is `Ok((0, _))`,
    // not an error, so the suite degrades to the "Record them" path instead of
    // failing; an install error is reported through the summary notify below.
    let installed = if missing {
        let (pack_dir, scenes_dir) = {
            let guard = crate::commands::lock_app(app);
            (guard.reference_pack_dir(), guard.config.scenes_dir_abs())
        };
        Some(crate::scene_templates::install_reference_pack(
            &pack_dir,
            &scenes_dir,
        ))
    } else {
        None
    };

    // Phase 3 (locked): re-check both gates — the unlocked window may have let
    // a benchmark start — refresh the scene list if the pack wrote files, then
    // queue. `App::queue_reference_suite` re-checks suite membership (scenes
    // flagged `reference` or matching a template name exactly) and notifies the
    // refusal warn if no reference scene is recorded, so the auto-install never
    // queues a suite it can't actually run.
    let mut guard = crate::commands::lock_app(app);
    if guard.active_run.is_some() || guard.input.is_playing() {
        return Err("A benchmark or replay is already running — let it finish first.".to_string());
    }
    if guard.checkpoint_apply_in_flight || guard.pending_checkpoint_apply.is_some() {
        return Err(
            "A checkpoint scene is still being set up — give it a moment, then try the suite again."
                .to_string(),
        );
    }
    if let Some(result) = installed {
        match result {
            Ok((0, _)) => {} // empty/absent pack — nothing to refresh or report
            Ok((count, skipped)) => {
                // Selection-preserving refresh: freshly installed reference
                // scenes sort to the top (newest first), so a plain refresh
                // would shift every existing index down and leave
                // `selected_scene` on a different scene.
                guard.refresh_scenes_preserving_selection();
                let msg = if skipped.is_empty() {
                    format!("Installed {count} reference scene(s) for the suite.")
                } else {
                    format!(
                        "Installed {count} reference scene(s) for the suite; kept your own version of: {}.",
                        skipped.join(", ")
                    )
                };
                guard.notify(msg, MessageKind::Info);
            }
            Err(e) => guard.notify(
                format!("Couldn't install the reference scene pack: {e:#}"),
                MessageKind::Error,
            ),
        }
    }
    guard.queue_reference_suite();
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn queue_reference_suite(app: State<'_, SharedApp>) -> Result<AppState, String> {
    queue_reference_suite_inner(&app)
}

/// Queues a run matrix — one scene replayed across a set of weather
/// conditions and repetitions (VIrage-style passes) — as one tracked suite.
/// Each pass applies its weather (frozen) through the checkpoint path before
/// it starts, so one click yields a full benchmark matrix of varied
/// conditions, recorded in History under the scene's name.
///
/// Gated at QUEUE time like `queue_reference_suite_inner`: a matrix queued
/// mid-run or mid-preview would have its first pass start on top of whatever
/// is already injecting input. Unlike the reference suite there is no file
/// copy here (the matrix only queues in-memory entries), so the busy check
/// and the queueing share a single lock hold and no re-check phase is needed.
///
/// The matrix needs the companion plugin folder AND a captured scene state to
/// apply each pass's weather — the checkpoint path teleports to the captured
/// position, and `set_weather` rides along with it. Without either the passes
/// would run unvaried and mislabel the run, so both are refused HERE rather
/// than skipped per-pass at advance time (the advance path still skips a
/// pass whose scene was deleted mid-suite).
pub(crate) fn queue_matrix_suite_inner(
    app: &SharedApp,
    scene_name: String,
    weathers: Vec<String>,
    repetitions: usize,
) -> Result<AppState, String> {
    let mut guard = crate::commands::lock_app(app);
    if guard.active_run.is_some() || guard.input.is_playing() {
        return Err("A benchmark or replay is already running — let it finish first.".to_string());
    }
    if guard.checkpoint_apply_in_flight || guard.pending_checkpoint_apply.is_some() {
        return Err(
            "A checkpoint scene is still being set up — give it a moment, then try the matrix again."
                .to_string(),
        );
    }
    if guard.suite_active {
        return Err(
            "A suite is already running — cancel it first, or wait for it to finish.".to_string(),
        );
    }
    if guard.config.vicehook_plugin_dir.is_none() {
        return Err(
            "A run matrix needs the companion plugin folder configured — set it in Settings first."
                .to_string(),
        );
    }
    let scene_found = guard.scenes.iter().any(|(_, m)| m.name == scene_name);
    if !scene_found {
        return Err(format!(
            "Scene \"{scene_name}\" not found — record it first."
        ));
    }
    let has_state = guard
        .scenes
        .iter()
        .find(|(_, m)| m.name == scene_name)
        .is_some_and(|(_, m)| m.scene_state.is_some());
    if !has_state {
        return Err(format!(
            "Scene \"{scene_name}\" has no captured scene state — re-record it with a starting checkpoint so each matrix pass can set its weather."
        ));
    }
    let entries = crate::run_matrix::generate_matrix(&scene_name, &weathers, repetitions);
    if entries.is_empty() {
        return Err(
            "A run matrix needs at least one weather condition and one repetition.".to_string(),
        );
    }
    guard.queue_matrix_suite(entries);
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn queue_matrix_suite(
    app: State<'_, SharedApp>,
    scene_name: String,
    weathers: Vec<String>,
    repetitions: usize,
) -> Result<AppState, String> {
    queue_matrix_suite_inner(&app, scene_name, weathers, repetitions)
}

/// Queues a user-built run queue — an ordered list of (scene, repetition
/// count) pairs picked in the queue-builder UI — as one tracked suite, so a
/// hand-picked overnight regression sweep across several scenes is a single
/// click instead of one manual Start/wait/Start cycle per scene. Runs
/// strictly sequentially, in the order given, each scene repeated its own
/// count of times before the next scene starts.
///
/// Gated at QUEUE time like `queue_matrix_suite_inner`: a queue started
/// mid-run or mid-preview would have its first entry start on top of
/// whatever is already injecting input. `scene_names` and `repetitions` are
/// parallel arrays (one repetition count per scene) rather than a struct —
/// matching every other command's param shape so the frontend generator
/// doesn't need a new case.
pub(crate) fn queue_custom_suite_inner(
    app: &SharedApp,
    scene_names: Vec<String>,
    repetitions: Vec<usize>,
) -> Result<AppState, String> {
    let mut guard = crate::commands::lock_app(app);
    if guard.active_run.is_some() || guard.input.is_playing() {
        return Err("A benchmark or replay is already running — let it finish first.".to_string());
    }
    if guard.checkpoint_apply_in_flight || guard.pending_checkpoint_apply.is_some() {
        return Err(
            "A checkpoint scene is still being set up — give it a moment, then try the queue again."
                .to_string(),
        );
    }
    if guard.suite_active {
        return Err(
            "A suite is already running — cancel it first, or wait for it to finish.".to_string(),
        );
    }
    if scene_names.len() != repetitions.len() {
        return Err("Each queued scene needs exactly one repetition count.".to_string());
    }
    if scene_names.is_empty() {
        return Err("The run queue is empty — add at least one scene first.".to_string());
    }
    for (name, reps) in scene_names.iter().zip(repetitions.iter()) {
        if !guard.scenes.iter().any(|(_, m)| &m.name == name) {
            return Err(format!("Scene \"{name}\" not found — record it first."));
        }
        if *reps == 0 {
            return Err(format!(
                "Scene \"{name}\" needs at least 1 repetition in the queue."
            ));
        }
    }
    let entries: Vec<(String, usize)> = scene_names.into_iter().zip(repetitions).collect();
    guard.queue_custom_suite(entries);
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn queue_custom_suite(
    app: State<'_, SharedApp>,
    scene_names: Vec<String>,
    repetitions: Vec<usize>,
) -> Result<AppState, String> {
    queue_custom_suite_inner(&app, scene_names, repetitions)
}

/// Queues a settings sweep — one scene replayed once per value of one
/// `Now`/`Reset` setting — as one tracked suite. Each pass applies its value
/// live (the same path the Game Settings UI uses for an immediate change)
/// before it starts, so one click yields a full before/after comparison
/// across the setting's range, recorded in History under the scene's name.
///
/// Gated at QUEUE time like `queue_matrix_suite_inner`: a sweep queued
/// mid-run or mid-preview would have its first pass start on top of whatever
/// is already injecting input. `Start`-only settings need a full relaunch to
/// take effect, which this suite doesn't do — refused here (not silently
/// skipped) so the UI never queues something that won't apply.
pub(crate) fn queue_settings_sweep_inner(
    app: &SharedApp,
    scene_name: String,
    setting_key: String,
    values: Vec<String>,
) -> Result<AppState, String> {
    let mut guard = crate::commands::lock_app(app);
    if guard.active_run.is_some() || guard.input.is_playing() {
        return Err("A benchmark or replay is already running — let it finish first.".to_string());
    }
    if guard.checkpoint_apply_in_flight || guard.pending_checkpoint_apply.is_some() {
        return Err(
            "A checkpoint scene is still being set up — give it a moment, then try the sweep again."
                .to_string(),
        );
    }
    if guard.suite_active {
        return Err(
            "A suite is already running — cancel it first, or wait for it to finish.".to_string(),
        );
    }
    let Some(runner) = guard.config.active_runner() else {
        return Err("Pick a runner in App settings before sweeping a setting.".to_string());
    };
    if !guard.scenes.iter().any(|(_, m)| m.name == scene_name) {
        return Err(format!(
            "Scene \"{scene_name}\" not found — record it first."
        ));
    }
    let settings = crate::settings_ini::ini_settings(runner);
    let Some(setting) = settings.iter().find(|s| s.key == setting_key) else {
        return Err(format!(
            "\"{setting_key}\" isn't a setting this layer ships."
        ));
    };
    if !matches!(
        setting.when,
        crate::settings_ini::When::Now | crate::settings_ini::When::Reset
    ) {
        return Err(format!(
            "\"{setting_key}\" needs a relaunch to take effect — pick a setting that applies live."
        ));
    }
    if values.is_empty() {
        return Err("A settings sweep needs at least one value to sweep across.".to_string());
    }
    for value in &values {
        if !setting.choices.iter().any(|c| &c.text == value) {
            return Err(format!("\"{value}\" isn't one of {setting_key}'s choices."));
        }
    }
    guard.queue_settings_sweep(scene_name, setting_key, values);
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn queue_settings_sweep(
    app: State<'_, SharedApp>,
    scene_name: String,
    setting_key: String,
    values: Vec<String>,
) -> Result<AppState, String> {
    queue_settings_sweep_inner(&app, scene_name, setting_key, values)
}

/// Queues a weather × settings matrix — the selected scene replayed under
/// every (weather, setting value) pair, `repetitions` times each — as one
/// tracked suite. Gated at QUEUE time on the union of what
/// `queue_matrix_suite_inner` (weather axis: plugin folder, captured scene
/// state) and `queue_settings_sweep_inner` (settings axis: a configured
/// runner, a `Now`/`Reset` setting, every value one of its choices) each
/// check on their own axis, since a pass needs both to apply.
pub(crate) fn queue_weather_settings_matrix_inner(
    app: &SharedApp,
    scene_name: String,
    setting_key: String,
    values: Vec<String>,
    weathers: Vec<String>,
    repetitions: usize,
) -> Result<AppState, String> {
    let mut guard = crate::commands::lock_app(app);
    if guard.active_run.is_some() || guard.input.is_playing() {
        return Err("A benchmark or replay is already running — let it finish first.".to_string());
    }
    if guard.checkpoint_apply_in_flight || guard.pending_checkpoint_apply.is_some() {
        return Err(
            "A checkpoint scene is still being set up — give it a moment, then try the matrix again."
                .to_string(),
        );
    }
    if guard.suite_active {
        return Err(
            "A suite is already running — cancel it first, or wait for it to finish.".to_string(),
        );
    }
    if guard.config.vicehook_plugin_dir.is_none() {
        return Err(
            "A weather matrix needs the companion plugin folder configured — set it in Settings first."
                .to_string(),
        );
    }
    let scene_found = guard.scenes.iter().any(|(_, m)| m.name == scene_name);
    if !scene_found {
        return Err(format!(
            "Scene \"{scene_name}\" not found — record it first."
        ));
    }
    let has_state = guard
        .scenes
        .iter()
        .find(|(_, m)| m.name == scene_name)
        .is_some_and(|(_, m)| m.scene_state.is_some());
    if !has_state {
        return Err(format!(
            "Scene \"{scene_name}\" has no captured scene state — re-record it with a starting checkpoint so each pass can set its weather."
        ));
    }
    let Some(runner) = guard.config.active_runner() else {
        return Err("Pick a runner in App settings before sweeping a setting.".to_string());
    };
    let settings = crate::settings_ini::ini_settings(runner);
    let Some(setting) = settings.iter().find(|s| s.key == setting_key) else {
        return Err(format!(
            "\"{setting_key}\" isn't a setting this layer ships."
        ));
    };
    if !matches!(
        setting.when,
        crate::settings_ini::When::Now | crate::settings_ini::When::Reset
    ) {
        return Err(format!(
            "\"{setting_key}\" needs a relaunch to take effect — pick a setting that applies live."
        ));
    }
    if values.is_empty() {
        return Err(
            "A weather × settings matrix needs at least one value to sweep across.".to_string(),
        );
    }
    for value in &values {
        if !setting.choices.iter().any(|c| &c.text == value) {
            return Err(format!("\"{value}\" isn't one of {setting_key}'s choices."));
        }
    }
    let entries = crate::run_matrix::generate_weather_settings_matrix(
        &scene_name,
        &weathers,
        &values,
        repetitions,
    );
    if entries.is_empty() {
        return Err(
            "A weather × settings matrix needs at least one weather condition, one value, and one repetition."
                .to_string(),
        );
    }
    guard.queue_weather_settings_matrix(entries, setting_key);
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn queue_weather_settings_matrix(
    app: State<'_, SharedApp>,
    scene_name: String,
    setting_key: String,
    values: Vec<String>,
    weathers: Vec<String>,
    repetitions: usize,
) -> Result<AppState, String> {
    queue_weather_settings_matrix_inner(
        &app,
        scene_name,
        setting_key,
        values,
        weathers,
        repetitions,
    )
}

pub(crate) fn cancel_suite_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        a.cancel_suite();
    })
}

#[tauri::command]
pub fn cancel_suite(app: State<'_, SharedApp>) -> Result<AppState, String> {
    cancel_suite_inner(&app)
}

/// Escape hatch for a manual (non-suite) scene-layer relaunch that hasn't
/// produced a run yet — the Dashboard's relaunch banner offers it while the
/// phase is a gap (`WaitGameClose` / `WaitAttach`). A suite-driven relaunch is
/// cancelled through `cancel_suite` instead (its row owns the Cancel button).
pub(crate) fn cancel_relaunch_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        a.cancel_relaunch();
    })
}

#[tauri::command]
pub fn cancel_relaunch(app: State<'_, SharedApp>) -> Result<AppState, String> {
    cancel_relaunch_inner(&app)
}

pub(crate) fn set_build_label_inner(app: &SharedApp, label: String) -> Result<AppState, String> {
    mutate(app, |a| {
        a.build_label = label;
    })
}

#[tauri::command]
pub fn set_build_label(app: State<'_, SharedApp>, label: String) -> Result<AppState, String> {
    set_build_label_inner(&app, label)
}

pub(crate) fn set_driver_label_inner(app: &SharedApp, label: String) -> Result<AppState, String> {
    mutate(app, |a| {
        a.driver_label = label;
        // From here on a hardware re-probe (adapter switch, App-settings
        // save) must leave this alone instead of overwriting it with its own
        // WMI lookup — see `driver_label_is_manual`'s doc.
        a.driver_label_is_manual = true;
    })
}

#[tauri::command]
pub fn set_driver_label(app: State<'_, SharedApp>, label: String) -> Result<AppState, String> {
    set_driver_label_inner(&app, label)
}

/// Sets the benchmark duration (seconds) the dashboard's Duration field
/// controls. The old UI mutated `config.benchmark_duration_s` in place via a
/// DragValue; this is the lightweight bridge for that — it only touches this
/// one field and persists it, unlike the full `save_app_config` sequence.
pub(crate) fn set_benchmark_duration_inner(
    app: &SharedApp,
    seconds: f64,
) -> Result<AppState, String> {
    // Phase 1 (locked): clamp and stage the new duration in memory, and clone
    // the config for the persist. The config save is real file I/O, so it runs
    // OFF the lock (phase 2) — same split as `save_app_config`.
    let value = if seconds.is_finite() {
        seconds.clamp(1.0, 86400.0)
    } else {
        120.0
    };
    let config = {
        let mut guard = crate::commands::lock_app(app);
        // Clamp both bounds and reject non-finite values — `seconds.max(1.0)`
        // alone lets infinity through, and a huge value would overflow
        // `Duration::from_secs_f64`.
        guard.config.benchmark_duration_s = value;
        guard.config.clone()
    };
    // Phase 2 (UNLOCKED): the blocking config save.
    if let Err(e) = config.save() {
        // Phase 3 (locked): surface the failure. The in-memory value stays
        // staged either way (same as the pre-split behavior).
        mutate(app, move |a| a.notify(e, MessageKind::Error))?;
    }
    snapshot_only(app)
}

#[tauri::command]
pub fn set_benchmark_duration(app: State<'_, SharedApp>, seconds: f64) -> Result<AppState, String> {
    set_benchmark_duration_inner(&app, seconds)
}

// ── History ─────────────────────────────────────────────────────────────

pub(crate) fn delete_run_inner(app: &SharedApp, id: String) -> Result<AppState, String> {
    // Phase 1 (locked): clone the store handle, then release. The delete's
    // remove_dir_all and the history rescan that follows are real file I/O, and
    // the rescan is O(every saved run) and grows unboundedly — holding the lock
    // across both freezes the telemetry pump and every other command (same
    // split as `get_run_detail`).
    let store = extract(app, |a| a.run_store.clone())?;
    // Phase 2 (UNLOCKED): delete the run folder, then rescan history.
    match store.delete(&id) {
        Ok(()) => {
            let (records, failed) = store.list_with_failures();
            // Phase 3 (locked): publish the fresh history and notify.
            mutate(app, move |a| {
                a.publish_history(records, failed);
                a.notify(format!("Deleted run {id}."), MessageKind::Info);
            })
        }
        Err(e) => mutate(app, move |a| {
            a.notify(
                format!("Couldn't delete the run: {e:#}"),
                MessageKind::Error,
            );
        }),
    }
}

#[tauri::command]
pub fn delete_run(app: State<'_, SharedApp>, id: String) -> Result<AppState, String> {
    delete_run_inner(&app, id)
}

pub(crate) fn get_run_detail_inner(app: &SharedApp, id: String) -> Result<RunDetail, String> {
    // Phase 1 (locked): find the record and clone the store handle (a
    // PathBuf), then release — parsing a long run's samples.csv under the
    // lock would freeze telemetry and every other command (B-3).
    let (record, store) = extract(app, |a| {
        (
            a.history.iter().find(|r| r.id == id).cloned(),
            a.run_store.clone(),
        )
    })?;
    let Some(record) = record else {
        return Err("That run is no longer in History.".to_string());
    };
    // Phase 2 (UNLOCKED): CSV parsing.
    let samples = store.load_samples(&id).map_err(|e| format!("{e:#}"))?;
    let hitches = store.load_hitches(&id).map_err(|e| format!("{e:#}"))?;
    // Per-pass measurement windows: segment the sample series by timestamp
    // and compute per-segment stats. Pure computation over already-loaded
    // data, so it stays in the unlocked phase.
    let segments = crate::run_record::compute_segments(&samples, &hitches);
    // Phase 5: read the collector metrics a probe wrote into the run's
    // `metrics/` directory, summarized per metric name. Best-effort: a missing
    // or unreadable dir yields no metrics (the probe never wrote anything).
    let (collector_files, metrics_skipped) = match store.metrics_dir(&id) {
        Ok(dir) => crate::collector::read_collector_dir(&dir),
        Err(_) => (Vec::new(), 0),
    };
    let metrics = collector_files
        .iter()
        .filter_map(crate::collector::summarize)
        .collect();
    Ok(RunDetail {
        record,
        samples,
        hitches,
        segments,
        metrics,
        metrics_skipped,
    })
}

#[tauri::command]
pub fn get_run_detail(app: State<'_, SharedApp>, id: String) -> Result<RunDetail, String> {
    get_run_detail_inner(&app, id)
}

/// The Repeatability panel's data: run-to-run variance for every scene run
/// two or more times, computed from the in-memory history (same source
/// `ab_verdict` reads) — no disk I/O needed.
pub(crate) fn repeatability_report_inner(
    app: &SharedApp,
) -> Result<crate::repeatability::RepeatabilityReport, String> {
    let guard = crate::commands::lock_app(app);
    Ok(crate::repeatability::assess_repeatability(&guard.history))
}

#[tauri::command]
pub fn repeatability_report(
    app: State<'_, SharedApp>,
) -> Result<crate::repeatability::RepeatabilityReport, String> {
    repeatability_report_inner(&app)
}

/// The collector staging metrics directory for the active run (Phase 5): the
/// path a third-party probe writes `metrics/*.jsonl` into while the run is in
/// flight, because the final run folder doesn't exist until save. `None` when
/// no run is active (or its staging dir couldn't be created). A probe polls
/// this to find where to write; the dir is merged into the run folder at save.
///
/// No in-app frontend caller by design — the consumer is the external metrics
/// probe that writes the side-channel files, not the UI.
#[tauri::command]
pub fn collector_staging_dir(app: State<'_, SharedApp>) -> Result<Option<String>, String> {
    let guard = crate::commands::lock_app(&app);
    Ok(guard
        .active_run
        .as_ref()
        .and_then(|run| run.collector_staging.as_ref())
        .map(|p| p.to_string_lossy().into_owned()))
}

// ── History dialogs (combined: pick + act + notify) ─────────────────────

#[tauri::command]
pub async fn import_run_dialog(app: AppHandle) -> Result<AppState, String> {
    let state = app.state::<SharedApp>().inner().clone();
    let picked = pick_folder_inner(app).await?;
    let Some(dir) = picked else {
        let guard = crate::commands::lock_app(&state);
        return Ok(snapshot(&guard));
    };
    // Phase 1 (locked): clone the store handle, then release — the import's
    // recursive read + CSV copies are real file I/O and must not freeze
    // telemetry and every other command (same split as `get_run_detail`).
    let store = {
        let guard = crate::commands::lock_app(&state);
        guard.run_store.clone()
    };
    // Phase 2 (UNLOCKED): the blocking import.
    let result = store.import(std::path::Path::new(&dir));
    // Phase 2b (UNLOCKED): the History rescan the publish needs — O(every
    // saved run) and growing unboundedly, so it must not run under the lock
    // (same split as `delete_run_inner`). Only when the import succeeded.
    let history = if result.is_ok() {
        Some(store.list_with_failures())
    } else {
        None
    };
    // Phase 3 (locked): apply the outcome.
    mutate(&state, move |a| match result {
        Ok(id) => {
            if let Some((records, failed)) = history {
                a.publish_history(records, failed);
            }
            a.notify(format!("Imported run {id}."), MessageKind::Info);
        }
        Err(e) => a.notify(
            format!("Couldn't import the run: {e:#}"),
            MessageKind::Error,
        ),
    })
}

#[tauri::command]
pub async fn import_runs_folder_dialog(app: AppHandle) -> Result<AppState, String> {
    let state = app.state::<SharedApp>().inner().clone();
    let picked = pick_folder_inner(app).await?;
    let Some(dir) = picked else {
        let guard = crate::commands::lock_app(&state);
        return Ok(snapshot(&guard));
    };
    // Phase 1 (locked): clone the store handle, then release — the batch
    // import's directory traversal + CSV copies are real file I/O and must
    // not freeze telemetry and every other command.
    let store = {
        let guard = crate::commands::lock_app(&state);
        guard.run_store.clone()
    };
    // Phase 2 (UNLOCKED): the blocking batch import.
    let result = store.import_many(std::path::Path::new(&dir));
    // Phase 2b (UNLOCKED): the History rescan the publish needs — O(every
    // saved run) and growing unboundedly, so it must not run under the lock
    // (same split as `delete_run_inner`). Only when the import succeeded.
    let history = if result.is_ok() {
        Some(store.list_with_failures())
    } else {
        None
    };
    // Phase 3 (locked): apply the outcome.
    mutate(&state, move |a| match result {
        Ok((count, skipped)) => {
            if let Some((records, failed)) = history {
                a.publish_history(records, failed);
            }
            if skipped.is_empty() {
                a.notify(format!("Imported {count} run(s)."), MessageKind::Info);
            } else {
                let names: Vec<String> = skipped.iter().map(|(name, _)| name.clone()).collect();
                a.notify(
                    format!("Imported {count} run(s); skipped: {}.", names.join(", ")),
                    MessageKind::Info,
                );
            }
        }
        Err(e) => a.notify(
            format!("Couldn't import the runs: {e:#}"),
            MessageKind::Error,
        ),
    })
}

#[tauri::command]
pub async fn export_all_csv_dialog(app: AppHandle) -> Result<AppState, String> {
    let state = app.state::<SharedApp>().inner().clone();
    let picked = pick_save_file_inner(app).await?;
    let Some(file) = picked else {
        let guard = crate::commands::lock_app(&state);
        return Ok(snapshot(&guard));
    };
    // Phase 1 (locked): clone the history handle (an Arc, so this is cheap)
    // and release — writing a CSV row per run under the lock would freeze
    // telemetry and every other command for however long History has grown
    // to, same reasoning as `get_run_detail_inner` (B-3).
    let history = extract(&state, |a| a.history.clone())?;
    // Phase 2 (UNLOCKED): the actual CSV write.
    let result = crate::run_record::RunStore::export_all_csv(&history, std::path::Path::new(&file));
    // Phase 3 (re-locked via `mutate`): just the notify.
    mutate(&state, |a| match &result {
        Ok(()) => a.notify(format!("Every run exported to {file}"), MessageKind::Info),
        Err(e) => a.notify(
            format!("Couldn't export the CSV: {e:#}"),
            MessageKind::Error,
        ),
    })
}
