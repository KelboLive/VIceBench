use super::*;

use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

// ── State ───────────────────────────────────────────────────────────────

pub(crate) fn get_state_inner(app: &SharedApp) -> Result<AppState, String> {
    let guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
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

pub(crate) fn install_reference_pack_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        a.install_reference_pack();
    })
}

#[tauri::command]
pub fn install_reference_pack(app: State<'_, SharedApp>) -> Result<AppState, String> {
    install_reference_pack_inner(&app)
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
