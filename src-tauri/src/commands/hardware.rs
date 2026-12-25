use super::*;

use tauri::State;

use crate::dxgi_vram::AdapterInfo;

pub(crate) fn refresh_hardware_inner(app: &SharedApp) -> Result<AppState, String> {
    // Read the adapter index, drop the lock, then probe — `hardware::probe`
    // enumerates every process and the DXGI adapters, which blocks; holding the
    // global lock across it would freeze telemetry (H1-class).
    let idx = extract(app, |a| a.config.vram_adapter_index)?;
    let hw = crate::hardware::probe(idx);
    // A VRAM adapter switch can move to a GPU with a different driver, so the
    // driver label needs the same re-probe — also unlocked (WMI is a blocking
    // query). Skipped once the user has typed their own label (see
    // `driver_label_is_manual`'s doc): an auto re-probe must never clobber it.
    let driver_label = crate::wmi::driver_version_label(&hw.gpu_name);
    mutate(app, |a| {
        a.hardware = hw;
        if !a.driver_label_is_manual {
            a.driver_label = driver_label;
        }
    })
}

#[tauri::command(async)]
pub fn refresh_hardware(app: State<'_, SharedApp>) -> Result<AppState, String> {
    refresh_hardware_inner(&app)
}

#[tauri::command(async)]
pub fn list_adapters() -> Result<Vec<AdapterRow>, String> {
    crate::dxgi_vram::list_adapters()
        .map(|adapters| {
            adapters
                .iter()
                .map(|a: &AdapterInfo| AdapterRow {
                    index: a.index,
                    name: a.name.clone(),
                    dedicated_vram_mb: a.dedicated_vram_mb,
                })
                .collect()
        })
        .map_err(|e| format!("{e:#}"))
}
