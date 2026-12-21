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
    // Phase 1 (locked): find the run record, build the watch, and collect the
    // ids of any existing watch for the same scene. The deletes/save are real
    // file I/O, so they run OFF the lock (phase 2) — same split as
    // `create_ab_test_inner`.
    let (watch, store, replace_ids) = {
        let guard = crate::commands::lock_app(app);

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
            scene_fingerprint: record.scene_fingerprint.clone(),
            baseline_run_id: record.id.clone(),
            created_at: chrono::Local::now().to_rfc3339(),
            note: note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()),
        };

        // One watch per scene: any existing watch pinning this exact scene
        // (name + identity) gets replaced, so the folder never holds two
        // watches for the same scene. A different scene (or a re-recorded
        // scene with a different input, route or start state) keeps its own
        // watch.
        let replace_ids: Vec<String> = guard
            .watches
            .iter()
            .filter(|existing| {
                existing.scene_name == watch.scene_name
                    && crate::run_record::scene_identities_match(
                        &existing.scene_macro_hash,
                        &existing.scene_fingerprint,
                        &watch.scene_macro_hash,
                        &watch.scene_fingerprint,
                    )
            })
            .map(|existing| existing.id.clone())
            .collect();
        (watch, guard.watch_store.clone(), replace_ids)
    };

    // Phase 2 (UNLOCKED): save the new watch FIRST, then drop the replaced
    // ones. Save-before-delete keeps the old baseline safe if the save fails
    // (delete-first would leave the scene holding no watch at all); the new
    // id is timestamped, so saving never clobbers the old watch. A failed
    // delete after a successful save leaves a duplicate for the scene —
    // reported, and removable, which is safer than a lost baseline.
    // A failed save must reject the invoke, not return Ok: the frontend's
    // `.then` would otherwise treat it as success and clear the pin form,
    // dropping the note the person typed.
    if let Err(e) = store.save(&watch) {
        return Err(format!("Couldn't save the watch: {e:#}"));
    }
    for id in &replace_ids {
        if let Err(e) = store.delete(id) {
            return Err(format!("Couldn't replace the old watch: {e:#}"));
        }
    }

    // Phase 3 (locked): publish the fresh watch list and notify.
    mutate(app, move |a| {
        a.refresh_watches();
        a.notify(
            format!(
                "Baseline pinned — \"{}\" is now watched against run {}.",
                watch.scene_name, watch.baseline_run_id
            ),
            MessageKind::Info,
        );
    })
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
    // Phase 1 (locked): clone the store handle, then release. The delete's
    // remove_dir_all is real file I/O (same split as `delete_ab_test_inner`).
    let store = extract(app, |a| a.watch_store.clone())?;
    // Phase 2 (UNLOCKED): delete the watch folder.
    match store.delete(&id) {
        Ok(()) => {
            // Phase 3 (locked): publish the fresh watch list and notify.
            mutate(app, move |a| {
                a.refresh_watches();
                a.notify(format!("Deleted watch {id}."), MessageKind::Info);
            })
        }
        Err(e) => mutate(app, move |a| {
            a.notify(
                format!("Couldn't delete the watch: {e:#}"),
                MessageKind::Error,
            );
        }),
    }
}

#[tauri::command]
pub fn delete_baseline(app: State<'_, SharedApp>, id: String) -> Result<AppState, String> {
    delete_baseline_inner(&app, id)
}
