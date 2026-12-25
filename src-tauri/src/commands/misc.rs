use super::*;

use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::app::MessageKind;

// ── State ───────────────────────────────────────────────────────────────

pub(crate) fn get_state_inner(app: &SharedApp) -> Result<AppState, String> {
    let guard = crate::commands::lock_app(app);
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn get_state(app: State<'_, SharedApp>) -> Result<AppState, String> {
    get_state_inner(&app)
}

/// The onboarding banner's ✕: hide it for good and persist the dismissal.
pub(crate) fn dismiss_onboarding_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        a.dismiss_onboarding();
    })
}

#[tauri::command]
pub fn dismiss_onboarding(app: State<'_, SharedApp>) -> Result<AppState, String> {
    dismiss_onboarding_inner(&app)
}

/// The re-open affordance: undo a dismissal so the getting-started banner
/// comes back (mirrors [`dismiss_onboarding`], see `App::reopen_onboarding`).
pub(crate) fn reopen_onboarding_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        a.reopen_onboarding();
    })
}

#[tauri::command]
pub fn reopen_onboarding(app: State<'_, SharedApp>) -> Result<AppState, String> {
    reopen_onboarding_inner(&app)
}

/// Copies any bundled reference scenes (see `reference-scenes/README.md`)
/// into the user's own scenes folder, alongside whatever the user has
/// already recorded — the two are meant to coexist, not replace one
/// another. The file copy is real I/O with no reason to hold the shared
/// lock across it, so this uses the same extract-then-unlocked-then-mutate
/// split as its sibling, the suite's own auto-install in
/// `queue_reference_suite_inner`: read the pack/scenes dirs under a short
/// lock, copy the files UNLOCKED, then re-lock via `mutate` to apply the
/// outcome.
pub(crate) fn install_reference_pack_inner(app: &SharedApp) -> Result<AppState, String> {
    let (pack_dir, scenes_dir) =
        extract(app, |a| (a.reference_pack_dir(), a.config.scenes_dir_abs()))?;
    let result = crate::scene_templates::install_reference_pack(&pack_dir, &scenes_dir);
    mutate(app, |a| a.apply_reference_pack_install(result))
}

#[tauri::command(async)]
pub fn install_reference_pack(app: State<'_, SharedApp>) -> Result<AppState, String> {
    install_reference_pack_inner(&app)
}

/// Copies any bundled route files (see `route-pack/README.md`) into the
/// user's own scenes folder, alongside whatever they have already recorded —
/// the same coexistence rule as the reference pack. The file copy is real
/// I/O, so this uses the same extract-then-unlocked-then-mutate split as
/// [`install_reference_pack_inner`]: read the pack/scenes dirs under a short
/// lock, copy the files UNLOCKED, then re-lock via `mutate` to apply the
/// outcome.
pub(crate) fn install_route_pack_inner(app: &SharedApp) -> Result<AppState, String> {
    let (pack_dir, scenes_dir) = extract(app, |a| (a.route_pack_dir(), a.config.scenes_dir_abs()))?;
    let result = crate::route_pack::install_route_pack(&pack_dir, &scenes_dir);
    mutate(app, |a| a.apply_route_pack_install(result))
}

#[tauri::command(async)]
pub fn install_route_pack(app: State<'_, SharedApp>) -> Result<AppState, String> {
    install_route_pack_inner(&app)
}

// ── Native dialogs ──────────────────────────────────────────────────────

/// Picks a folder; returns its path as display text, or `None` if
/// dismissed. The dialog runs on the main thread, so this command awaits
/// a channel filled by the plugin's callback instead of blocking.
#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    pick_folder_inner(app).await
}

