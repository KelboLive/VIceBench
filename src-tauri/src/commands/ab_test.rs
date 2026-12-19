use super::*;

use tauri::State;

use crate::{
    ab_test::{AbArm, AbAxis, AbTest, AbVerdict, ActiveAb},
    app::MessageKind,
};

/// Creates a session: pins the selected scene (name + content hash +
/// starting checkpoint) and the current settings/hardware/driver, labels
/// the arms, and remembers how many runs per arm the person intends to
/// take. Pinning by hash — not just name — means a re-recorded scene with
/// the same name doesn't silently count toward the verdict.
pub(crate) fn create_ab_test_inner(
    app: &SharedApp,
    scene_index: usize,
    axis: AbAxis,
    arms: Vec<AbArmInput>,
    control_arm_id: String,
    repetitions: u32,
    target_setting: Option<String>,
) -> Result<AppState, String> {
    let mut guard = crate::commands::lock_app(app);

    let Some((_, scene)) = guard.scenes.get(scene_index) else {
        return Err(
            "Pick a scene to pin first — the session replays exactly this recording.".to_string(),
        );
    };
    if arms.is_empty() {
        return Err("An A/B session needs at least one option.".to_string());
    }
    let control = control_arm_id.trim().to_string();
    let mut seen = std::collections::BTreeSet::new();
    for arm in &arms {
        let id = arm.arm_id.trim();
        if id.is_empty() {
            return Err("Every option needs an id.".to_string());
        }
        // Same id rules as runs: the store's path chokepoint rejects whatever
        // this accepts, so validate here to fail with a useful message.
        crate::run_record::validate_run_id(id).map_err(|e| format!("Option id \"{id}\": {e}"))?;
        if !seen.insert(id.to_string()) {
            return Err(format!("Option id \"{id}\" is used twice."));
        }
    }
    if !arms.iter().any(|a| a.arm_id.trim() == control) {
        return Err("The baseline must be one of the options.".to_string());
    }

    let test = AbTest {
        id: crate::ab_test::make_ab_id(&scene.name),
        axis,
        scene_name: scene.name.clone(),
        scene_macro_hash: scene.content_hash(),
        scene_starting_checkpoint: scene.starting_checkpoint.clone(),
        settings_snapshot: guard.settings_values.clone(),
        hardware: guard.hardware.clone(),
        driver_version: (!guard.driver_label.trim().is_empty())
            .then(|| guard.driver_label.trim().to_string()),
        arms: arms
            .iter()
            .map(|a| AbArm {
                arm_id: a.arm_id.trim().to_string(),
                label: {
                    let label = a.label.trim();
                    if label.is_empty() {
                        a.arm_id.trim().to_string()
                    } else {
                        label.to_string()
                    }
                },
            })
            .collect(),
        control_arm_id: control,
        repetitions: repetitions.clamp(1, 20),
        created_at: chrono::Local::now().to_rfc3339(),
        // Only the Settings axis has a target setting; anything else gets None.
        target_setting: match axis {
            AbAxis::Settings => target_setting
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            _ => None,
        },
    };

    match guard.ab_store.save(&test) {
        Ok(_) => {
            guard.refresh_ab_tests();
            guard.notify(
                format!("A/B session created — pinned to \"{}\". Runs from now on are tagged with the baseline.", test.scene_name),
                MessageKind::Info,
            );
            // Tag the next runs with the control arm, so the first repetition
            // is one click away on the Dashboard.
            guard.active_ab = Some(ActiveAb {
                test_id: test.id.clone(),
                arm_id: test.control_arm_id.clone(),
            });
        }
        // A failed save must reject the invoke, not return Ok: the frontend's
        // `.then` would otherwise treat it as success and reset the create
        // form, dropping the user's input they'd want to fix and resubmit.
        // `run` surfaces this Err as a toast (like `save_app_config`'s refused
        // path), so no notify here — the error path never reaches the state.
        Err(e) => return Err(format!("Couldn't save the A/B session: {e:#}")),
    }
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn create_ab_test(
    app: State<'_, SharedApp>,
    scene_index: usize,
    axis: AbAxis,
    arms: Vec<AbArmInput>,
    control_arm_id: String,
    repetitions: u32,
    target_setting: Option<String>,
) -> Result<AppState, String> {
    create_ab_test_inner(
        &app,
        scene_index,
        axis,
        arms,
        control_arm_id,
        repetitions,
        target_setting,
    )
}

pub(crate) fn delete_ab_test_inner(app: &SharedApp, id: String) -> Result<AppState, String> {
    mutate(app, |a| {
        match a.ab_store.delete(&id) {
            Ok(()) => {
                a.refresh_ab_tests();
                // Runs tagged with this session keep their (now dangling) tag —
                // the verdict simply can't be computed for a deleted session.
                if a.active_ab.as_ref().is_some_and(|ab| ab.test_id == id) {
                    a.active_ab = None;
                }
                a.notify(format!("Deleted A/B session {id}."), MessageKind::Info);
            }
            Err(e) => a.notify(
                format!("Couldn't delete the A/B session: {e:#}"),
                MessageKind::Error,
            ),
        }
    })
}

#[tauri::command]
pub fn delete_ab_test(app: State<'_, SharedApp>, id: String) -> Result<AppState, String> {
    delete_ab_test_inner(&app, id)
}

/// Tags runs started from now on with this session + arm. Persists across
/// runs until cleared or the session is deleted — repetitions of the same
/// arm accumulate without re-picking.
pub(crate) fn set_active_ab_inner(
    app: &SharedApp,
    test_id: String,
    arm_id: String,
) -> Result<AppState, String> {
    mutate(app, |a| {
        let test = match a.ab_store.load_result(&test_id) {
            Ok(Some(test)) => test,
            Ok(None) => {
                a.notify(
                    format!("A/B session {test_id} doesn't exist."),
                    MessageKind::Error,
                );
                return;
            }
            Err(e) => {
                // Corrupt, not missing — say so instead of claiming it's gone.
                a.notify(e, MessageKind::Error);
                return;
            }
        };
        if !test.arms.iter().any(|arm| arm.arm_id == arm_id) {
            a.notify(
                format!("Option \"{arm_id}\" isn't part of that session."),
                MessageKind::Error,
            );
            return;
        }
        a.active_ab = Some(ActiveAb { test_id, arm_id });
        a.notify(
            "Runs from now on are tagged with this A/B session.",
            MessageKind::Info,
        );
    })
}

#[tauri::command]
pub fn set_active_ab(
    app: State<'_, SharedApp>,
    test_id: String,
    arm_id: String,
) -> Result<AppState, String> {
    set_active_ab_inner(&app, test_id, arm_id)
}

pub(crate) fn clear_active_ab_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        a.active_ab = None;
        a.notify(
            "A/B tag cleared — runs won't be attributed.",
            MessageKind::Info,
        );
    })
}

