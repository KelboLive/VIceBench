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
    /// Where the title itself lives — used by `plugin_install` to find the
    /// game folder for one-click companion-plugin installs.
    pub game_dir: Option<PathBuf>,
    /// Where the layer's own executable lives (`vodka.exe` for VODKA).
    /// VODKA loads its native mods from the folder *beside* this exe
    /// (`mods\` + `xinput1_4.dll`), not from the game folder, so the
    /// installer targets `larp_exe.parent()` for the VODKA layer.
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
    let path_str = |pointer: &str| {
        value
            .pointer(pointer)
            .and_then(Value::as_str)
            .map(PathBuf::from)
    };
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
/// has grown over time. Returns `None` when there's nothing recognizable
/// to summarize (no `launch` key, or an object holding none of the known
/// fields), so the caller can fall back to summarizing the resolved
/// `settings.ini` instead of recording a meaningless
/// `"default · default · dlss default · rt default"` line.
pub fn summarize_launch_options(launch: &Value) -> Option<String> {
    let any_present = ["console", "resolution", "dlssPreset", "rt"]
        .iter()
        .any(|&k| launch.get(k).and_then(Value::as_str).is_some());
    if !any_present {
        return None;
    }
    let field = |name: &str| {
        launch
            .get(name)
            .and_then(Value::as_str)
            .unwrap_or("default")
    };
    let parts = [
        field("console"),
        field("resolution"),
        &format!("dlss {}", field("dlssPreset")),
        &format!("rt {}", field("rt")),
    ];
    Some(parts.join(" \u{00b7} "))
}

/// A short human-readable line for a layer whose launch config is its
/// resolved `settings.ini` (larp-more-better / LARPCity have no
/// `launcher-config.json`): the settings file's path plus how many
/// override lines it holds. Returns `None` when the file can't be read.
pub fn summarize_settings_ini(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let count = text
        .lines()
        .filter(|l| {
            let t = l.trim_start();
            !t.is_empty() && !t.starts_with('#') && !t.starts_with(';') && t.contains('=')
        })
        .count();
    Some(format!("{} · {} settings", path.display(), count))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::{LauncherConfig, summarize_launch_options};
    use serde_json::json;

    /// `read()` must pick up every path the launcher records, including
    /// `larpExe` — the VODKA installer targets the folder beside it (its
    /// native mods load from there, not from the game folder).
    #[test]
    fn read_parses_all_launcher_paths() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("launcher-config.json");
        std::fs::write(
            &path,
            r#"{"paths":{"dataDir":"D:\\data","gameDir":"D:\\game","larpExe":"D:\\vodka\\vodka.exe"},"launch":{"console":"series-x"}}"#,
        )
        .unwrap();
        let cfg: LauncherConfig = super::read(&path).unwrap();
        assert_eq!(cfg.data_dir.unwrap(), std::path::PathBuf::from("D:\\data"));
        assert_eq!(cfg.game_dir.unwrap(), std::path::PathBuf::from("D:\\game"));
        assert_eq!(
            cfg.larp_exe.unwrap(),
            std::path::PathBuf::from("D:\\vodka\\vodka.exe")
        );
        assert_eq!(
            cfg.launch
                .get("console")
                .and_then(serde_json::Value::as_str),
            Some("series-x")
        );
    }

    /// A config without `larpExe` (older launchers) must still parse — the
    /// field degrades to `None`, never a hard failure.
    #[test]
    fn read_without_larp_exe_degrades_to_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("launcher-config.json");
        std::fs::write(&path, r#"{"paths":{"gameDir":"D:\\game"}}"#).unwrap();
        let cfg: LauncherConfig = super::read(&path).unwrap();
        assert!(cfg.larp_exe.is_none());
        assert_eq!(cfg.game_dir.unwrap(), std::path::PathBuf::from("D:\\game"));
    }

    /// No `launch` key (Null), an empty object, or an object holding none of
    /// the known fields must yield `None`, so the caller falls back to the
    /// settings.ini summary instead of recording a meaningless
    /// "default · default · dlss default · rt default" line.
    #[test]
    fn empty_or_unrecognized_launch_options_are_none() {
        assert!(summarize_launch_options(&json!(null)).is_none());
        assert!(summarize_launch_options(&json!({})).is_none());
        assert!(summarize_launch_options(&json!({"somethingElse": "x"})).is_none());
    }

    /// Any recognized field produces a summary; the ones that are missing
    /// still read "default" so the line stays well-formed.
    #[test]
    fn recognized_launch_options_summarize() {
        let s = summarize_launch_options(&json!({"resolution": "1920x1080"})).unwrap();
        assert!(
            s.contains("1920x1080"),
            "summary should carry the resolution: {s}"
        );
        assert!(
            s.contains("dlss default"),
            "missing fields read default: {s}"
        );
    }
}
