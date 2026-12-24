//! Shared on-disk-store plumbing for [`crate::run_record::RunStore`] and
//! [`crate::ab_test::AbTestStore`]: both lay out one JSON file per subfolder
//! under a root directory, and both need the same two guarantees — a save
//! that a crash mid-write can never leave truncated, and a listing that
//! tells the caller when something couldn't be read instead of just
//! quietly coming back shorter than expected.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use serde::de::DeserializeOwned;

/// Writes `bytes` to `path` so a crash mid-write can never leave a truncated
/// file behind: the payload lands in a sibling `.tmp` first, then one atomic
/// rename moves it into place. Shared by [`crate::run_record::RunStore::save`]
/// and [`crate::ab_test::AbTestStore::save`] — both write the one JSON file
/// a listing rebuilds its index from, so a half-written one would silently
/// drop a finished run or session.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic_verified(path, bytes, |_| Ok(()))
}

/// Like [`write_atomic`], but calls `verify` on the bytes once they've
/// actually landed on disk (the tmp file, re-read — not just the in-memory
/// `bytes` passed in), before the rename. If `verify` returns `Err`, the tmp
/// file is removed and that error is returned instead of ever renaming into
/// place. Used by [`crate::plugin_install::install`], which re-hashes a
/// downloaded `.asi` against its pinned SHA-256 after the write, so a write
/// that silently corrupted the data (a flaky disk, a race with antivirus)
/// is caught here instead of shipping a broken file under the real name.
pub(crate) fn write_atomic_verified(
    path: &Path,
    bytes: &[u8],
    verify: impl FnOnce(&[u8]) -> Result<()>,
) -> Result<()> {
    // A name of its own: two saves of the same file at once would otherwise write
    // into each other's.
    static SAVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let save = SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(format!(".{}-{save}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp_os);
    let write = || {
        std::fs::write(&tmp, bytes).with_context(|| format!("writing {}", tmp.display()))?;
        let on_disk = std::fs::read(&tmp)
            .with_context(|| format!("re-reading {} after writing it", tmp.display()))?;
        verify(&on_disk)?;
        std::fs::rename(&tmp, path).with_context(|| format!("moving {} into place", path.display()))
    };
    let result = write();
    if result.is_err() {
        // Full disk or a file in use: leave nothing half done behind.
        let _ = std::fs::remove_file(&tmp);
    }
    result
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

/// Removes `path` if it exists, then confirms it's actually gone, retrying
/// for up to `timeout`. A plain best-effort `remove_file` can fail
/// transiently (the file briefly locked by another process — antivirus
/// scanning a file another process just wrote is the common real-world
/// case) and a caller that ignores that failure and goes straight on to
/// poll for a *fresh* file at the same path would then silently read the
/// stale leftover as if it were the new answer. Shared by
/// [`crate::vicehook_plugin`] and [`crate::kerosene_addon_plugin`], which
/// both clear a previous call's result/ack file before sending a new
/// command. Returns an error — a loud, clear failure instead of a silently
/// wrong answer — if the file still exists once `timeout` has elapsed.
pub(crate) fn clear_stale_file(path: &Path, timeout: Duration) -> Result<()> {
    let started = Instant::now();
    loop {
        if !path.exists() {
            return Ok(());
        }
        let _ = std::fs::remove_file(path);
        if !path.exists() {
            return Ok(());
        }
        if started.elapsed() >= timeout {
            bail!(
                "a stale file at {} could not be removed (it may be locked by another process) — refusing to risk reading it as this call's answer",
                path.display()
            );
        }
        std::thread::sleep(Duration::from_millis(10));
    }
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

    /// A failing `verify` must leave the destination untouched and the tmp
    /// file cleaned up -- the write never gets to the rename step at all.
    #[test]
    fn write_atomic_verified_rejects_a_failed_verification_and_leaves_no_trace() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("thing.bin");
        std::fs::write(&path, b"old contents").unwrap();

        let result = write_atomic_verified(&path, b"new contents", |_| {
            bail!("simulated verification failure")
        });

        assert!(result.is_err());
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"old contents",
            "a failed verification must not replace the existing file"
        );
        let mut tmp_os = path.as_os_str().to_os_string();
        tmp_os.push(".tmp");
        assert!(
            !PathBuf::from(tmp_os).exists(),
            "the tmp file must be cleaned up after a failed verification"
        );
    }

    /// `verify` sees the bytes actually re-read from disk, not just the
    /// `bytes` argument -- so it genuinely catches a write that silently
    /// corrupted the data, not merely whatever was passed in.
    #[test]
    fn write_atomic_verified_passes_the_on_disk_bytes_to_verify() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("thing.bin");
        let mut seen = None;
        write_atomic_verified(&path, b"hello", |on_disk| {
            seen = Some(on_disk.to_vec());
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, Some(b"hello".to_vec()));
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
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

    #[test]
    fn clear_stale_file_is_a_no_op_when_nothing_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing.json");
        clear_stale_file(&path, Duration::from_millis(50)).unwrap();
    }

    #[test]
    fn clear_stale_file_removes_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("stale.json");
        std::fs::write(&path, b"stale").unwrap();
        clear_stale_file(&path, Duration::from_millis(50)).unwrap();
        assert!(!path.exists());
    }

    /// A path that `remove_file` cannot remove on ANY platform — here a
    /// directory, since `remove_file` is for files (`unlink` refuses a
    /// directory with EISDIR on Unix and `DeleteFile` refuses one on
    /// Windows) — must surface a loud error once the timeout elapses, never
    /// be silently left in place for the next poll to misread as a fresh
    /// answer. This replaces an earlier `#[cfg(unix)]`-only version that
    /// simulated the failure with a read-only parent directory: that only
    /// blocks removal on Unix, so Windows never exercised this path.
    #[test]
    fn clear_stale_file_errors_when_removal_keeps_failing() {
        let dir = tempfile::tempdir().unwrap();
        let stuck = dir.path().join("stuck");
        std::fs::create_dir(&stuck).unwrap();

        let result = clear_stale_file(&stuck, Duration::from_millis(50));

        assert!(result.is_err(), "removal was blocked, so this must error");
        assert!(
            stuck.exists(),
            "the un-removable path must be left in place, not silently dropped"
        );
    }

    /// Two saves at once end with one of them whole, and no leftovers.
    #[test]
    fn saves_at_the_same_time_dont_mix() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("thing.json");
        std::thread::scope(|scope| {
            for n in 0..4u8 {
                let path = &path;
                scope.spawn(move || {
                    for _ in 0..25 {
                        // Windows refuses to replace a file that's being replaced.
                        let _ = write_atomic(path, &vec![b'a' + n; 20_000]);
                    }
                });
            }
        });
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(saved.len(), 20_000);
        assert!(saved.iter().all(|b| *b == saved[0]));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
