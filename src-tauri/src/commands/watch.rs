use super::*;

use tauri::State;

use crate::app::MessageKind;

/// Pins a baseline run as a regression watch for its scene: the scene name
/// and content hash are stamped from the run record itself at pin time
/// (data-honest — the watch is self-documenting even if the scene is
/// re-recorded later), and any existing watch for the same scene is replaced
/// (one watch per scene, no history of old baselines).
pub(crate) fn set_baseline_inner(
    app: &SharedApp,
    run_id: String,
    note: Option<String>,
) -> Result<AppState, String> {
    let mut guard = crate::commands::lock_app(app);

    // The cached history is the authoritative run set (same lookup
    // `get_run_detail_inner` uses) — stamping the watch from the record
    // itself keeps it data-honest even if the scene is re-recorded later.
    let Some(record) = guard.history.iter().find(|r| r.id == run_id).cloned() else {
        return Err(format!(
            "Run {run_id} doesn't exist — pick a saved run to pin."
        ));
    };

    let watch = crate::watch::Watch {
        id: crate::watch::make_watch_id(&record.scene_name),
        scene_name: record.scene_name.clone(),
        scene_macro_hash: record.scene_macro_hash.clone(),
        baseline_run_id: record.id.clone(),
        created_at: chrono::Local::now().to_rfc3339(),
        note: note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()),
    };

    // One watch per scene: drop any existing watch pinning this exact scene
    // (name + hash) first, so the folder never holds two watches for the
    // same scene. A different scene (or a re-recorded scene with a different
    // hash) keeps its own watch.
    for existing in &guard.watches {
        if existing.scene_name == watch.scene_name
            && existing.scene_macro_hash == watch.scene_macro_hash
            && let Err(e) = guard.watch_store.delete(&existing.id)
        {
            return Err(format!("Couldn't replace the old watch: {e:#}"));
        }
    }

    match guard.watch_store.save(&watch) {
        Ok(_) => {
            guard.refresh_watches();
            guard.notify(
                format!(
                    "Baseline pinned — \"{}\" is now watched against run {}.",
                    watch.scene_name, watch.baseline_run_id
                ),
                MessageKind::Info,
            );
        }
        // A failed save must reject the invoke, not return Ok: the frontend's
        // `.then` would otherwise treat it as success and clear the pin form,
        // dropping the note the person typed.
        Err(e) => return Err(format!("Couldn't save the watch: {e:#}")),
    }
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn set_baseline(
    app: State<'_, SharedApp>,
    run_id: String,
    note: Option<String>,
) -> Result<AppState, String> {
    set_baseline_inner(&app, run_id, note)
}

/// Deletes a watch. Runs stay untouched — only the watch (and its verdict)
/// goes away.
pub(crate) fn delete_baseline_inner(app: &SharedApp, id: String) -> Result<AppState, String> {
    mutate(app, |a| match a.watch_store.delete(&id) {
        Ok(()) => {
            a.refresh_watches();
            a.notify(format!("Deleted watch {id}."), MessageKind::Info);
        }
        Err(e) => a.notify(
            format!("Couldn't delete the watch: {e:#}"),
            MessageKind::Error,
        ),
    })
}

#[tauri::command]
pub fn delete_baseline(app: State<'_, SharedApp>, id: String) -> Result<AppState, String> {
    delete_baseline_inner(&app, id)
}