/// Picks a file; same channel pattern as [`pick_folder`].
#[tauri::command]
pub async fn pick_file(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog().file().pick_file(move |path| {
        let _ = tx.send(
            path.and_then(|p| p.into_path().ok())
                .map(|pb| pb.display().to_string()),
        );
    });
    tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

// ── Error log ────────────────────────────────────────────────────────────

/// The frontend reports command-level `Err` returns here. Command errors
/// bypass [`crate::app::App::notify`] (the command surface returns them
/// straight to the invoke, which rejects), so without this a failed command
/// would leave no durable trace — only a fading toast. The frontend calls it
/// fire-and-forget (see `frontend/src/lib/error-report.ts`); its own result
/// is ignored, so it can never fail the caller's error handling.
#[tauri::command]
pub fn report_frontend_error(command: String, message: String) -> Result<(), String> {
    crate::error_log::record_said(
        crate::error_log::LogLevel::Error,
        &format!("command:{command}"),
        message,
    );
    Ok(())
}

/// Exports the error log to a path the person picks — the same shape as the
/// History tab's "Export all CSV" (`export_all_csv_dialog` in runs.rs). The
/// running log file is small (errors are rare), so the write needs no
/// locked/unlocked split; the notify goes through `mutate` like every other
/// command outcome.
#[tauri::command]
pub async fn export_error_log_dialog(app: AppHandle) -> Result<AppState, String> {
    let state = app.state::<SharedApp>().inner().clone();
    let picked = pick_save_file_inner(app).await?;
    let Some(file) = picked else {
        // Dismissed: nothing exported, but the frontend still wants a state
        // refresh (same contract as the other dialog commands).
        let guard = crate::commands::lock_app(&state);
        return Ok(snapshot(&guard));
    };
    let result = crate::error_log::export_to(std::path::Path::new(&file));
    mutate(&state, |a| match &result {
        Ok(()) => a.notify(format!("Error log exported to {file}"), MessageKind::Info),
        Err(e) => a.notify(e.to_string(), MessageKind::Error),
    })
}

/// Saves a shareable run / A-B report image the frontend has already
/// rendered to PNG bytes (the report card is plain HTML/SVG — the webview
/// rasterizes it client-side; this command only has to get the bytes onto
/// disk at a path the person picks). `default_name` pre-fills the dialog so
/// a scene-named run doesn't need retyping. No lock/unlocked split: writing
/// a single in-memory image is not slow enough to justify one, matching
/// `export_error_log_dialog` just above.
#[tauri::command]
pub async fn export_report_png_dialog(
    app: AppHandle,
    bytes: Vec<u8>,
    default_name: String,
) -> Result<AppState, String> {
    let state = app.state::<SharedApp>().inner().clone();
    let picked = crate::commands::pick_save_file_named_inner(app, default_name).await?;
    let Some(file) = picked else {
        let guard = crate::commands::lock_app(&state);
        return Ok(snapshot(&guard));
    };
    let result = crate::store_util::write_atomic(std::path::Path::new(&file), &bytes);
    mutate(&state, |a| match &result {
        Ok(()) => a.notify(format!("Report saved to {file}"), MessageKind::Info),
        Err(e) => a.notify(
            format!("Couldn't save the report: {e:#}"),
            MessageKind::Error,
        ),
    })
}

/// Saves a shareable run / A-B report as a standalone, self-contained HTML
/// file (the frontend serializes the report's data and markup into one
/// string with no external references) — same shape as
/// [`export_report_png_dialog`], just text instead of bytes.
#[tauri::command]
pub async fn export_report_html_dialog(
    app: AppHandle,
    html: String,
    default_name: String,
) -> Result<AppState, String> {
    let state = app.state::<SharedApp>().inner().clone();
    let picked = crate::commands::pick_save_file_named_inner(app, default_name).await?;
    let Some(file) = picked else {
        let guard = crate::commands::lock_app(&state);
        return Ok(snapshot(&guard));
    };
    let result = crate::store_util::write_atomic(std::path::Path::new(&file), html.as_bytes());
    mutate(&state, |a| match &result {
        Ok(()) => a.notify(format!("Report saved to {file}"), MessageKind::Info),
        Err(e) => a.notify(
            format!("Couldn't save the report: {e:#}"),
            MessageKind::Error,
        ),
    })
}

/// Saves arbitrary export text the frontend has already serialized — a
/// run's raw per-sample CSV, its summary CSV, or its full JSON dump — to a
/// path the person picks. Same shape as [`export_report_html_dialog`], just
/// a content-neutral notify message: unlike the HTML export this isn't
/// always a "report", so this is the one generic text-to-picked-path
/// primitive the raw-data-export actions in History's detail panel share
/// instead of each growing its own near-identical dialog command.
#[tauri::command]
pub async fn export_text_file_dialog(
    app: AppHandle,
    text: String,
    default_name: String,
) -> Result<AppState, String> {
    let state = app.state::<SharedApp>().inner().clone();
    let picked = crate::commands::pick_save_file_named_inner(app, default_name).await?;
    let Some(file) = picked else {
        let guard = crate::commands::lock_app(&state);
        return Ok(snapshot(&guard));
    };
    let result = crate::store_util::write_atomic(std::path::Path::new(&file), text.as_bytes());
    mutate(&state, |a| match &result {
        Ok(()) => a.notify(format!("Exported to {file}"), MessageKind::Info),
        Err(e) => a.notify(format!("Couldn't export: {e:#}"), MessageKind::Error),
    })
}
