//! Shared on-disk-store plumbing for [`crate::run_record::RunStore`] and
//! [`crate::ab_test::AbTestStore`]: both lay out one JSON file per subfolder
//! under a root directory, and both need the same two guarantees — a save
//! that a crash mid-write can never leave truncated, and a listing that
//! tells the caller when something couldn't be read instead of just
//! quietly coming back shorter than expected.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;

/// Writes `bytes` to `path` so a crash mid-write can never leave a truncated
/// file behind: the payload lands in a sibling `.tmp` first, then one atomic
/// rename moves it into place. Shared by [`crate::run_record::RunStore::save`]
/// and [`crate::ab_test::AbTestStore::save`] — both write the one JSON file
/// a listing rebuilds its index from, so a half-written one would silently
/// drop a finished run or session.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(".tmp");
    let tmp = PathBuf::from(tmp_os);
    std::fs::write(&tmp, bytes).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("moving {} into place", path.display()))?;
    Ok(())
}

/// Reads every `<root>/*/<filename>` as one JSON value of type `T`. Returns
/// the successfully parsed items plus how many entries exist (a subfolder
/// holding `filename`) but could not be read or parsed — a corrupt or
/// truncated file, most often from a crash mid-write before this module's
/// [`write_atomic`] was in place, or a hand-edited file. A subfolder that
/// simply doesn't have `filename` at all is not a failure — the store root
/// may hold stray folders — only a file that exists and is unreadable or
/// unparseable counts, so the caller can tell "no items yet" apart from
/// "something is corrupt and needs attention".
pub(crate) fn list_json<T: DeserializeOwned>(root: &Path, filename: &str) -> (Vec<T>, usize) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return (Vec::new(), 0);
    };
    let mut items = Vec::new();
    let mut failed = 0usize;
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path().join(filename);
        if !path.is_file() {
            continue;
        }
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<T>(&text) {
                Ok(item) => items.push(item),
                Err(_) => failed += 1,
            },
            Err(_) => failed += 1,
        }
    }
    (items, failed)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Item {
        id: String,
    }

    #[test]
    fn write_atomic_leaves_no_temp_file_and_is_readable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("thing.json");
        write_atomic(&path, b"{\"id\":\"x\"}").unwrap();
        assert!(path.exists());
        assert!(!dir.path().join("thing.json.tmp").exists());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{\"id\":\"x\"}");
    }

    #[test]
    fn list_json_counts_corrupt_entries_separately_from_parsed_ones() {
        let dir = tempfile::tempdir().unwrap();

        let good = dir.path().join("2026-01-01_good");
        std::fs::create_dir_all(&good).unwrap();
        std::fs::write(good.join("item.json"), r#"{"id":"good"}"#).unwrap();

        let corrupt = dir.path().join("2026-01-02_corrupt");
        std::fs::create_dir_all(&corrupt).unwrap();
        // Truncated mid-write: valid JSON prefix, no closing brace.
        std::fs::write(corrupt.join("item.json"), r#"{"id":"corr"#).unwrap();

        let stray = dir.path().join("2026-01-03_stray");
        std::fs::create_dir_all(&stray).unwrap();
        // No item.json at all — a stray folder, not a failure.

        let (items, failed) = list_json::<Item>(dir.path(), "item.json");
        assert_eq!(
            items,
            vec![Item {
                id: "good".to_string()
            }]
        );
        assert_eq!(
            failed, 1,
            "only the truncated entry should count as a failure"
        );
    }

    #[test]
    fn list_json_on_a_missing_root_is_empty_and_not_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("does-not-exist");
        let (items, failed) = list_json::<Item>(&missing, "item.json");
        assert!(items.is_empty());
        assert_eq!(failed, 0);
    }
}
