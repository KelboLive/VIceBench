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

/// Everything a benchmark needs, tried out (see [`crate::setup_check`]).
#[tauri::command(async)]
pub fn check_setup(app: State<'_, SharedApp>) -> Result<crate::setup_check::SetupCheck, String> {
    crate::setup_check::check(&app)
}

/// Lets this Windows account record frame times. Windows asks first, and this
/// waits for the answer.
#[tauri::command(async)]
pub fn allow_frame_times() -> Result<(), String> {
    crate::frame_access::allow()
}

/// What to send along when asking for help, to be read before it goes anywhere
/// (see [`crate::problem_report`]).
#[tauri::command(async)]
pub fn problem_report(app: State<'_, SharedApp>) -> Result<String, String> {
    Ok(crate::problem_report::write(&app))
}

/// Puts something the window has made in a file the person picks. `default_name`
/// is what the dialog suggests, and `saved` what it's called afterwards.
async fn save_as(
    app: AppHandle,
    bytes: &[u8],
    default_name: String,
    saved: &str,
) -> Result<AppState, String> {
    let state = app.state::<SharedApp>().inner().clone();
    let picked = crate::commands::pick_save_file_named_inner(app, default_name).await?;
    let Some(file) = picked else {
        return snapshot_only(&state);
    };
    let result = crate::store_util::write_atomic(std::path::Path::new(&file), bytes);
    mutate(&state, |a| match &result {
        Ok(()) => a.notify(format!("{saved} to {file}"), MessageKind::Info),
        Err(e) => a.notify(format!("Couldn't save it: {e:#}"), MessageKind::Error),
    })
}

/// A shareable run or A/B report as a picture, which the window drew.
#[tauri::command]
pub async fn export_report_png_dialog(
    app: AppHandle,
    bytes: Vec<u8>,
    default_name: String,
) -> Result<AppState, String> {
    save_as(app, &bytes, default_name, "Report saved").await
}

/// The same report as one HTML file that needs nothing else.
#[tauri::command]
pub async fn export_report_html_dialog(
    app: AppHandle,
    html: String,
    default_name: String,
) -> Result<AppState, String> {
    save_as(app, html.as_bytes(), default_name, "Report saved").await
}

/// Any other text: a run's samples or summary as CSV, all of it as JSON, a problem
/// report.
#[tauri::command]
pub async fn export_text_file_dialog(
    app: AppHandle,
    text: String,
    default_name: String,
) -> Result<AppState, String> {
    save_as(app, text.as_bytes(), default_name, "Exported").await
}
