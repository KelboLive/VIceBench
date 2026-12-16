//! Reads and writes the real `settings.ini` the game layer reads, using
//! the registry of options the engine itself ships
//! (`vendor::settings_registry::SETTINGS`) — so this editor can never
//! write a key or value the layer wouldn't recognize.
//!
//! The registry itself is a vendored, manually-synced snapshot of
//! `crates/larp-game/src/settings.rs` from the main VODKA repo, copied in
//! rather than depended on live — ViceBench is a standalone repo with no
//! build dependency on the rest of VODKA's engine tree. If the engine's
//! settings change, this file needs a manual re-sync; it won't happen
//! automatically the way it would inside the main repo.
//!
//! The file format: `key=value` lines, `;` or `#` start a comment (to end
//! of line), `[section]` lines are ignored (cosmetic only), and a key
//! that is absent simply means "use the layer's own default" — which is
//! why saving never writes a line for a setting left at Default, and
//! instead removes any existing line for it.

use std::{collections::BTreeMap, path::Path};

use anyhow::{Context, Result};
pub use crate::vendor::settings_registry::{Page, SETTINGS, Setting, When};

/// Only the settings that live in `settings.ini` at all (excludes the
/// handful, like Resolution, that are launch-time-only and passed as an
/// environment variable instead — see [`Setting::at_launch`]).
pub fn ini_settings() -> impl Iterator<Item = &'static Setting> {
    SETTINGS.iter().filter(|s| !s.at_launch())
}

/// Settings the layer passes at launch instead of writing to the file
/// (currently just Resolution). Shown read-only in the editor with a
/// note pointing at the launcher.
pub fn launch_only_settings() -> impl Iterator<Item = &'static Setting> {
    SETTINGS.iter().filter(|s| s.at_launch())
}

pub type Values = BTreeMap<String, String>;

fn parsed_entry(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with([';', '#', '[']) {
        return None;
    }
    let (key, value) = line.split_once('=')?;
    let value = value.split([';', '#']).next()?.trim();
    Some((key.trim(), value))
}

fn matches_setting_value(setting: &Setting, value: &str) -> Option<&'static str> {
    if setting.is_default_value(value) {
        return None; // Default: no override.
    }
    setting
        .choices
        .iter()
        .find(|choice| choice.text.eq_ignore_ascii_case(value))
        .or_else(|| {
            let number: f64 = value.parse().ok()?;
            setting.choices.iter().find(|choice| (choice.value - number).abs() < 1e-4)
        })
        .map(|c| c.text)
}

/// Reads whatever lines in the file match a known, non-launch-only
/// setting key with a value that setting actually offers. Unknown keys,
/// malformed lines, and launch-only keys are silently skipped — they are
/// either foreign/future content or none of this editor's business.
pub fn load(path: &Path) -> Result<Values> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Values::new()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    let mut values = Values::new();
    for (key, raw_value) in text.trim_start_matches('\u{feff}').lines().filter_map(parsed_entry) {
        let Some(setting) = ini_settings().find(|s| s.key == key) else { continue };
        if let Some(resolved) = matches_setting_value(setting, raw_value) {
            values.insert(key.to_string(), resolved.to_string());
        }
    }
    Ok(values)
}

/// Writes `values` back into the file at `path`, touching only the lines
/// for settings this editor manages. Every other line (foreign keys,
/// section headers, comments, blank lines, or settings this editor has no
/// opinion on because they are absent from `values`) is preserved
/// byte-for-byte and in its original position. A setting present in
/// `values` gets its line updated in place if one already exists, or
/// appended under a generated `[ViceBench]` section if not. A setting
/// absent from `values` (meaning: left at Default) has its existing line,
/// if any, removed, matching the engine's own rule that a missing key
/// means "use the default".
pub fn save(path: &Path, values: &Values) -> Result<()> {
    let existing = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };

    let managed_keys: std::collections::HashSet<&str> = ini_settings().map(|s| s.key).collect();
    let mut written: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut lines: Vec<String> = Vec::new();

    for line in existing.trim_start_matches('\u{feff}').lines() {
        match parsed_entry(line) {
            Some((key, _)) if managed_keys.contains(key) => {
                if let Some(new_value) = values.get(key) {
                    lines.push(format!("{key}={new_value}"));
                    written.insert(key.to_string());
                }
                // Absent from `values`: drop the line (reverted to Default).
            }
            _ => lines.push(line.to_string()),
        }
    }

    let remaining: Vec<_> = values.iter().filter(|(k, _)| !written.contains(k.as_str())).collect();
    if !remaining.is_empty() {
        if !lines.is_empty() && !lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push("[ViceBench]".to_string());
        for (key, value) in remaining {
            lines.push(format!("{key}={value}"));
        }
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("ini.vicebench-tmp");
    std::fs::write(&tmp, lines.join("\r\n") + "\r\n").with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_a_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        std::fs::write(&path, "; a user comment\n[Settings]\nhdr=on\nunknown_future_key=7\n").unwrap();

        let mut values = load(&path).unwrap();
        assert_eq!(values.get("hdr").map(String::as_str), Some("on"));

        values.insert("display_mode".into(), "windowed".into());
        values.remove("hdr");
        save(&path, &values).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("; a user comment"));
        assert!(text.contains("unknown_future_key=7"));
        assert!(!text.contains("hdr="));
        assert!(text.contains("display_mode=windowed"));
    }
}
