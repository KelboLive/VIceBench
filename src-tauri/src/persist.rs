//! Shared atomic file replacement for every persisted file ViceBench owns.
//!
//! A direct `std::fs::write` truncates the destination before writing the new
//! bytes, so a crash or power loss mid-write leaves a truncated target — and
//! files this app re-reads as JSON (runs, scenes, A/B sessions, config) then
//! fail to parse and silently fall back or disappear. Staging into a sibling
//! `.tmp` file and doing one atomic rename instead keeps the old file intact
//! until the replacement is whole.

use std::path::PathBuf;

use anyhow::{Context, Result};

/// Writes `bytes` to `path` via a sibling `<path>.tmp` and one atomic rename.
/// On any failure the temp file is removed and `path` is left untouched
/// (whole old bytes or absent) — never a partial target.
pub(crate) fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(".tmp");
    let tmp = PathBuf::from(tmp_os);

    if let Err(e) = std::fs::write(&tmp, bytes) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e).with_context(|| format!("writing {}", tmp.display()));
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e).with_context(|| format!("moving {} into place", path.display()));
    }
    Ok(())
}