#[tauri::command]
pub fn clear_active_ab(app: State<'_, SharedApp>) -> Result<AppState, String> {
    clear_active_ab_inner(&app)
}

/// The verdict for one session, computed from the runs tagged with it.
/// On demand (like [`get_run_detail`]) — not part of every snapshot.
pub(crate) fn ab_verdict_inner(app: &SharedApp, test_id: String) -> Result<AbVerdict, String> {
    let guard = crate::commands::lock_app(app);
    let test = match guard.ab_store.load_result(&test_id) {
        Ok(Some(test)) => test,
        Ok(None) => return Err(format!("A/B session {test_id} doesn't exist.")),
        Err(e) => return Err(e),
    };
    Ok(crate::ab_test::compute_verdict(&test, &guard.history))
}

/// Queues the active A/B session's pinned scene N times back to back — the
/// "Run N×" button on the A/B tab. The arm comes from `active_ab` (each run
/// is tagged at start), so no per-entry arm state is needed; the suite just
/// replays the pinned scene `repetitions` times. Between runs the suite's
/// checkpoint gate applies as usual (and with auto-confirm on, it converges
/// onto the settle auto-start). On completion the session's verdict is
/// computed and notified instead of the reference-suite line.
///
/// Gated at QUEUE time like `queue_reference_suite_inner`: a suite queued
/// mid-run or mid-preview would have its first scene start on top of
/// whatever is already injecting input. Check-then-queue under the same lock
/// hold, so a concurrent Start can't slip a benchmark in between.
pub(crate) fn run_ab_session_inner(app: &SharedApp) -> Result<AppState, String> {
    let mut guard = crate::commands::lock_app(app);
    if guard.active_run.is_some() || guard.input.is_playing() {
        return Err("A benchmark or replay is already running — let it finish first.".to_string());
    }
    if guard.checkpoint_apply_in_flight || guard.pending_checkpoint_apply.is_some() {
        return Err(
            "A checkpoint scene is still being set up - give it a moment, then try again."
                .to_string(),
        );
    }
    let Some(ab) = guard.active_ab.clone() else {
        return Err(
            "Pick an option first (A/B tab) — the runs are tagged with the arm you select."
                .to_string(),
        );
    };
    let test = match guard.ab_store.load_result(&ab.test_id) {
        Ok(Some(test)) => test,
        Ok(None) => {
            return Err(format!("A/B session {} doesn't exist.", ab.test_id));
        }
        Err(e) => return Err(e),
    };
    if guard.suite_active {
        return Err("A suite is already running — let it finish or cancel it first.".to_string());
    }
    // Re-check the suite gate under the queueing hold — same discipline as
    // `queue_reference_suite_inner`'s phase 3 (no unlocked window here, but
    // the check belongs next to the mutation).
    guard.queue_ab_suite(&test);
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn run_ab_session(app: State<'_, SharedApp>) -> Result<AppState, String> {
    run_ab_session_inner(&app)
}

#[tauri::command]
pub fn ab_verdict(app: State<'_, SharedApp>, test_id: String) -> Result<AbVerdict, String> {
    ab_verdict_inner(&app, test_id)
}
