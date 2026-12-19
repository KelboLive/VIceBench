//! Driver-version lookup through WMI — the same source Device Manager and
//! `dxdiag` read ("Driver Version" under each display adapter). Best-effort:
//! a machine where WMI is unavailable or restricted just gets an empty label,
//! never a startup failure. The label is stamped onto run records and shown
//! on the dashboard's hardware card; an empty one simply shows no line.

use anyhow::{Context, Result};
use serde::Deserialize;

/// One `Win32_VideoController` row. WMI names its properties in PascalCase;
/// `rename_all` maps the snake_case fields onto them.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct VideoController {
    name: String,
    driver_version: String,
}

/// The driver version of the GPU ViceBench is measuring: the row whose
/// `Name` matches the probed GPU name (case-insensitive — DXGI and WMI both
/// report the driver's description, but not always identically), else the
/// first row with a non-empty version. Empty string when WMI can't be
/// reached or reports nothing usable.
pub fn driver_version_label(gpu_name: &str) -> String {
    match lookup(gpu_name) {
        Ok(label) => label,
        Err(e) => {
            // A silent empty label would look like a bug; say why instead.
            crate::error_log::record(
                crate::error_log::LogLevel::Warn,
                "driver",
                format!(
                    "driver-version lookup failed ({e:#}) — the dashboard will show no driver line"
                ),
            );
            String::new()
        }
    }
}

fn lookup(gpu_name: &str) -> Result<String> {
    let con = wmi::WMIConnection::new().context("WMI connection failed")?;
    let controllers: Vec<VideoController> = con
        .raw_query("SELECT Name, DriverVersion FROM Win32_VideoController")
        .context("Win32_VideoController query failed")?;
    let wanted = gpu_name.trim();
    if !wanted.is_empty()
        && let Some(c) = controllers
            .iter()
            .find(|c| c.name.trim().eq_ignore_ascii_case(wanted))
    {
        return Ok(c.driver_version.trim().to_string());
    }
    // No name match (multi-GPU rows, a renamed adapter, "unknown GPU"):
    // the first row with a version is the best guess.
    Ok(controllers
        .iter()
        .find(|c| !c.driver_version.trim().is_empty())
        .map(|c| c.driver_version.trim().to_string())
        .unwrap_or_default())
}
