//! Best-effort reading of the launcher's own `launcher-config.json`, used
//! only to (a) make first-run setup friendlier by guessing where
//! `settings.ini` lives, and (b) fold the launch options (resolution,
//! console preset, upscaler, ray tracing, …) the player actually launched
//! with into each run's record.
//!
//! This is read-only and deliberately loose (plain [`serde_json::Value`]
//! rather than the launcher's own structs): the launcher owns that file's
//! schema, and a future launcher version adding or renaming a field
//! should never stop this tool from starting. Everything here degrades
//! to "unknown" rather than failing.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// The title ID folder name the game layer's settings live under
/// (`crates/larp-game` / `launcher/src-tauri/src/settings.rs`).
pub const SETTINGS_SUBDIR: &str = "7952987A";

pub struct LauncherConfig {
    pub data_dir: Option<PathBuf>,
    /// Parsed but not read anywhere yet — kept because it's a real,
    /// reverse-engineered field of the launcher's schema that a future
    /// feature (auto-finding the mods folder, say) would want for free
    /// rather than re-discovering. Remove the `allow` once something uses it.
    #[allow(dead_code)]
    pub game_dir: Option<PathBuf>,
    #[allow(dead_code)]
    pub larp_exe: Option<PathBuf>,
    /// Launch options as the launcher wrote them: resolution, console
    /// preset, DLSS preset, ray tracing mode, and the like. Kept as raw
    /// JSON so a run record can embed whichever fields exist without this
    /// tool needing to know every one of them by name.
    pub launch: Value,
}

pub fn read(launcher_config_path: &Path) -> Option<LauncherConfig> {
    let text = std::fs::read_to_string(launcher_config_path).ok()?;
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let path_str = |pointer: &str| value.pointer(pointer).and_then(Value::as_str).map(PathBuf::from);
    Some(LauncherConfig {
        data_dir: path_str("/paths/dataDir"),
        game_dir: path_str("/paths/gameDir"),
        larp_exe: path_str("/paths/larpExe"),
        launch: value.get("launch").cloned().unwrap_or(Value::Null),
    })
}

/// The default `settings.ini` path for a given data directory, matching
/// `launcher/src-tauri/src/settings.rs`'s `fn path`.
pub fn settings_ini_path(data_dir: &Path) -> PathBuf {
    data_dir.join(SETTINGS_SUBDIR).join("settings.ini")
}

/// A short, human-readable line summarizing the launch options JSON, for
/// display and for the run record — e.g. `"series-s · 1920x1080 · dlss
/// default · rt hardware"`. Falls back gracefully to whatever a handful
/// of common field names resolve to, since the launcher's own field set
/// has grown over time.
pub fn summarize_launch_options(launch: &Value) -> String {
    let field = |name: &str| launch.get(name).and_then(Value::as_str).unwrap_or("default");
    let parts = [
        field("console"),
        field("resolution"),
        &format!("dlss {}", field("dlssPreset")),
        &format!("rt {}", field("rt")),
    ];
    parts.join(" \u{00b7} ")
}
