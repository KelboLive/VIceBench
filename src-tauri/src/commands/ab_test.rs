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
    // Phase 1 (locked): validate the inputs and build the session from the
    // current state. The store save is real file I/O, so it runs OFF the lock
    // (phase 2) — a slow disk must not freeze telemetry and every other command.
    let (test, store) = {
        let mut guard = crate::commands::lock_app(app);
        guard.follow_settings_file(true);

        let Some((_, scene)) = guard.scenes.get(scene_index) else {
            return Err(
                "Pick a scene to pin first — the session replays exactly this recording."
                    .to_string(),
            );
        };
        if arms.is_empty() {
            return Err("A test needs at least one option.".to_string());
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
            crate::run_record::validate_run_id(id)
                .map_err(|e| format!("Option id \"{id}\": {e}"))?;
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
            scene_fingerprint: scene.scene_fingerprint(),
            scene_starting_checkpoint: scene.starting_checkpoint.clone(),
            settings_snapshot: guard.settings_values.clone(),
            hardware: guard.hardware.clone(),
            driver_version: (!guard.driver_label.trim().is_empty())
                .then(|| guard.driver_label.trim().to_string()),
            arms: arms
                .iter()
                .map(|a| AbArm {
                    arm_id: a.arm_id.trim().to_string(),
                    value: None,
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
            weather: None,
        };
        (test, guard.ab_store.clone())
    };

    // Phase 2 (UNLOCKED): the blocking store save.
    // A failed save must reject the invoke, not return Ok: the frontend's
    // `.then` would otherwise treat it as success and reset the create
    // form, dropping the user's input they'd want to fix and resubmit.
    // `run` surfaces this Err as a toast (like `save_app_config`'s refused
    // path), so no notify here — the error path never reaches the state.
    if let Err(e) = store.save(&test) {
        return Err(format!("Couldn't save the test: {e:#}"));
    }

    // Phase 3 (locked): refresh the cache, notify, and tag the next runs with
    // the control arm, so the first repetition is one click away on the
    // Dashboard.
    mutate(app, move |a| {
        a.refresh_ab_tests();
        a.notify(
            format!(
                "The test in \"{}\" is set up. Benchmarks from now on count for its first side.",
                test.scene_name
            ),
            MessageKind::Info,
        );
        a.active_ab = Some(ActiveAb {
            test_id: test.id.clone(),
            arm_id: test.control_arm_id.clone(),
        });
    })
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
    // Phase 1 (locked): clone the store handle, then release. The delete's
    // remove_dir_all is real file I/O (same split as `delete_run_inner`).
    let store = extract(app, |a| a.ab_store.clone())?;
    // Phase 2 (UNLOCKED): delete the session folder.
    match store.delete(&id) {
        Ok(()) => {
            // Phase 3 (locked): refresh the cache, drop a dangling tag, notify.
            mutate(app, move |a| {
                a.refresh_ab_tests();
                // Runs tagged with this session keep their (now dangling) tag —
                // the verdict simply can't be computed for a deleted session.
                if a.active_ab.as_ref().is_some_and(|ab| ab.test_id == id) {
                    a.active_ab = None;
                }
                a.notify("Test deleted.", MessageKind::Info);
            })
        }
        Err(e) => mutate(app, move |a| {
            a.notify(
                format!("Couldn't delete the test: {e:#}"),
                MessageKind::Error,
            );
        }),
    }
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
    // Phase 1 (locked): clone the store handle, then release — the session
    // load is a real file read (same split as `get_run_detail_inner`).
    let store = extract(app, |a| a.ab_store.clone())?;
    // Phase 2 (UNLOCKED): read the session from disk.
    let loaded = store.load_result(&test_id);
    // Phase 3 (locked): validate the arm and apply the tag.
    mutate(app, move |a| {
        let test = match loaded {
            Ok(Some(test)) => test,
            Ok(None) => {
                a.notify("That test doesn't exist anymore.", MessageKind::Error);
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
                format!("Option \"{arm_id}\" isn't part of that test."),
                MessageKind::Error,
            );
            return;
        }
        a.active_ab = Some(ActiveAb { test_id, arm_id });
        a.notify(
            "Benchmarks from now on count for this test.",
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
            "Benchmarks don't count for a test anymore.",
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
    // Phase 1 (locked): clone the store handle, then release — the session
    // load is a real file read; the verdict math itself is in-memory.
    let store = extract(app, |a| a.ab_store.clone())?;
    // Phase 2 (UNLOCKED): read the session from disk.
    let test = match store.load_result(&test_id) {
        Ok(Some(test)) => test,
        Ok(None) => return Err("That test doesn't exist anymore.".to_string()),
        Err(e) => return Err(e),
    };
    // Phase 3 (locked): compute against the current history.
    let guard = crate::commands::lock_app(app);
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
/// whatever is already injecting input. The session load runs off the lock,
/// but every gate is re-checked under the queueing hold (phase 3), so a
/// concurrent Start still can't slip a benchmark in between.
pub(crate) fn run_ab_session_inner(app: &SharedApp) -> Result<AppState, String> {
    // Phase 1 (locked): the busy/checkpoint gates and the active session id.
    // The session load is a real file read, so it runs OFF the lock (phase 2).
    let ab = {
        let guard = crate::commands::lock_app(app);
        if guard.active_run.is_some() || guard.input.is_playing() {
            return Err(
                "A benchmark or replay is already running — let it finish first.".to_string(),
            );
        }
        if guard.checkpoint_apply_in_flight || guard.pending_checkpoint_apply.is_some() {
            return Err(
                "A checkpoint scene is still being set up — give it a moment, then try again."
                    .to_string(),
            );
        }
        match guard.active_ab.clone() {
            Some(ab) => ab,
            None => {
                return Err("Pick a side first, under Tests.".to_string());
            }
        }
    };
    // Phase 2 (UNLOCKED): read the pinned session from disk.
    let store = extract(app, |a| a.ab_store.clone())?;
    let test = match store.load_result(&ab.test_id) {
        Ok(Some(test)) => test,
        Ok(None) => {
            return Err("That test doesn't exist anymore.".to_string());
        }
        Err(e) => return Err(e),
    };
    // Phase 3 (locked): re-check every gate next to the queueing mutation, so
    // a concurrent Start during the unlocked read can't slip a benchmark in
    // between — the pre-split code held the lock across the whole
    // check-then-queue, and this keeps that guarantee. The tag must still be
    // the session this loaded, or the suite would replay the old scene while
    // tagging runs with a different arm.
    let mut guard = crate::commands::lock_app(app);
    if guard.active_run.is_some() || guard.input.is_playing() {
        return Err("A benchmark or replay is already running — let it finish first.".to_string());
    }
    if guard.checkpoint_apply_in_flight || guard.pending_checkpoint_apply.is_some() {
        return Err(
            "A checkpoint scene is still being set up — give it a moment, then try again."
                .to_string(),
        );
    }
    if guard.suite_active {
        return Err("A suite is already running — let it finish or cancel it first.".to_string());
    }
    if !guard
        .active_ab
        .as_ref()
        .is_some_and(|cur| cur.test_id == ab.test_id && cur.arm_id == ab.arm_id)
    {
        return Err("Pick a side first, under Tests.".to_string());
    }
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

// ── Tests VIceBench does by itself ───────────────────────────────────────

/// Whether the game can be set up for `scene_name` the way a test needs: with
/// `setting` at one of its own `values`, and in other weather.
fn ensure_can_test(
    app: &App,
    scene_name: &str,
    setting: Option<(&str, &[String])>,
    weather: bool,
) -> Result<(), String> {
    super::runs::ensure_can_queue(app, "test")?;
    let Some((_, scene)) = app.scenes.iter().find(|(_, m)| m.name == scene_name) else {
        return Err(format!(
            "There's no scene called \"{scene_name}\" any more."
        ));
    };
    if weather {
        if app.config.vicehook_plugin_dir.is_none() {
            return Err(crate::plugin_install::needs_plugin(
                "Changing the weather",
                crate::plugin_install::VICEBENCH_PLUGIN,
            ));
        }
        if scene.scene_state.is_none() {
            return Err(format!(
                "\"{scene_name}\" was saved without where it starts, so its weather can't be changed. Pick another scene, or record it again."
            ));
        }
    }
    if let Some((key, values)) = setting {
        let Some(runner) = app.config.active_runner() else {
            return Err("Pick a layer in App settings before testing a setting.".to_string());
        };
        super::runs::ensure_scene_runs_on(app, scene_name, runner)?;
        let settings = crate::settings_ini::ini_settings(runner);
        let Some(known) = settings.iter().find(|s| s.key == key) else {
            return Err(format!(
                "{} has no setting \"{key}\".",
                runner.display_name()
            ));
        };
        for value in values {
            if !known.choices.iter().any(|c| &c.text == value) {
                return Err(format!(
                    "\"{value}\" isn't one of the values of {}.",
                    known.label
                ));
            }
        }
    }
    Ok(())
}

/// The weather's name, from the game's own id for it: `am_clear` is "Clear".
fn weather_name(id: &str) -> String {
    let words = id.trim_start_matches("am_").replace('_', " ");
    let mut letters = words.chars();
    letters.next().map_or(words.clone(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// Tests a setting (`values` of it), the weather, or a setting in each of
/// `weathers`, and does every run of it unattended. It's saved like a comparison
/// made by hand, so its result is worked out the same way, and it can be picked up
/// again when it was cut short.
pub(crate) fn start_test_inner(
    app: &SharedApp,
    scene_name: String,
    setting_key: Option<String>,
    values: Vec<String>,
    weathers: Vec<String>,
    repetitions: u32,
) -> Result<AppState, String> {
    let (tests, store) = {
        let mut guard = crate::commands::lock_app(app);
        guard.follow_settings_file(true);
        let setting = setting_key.as_deref().map(|key| (key, values.as_slice()));
        ensure_can_test(&guard, &scene_name, setting, !weathers.is_empty())?;
        let compared = if setting.is_some() {
            &values
        } else {
            &weathers
        };
        let different: std::collections::BTreeSet<_> = compared.iter().collect();
        if different.len() < 2 || different.len() != compared.len() {
            return Err("Pick at least two to compare.".to_string());
        }
        let Some((_, scene)) = guard.scenes.iter().find(|(_, m)| m.name == scene_name) else {
            return Err(format!(
                "There's no scene called \"{scene_name}\" any more."
            ));
        };
        let arms: Vec<AbArm> = compared
            .iter()
            .enumerate()
            .map(|(i, value)| AbArm {
                arm_id: format!("side-{}", i + 1),
                label: if setting.is_some() {
                    value.clone()
                } else {
                    weather_name(value)
                },
                value: Some(value.clone()),
            })
            .collect();
        let id = crate::ab_test::make_ab_id(&scene.name);
        let one = |id: String, weather: Option<String>| AbTest {
            id,
            axis: if setting.is_some() {
                AbAxis::Settings
            } else {
                AbAxis::Weather
            },
            scene_name: scene.name.clone(),
            scene_macro_hash: scene.content_hash(),
            scene_fingerprint: scene.scene_fingerprint(),
            scene_starting_checkpoint: scene.starting_checkpoint.clone(),
            settings_snapshot: guard.settings_values.clone(),
            hardware: guard.hardware.clone(),
            driver_version: (!guard.driver_label.trim().is_empty())
                .then(|| guard.driver_label.trim().to_string()),
            control_arm_id: arms[0].arm_id.clone(),
            arms: arms.clone(),
            repetitions: repetitions.clamp(1, 20),
            created_at: chrono::Local::now().to_rfc3339(),
            target_setting: setting_key.clone(),
            weather,
        };
        let tests: Vec<AbTest> = if setting.is_some() && !weathers.is_empty() {
            weathers
                .iter()
                .enumerate()
                .map(|(i, weather)| one(format!("{id}-{}", i + 1), Some(weather.clone())))
                .collect()
        } else {
            vec![one(id, None)]
        };
        (tests, guard.ab_store.clone())
    };
    for test in &tests {
        if let Err(e) = store.save(test) {
            return Err(format!("Couldn't save the test: {e:#}"));
        }
    }
    let mut guard = crate::commands::lock_app(app);
    guard.refresh_ab_tests();
    // Something may have started meanwhile. The test is saved, and can be started
    // from the list.
    super::runs::ensure_can_queue(&guard, "test")?;
    let queue = crate::ab_test::passes(&tests, |test, _| test.repetitions as usize);
    guard.queue_test(tests.into_iter().map(|t| t.id).collect(), queue);
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn start_test(
    app: State<'_, SharedApp>,
    scene_name: String,
    setting_key: Option<String>,
    values: Vec<String>,
    weathers: Vec<String>,
    repetitions: u32,
) -> Result<AppState, String> {
    start_test_inner(&app, scene_name, setting_key, values, weathers, repetitions)
}

/// Does the runs a test of [`start_test`] is still short of.
pub(crate) fn continue_test_inner(app: &SharedApp, test_id: String) -> Result<AppState, String> {
    let mut guard = crate::commands::lock_app(app);
    guard.follow_settings_file(true);
    let Some(test) = guard.ab_tests.iter().find(|t| t.id == test_id).cloned() else {
        return Err("That test was deleted.".to_string());
    };
    if !test.by_itself() {
        return Err(
            "You make the changes in this one, so VIceBench can't run it by itself.".to_string(),
        );
    }
    let values: Vec<String> = test.arms.iter().filter_map(|a| a.value.clone()).collect();
    ensure_can_test(
        &guard,
        &test.scene_name,
        test.target_setting
            .as_deref()
            .map(|key| (key, values.as_slice())),
        test.axis == AbAxis::Weather || test.weather.is_some(),
    )?;
    let same_scene = guard.scenes.iter().any(|(_, m)| {
        m.name == test.scene_name
            && m.starting_checkpoint == test.scene_starting_checkpoint
            && crate::run_record::scene_identities_match(
                &m.content_hash(),
                &m.scene_fingerprint(),
                &test.scene_macro_hash,
                &test.scene_fingerprint,
            )
    });
    if !same_scene {
        return Err(format!(
            "\"{}\" was changed since, so new runs of it can't be compared with the ones this test has. Start a new test.",
            test.scene_name
        ));
    }
    if test.axis == AbAxis::Settings {
        let changed = crate::ab_test::settings_diff(
            &guard.settings_values,
            &test.settings_snapshot,
            test.target_setting.as_deref(),
        );
        if !changed.is_empty() {
            return Err(format!(
                "You changed other settings since ({}), so new runs can't be compared with the ones this test has. Change them back, or start a new test.",
                changed.join(", ")
            ));
        }
    }
    let left = crate::ab_test::runs_left(&test, &guard.history);
    let queue = crate::ab_test::passes(std::slice::from_ref(&test), |_, arm| {
        left.iter()
            .find(|(id, _)| *id == arm.arm_id)
            .map_or(0, |(_, left)| *left)
    });
    if queue.is_empty() {
        return Err("This test has all its runs.".to_string());
    }
    guard.queue_test(vec![test.id], queue);
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn continue_test(app: State<'_, SharedApp>, test_id: String) -> Result<AppState, String> {
    continue_test_inner(&app, test_id)
}
