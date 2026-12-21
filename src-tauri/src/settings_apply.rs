//! How a run applies the creator's settings picture without permanently
//! overwriting the runner's own `settings.ini`.
//!
//! The scene creator's effective settings travel inside the scene file
//! ([`crate::input_macro::CreatorSettings`]); this module is the apply half:
//! given those values it makes the layer resolve exactly them for one run,
//! then leaves the runner's file exactly as it was. Two mechanisms, one per
//! shape of install:
//!
//! - **larp-more-better** — [`prepare_data_root_copy`]: the layer's launcher
//!   accepts `-DataRoot <folder>`, which reads the game's saves and settings
//!   from `<folder>\data` in place of the install's own `data\`, and never
//!   writes back to the install. ViceBench copies the runner's `data\` into
//!   a throwaway folder and applies the creator's picture into the copy's
//!   `settings.ini`; the run launches with `-DataRoot` pointing at the
//!   folder. The install is never touched, so there is nothing to restore.
//! - **VODKA / LARPCity** — [`begin_swap`] / [`end_swap`]: those launchers
//!   read the settings file from a fixed path and cannot be pointed
//!   elsewhere, so the swap is transient. The runner's file is backed up
//!   beside itself, the creator's picture is written into the real path for
//!   the run, and the backup is moved back afterwards. A marker file beside
//!   the settings file records that a swap is in flight, so a crash between
//!   the swap and the restore is recoverable at the next startup
//!   ([`recover_pending_swap`]) instead of leaving the creator's picture
//!   behind as a permanent override.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::{
    runner::{LayerId, contracts},
    settings_ini::{self, Values},
};

/// The backup file beside `settings.ini` that [`begin_swap`] copies the
/// runner's file into before applying the creator's picture, and [`end_swap`]
/// / [`recover_pending_swap`] move back over it. `pub(crate)`: every non-test
/// caller is inside this module; the tests assert on it via `super::`.
pub(crate) fn backup_path(ini: &Path) -> PathBuf {
    ini.with_extension("ini.vicebench-backup")
}

/// The marker file beside `settings.ini` that [`begin_swap`] plants while a
/// swap is in flight: its existence is the record that the real path carries
/// the creator's picture and the backup is waiting to be restored. Its
/// content is only a timestamp, for diagnosing how long a swap has been
/// pending. `pub(crate)`: every non-test caller is inside this module; the
/// tests assert on it via `super::`.
pub(crate) fn marker_path(ini: &Path) -> PathBuf {
    ini.with_extension("ini.vicebench-swap")
}

/// Begins a transient swap for VODKA / LARPCity: backs the runner's file up
/// beside itself, plants the marker, and writes the creator's picture into
/// the real path so the layer resolves exactly those values for the run.
/// [`end_swap`] — or [`recover_pending_swap`], after a crash between the two
/// — puts the runner's file back.
///
/// The backup is copied before the marker is planted, so a marker with no
/// backup beside it always means the settings file did not exist when the
/// swap began; that is what makes recovery unambiguous (see [`restore`]). If
/// applying the picture fails, the swap is undone here; if the undo itself
/// fails, the marker stays and the next startup's recovery finishes the job.
pub fn begin_swap(runner: LayerId, ini: &Path, values: &Values) -> Result<()> {
    let marker = marker_path(ini);
    if marker.exists() {
        bail!(
            "a settings swap is already in progress ({} exists): a previous \
             run did not restore the settings file. Restart ViceBench so \
             crash recovery runs first",
            marker.display()
        );
    }

    let backup = backup_path(ini);
    if ini.is_file() {
        std::fs::copy(ini, &backup)
            .with_context(|| format!("backing up {} to {}", ini.display(), backup.display()))?;
    }
    // The settings file's directory may not exist yet (a fresh install the
    // game has never run); the picture write creates it too, so the marker
    // needs the same treatment.
    if let Some(parent) = marker.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating {}", parent.display()))?;
    }
    std::fs::write(&marker, format!("{}\n", chrono::Local::now().to_rfc3339()))
        .with_context(|| format!("planting swap marker {}", marker.display()))?;

    if let Err(e) = settings_ini::apply_creator(runner, ini, values) {
        // Undo the swap so the runner's file is back to its original state.
        // If the undo fails, the marker stays and startup recovery covers it
        // — but log it, so the export shows the file may sit in the swapped
        // state until the next startup.
        if let Err(undo) = restore(ini) {
            crate::error_log::record(
                crate::error_log::LogLevel::Error,
                "settings_apply",
                format!(
                    "undoing a failed settings swap also failed ({undo:#}) — the swap marker stays; startup recovery will finish the job"
                ),
            );
        }
        return Err(e);
    }
    Ok(())
}

/// Ends a transient swap: moves the backup back over the settings file (or
/// removes the file when no backup exists — it was absent when the swap
/// began), leaving the runner's file exactly as it was before [`begin_swap`].
/// Idempotent: with no marker in flight, it does nothing.
pub fn end_swap(ini: &Path) -> Result<()> {
    let marker = marker_path(ini);
    if !marker.exists() {
        return Ok(());
    }
    restore(ini)?;
    std::fs::remove_file(&marker)
        .with_context(|| format!("removing swap marker {}", marker.display()))?;
    Ok(())
}

/// Crash recovery at startup: if a marker is in flight beside `ini`, the
/// previous run died between the swap and the restore. Puts the runner's
/// file back and clears the marker, returning whether anything was pending.
/// With no marker, this is a no-op.
pub fn recover_pending_swap(ini: &Path) -> Result<bool> {
    let marker = marker_path(ini);
    if !marker.exists() {
        return Ok(false);
    }
    restore(ini)?;
    std::fs::remove_file(&marker)
        .with_context(|| format!("removing swap marker {}", marker.display()))?;
    Ok(true)
}

/// Moves the backup back over the settings file — or removes the file when
/// no backup exists. A marker with no backup means the settings file was
/// absent when the swap began (the backup is copied before the marker is
/// planted), so anything at the path now came from the interrupted swap and
/// removing it restores the pre-swap state.
fn restore(ini: &Path) -> Result<()> {
    let backup = backup_path(ini);
    if backup.exists() {
        std::fs::rename(&backup, ini)
            .with_context(|| format!("restoring {} from {}", ini.display(), backup.display()))?;
    } else if ini.exists() {
        std::fs::remove_file(ini).with_context(|| format!("removing {}", ini.display()))?;
    }
    Ok(())
}

/// Builds the `-DataRoot` copy for a run under a layer whose
/// [`LaunchSpec::data_root`](crate::runner::LaunchSpec::data_root) is set
/// (larp-more-better today): copies the runner's `data\` folder into
/// `<dest>\data\` and applies the creator's picture into the copy's
/// `settings.ini`, returning that file's path. The runner's install is
/// never touched — the run launches with `-DataRoot <dest>`, and the
/// game's saves and settings writes land in the copy, which is thrown away
/// afterwards.
///
/// A runner with no `data\` yet (a fresh install the game has never run)
/// gets the placeholder title directory, matching what
/// [`LayerId::resolve_settings_ini`] falls back to; a leftover `<dest>\data`
/// from an earlier interrupted run is replaced with a fresh copy.
pub fn prepare_data_root_copy(
    runner: LayerId,
    runner_root: &Path,
    dest: &Path,
    values: &Values,
) -> Result<PathBuf> {
    let src = runner_root.join(contracts::DATA_DIR);
    let dst = dest.join(contracts::DATA_DIR);
    if dst.exists() {
        std::fs::remove_dir_all(&dst)
            .with_context(|| format!("clearing leftover {}", dst.display()))?;
    }
    if src.is_dir() {
        copy_tree(&src, &dst)?;
    } else {
        std::fs::create_dir_all(dst.join(contracts::PLACEHOLDER_TITLE_ID))
            .with_context(|| format!("creating placeholder title dir under {}", dst.display()))?;
    }

    let ini = runner
        .resolve_settings_ini(dest)
        .with_context(|| format!("resolving the settings.ini under {}", dest.display()))?;
    settings_ini::apply_creator(runner, &ini, values)?;
    Ok(ini)
}

/// How many directory levels [`copy_tree`] descends before refusing to go
/// deeper — a backstop against a pathological symlink or junction loop (a
/// directory under a runner's `data\` pointing back into its own ancestry)
/// recursing until the stack overflows or the disk fills. No real `data\`
/// folder nests anywhere near this deep.
const COPY_TREE_MAX_DEPTH: usize = 64;

/// Recursively copies `src` into `dst`, creating `dst` as needed: directory
/// structure is preserved, files are copied as-is. Symlinks are followed
/// (their targets' contents are copied), which is all the data folder needs.
fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    copy_tree_at_depth(src, dst, 0)
}

fn copy_tree_at_depth(src: &Path, dst: &Path, depth: usize) -> Result<()> {
    if depth > COPY_TREE_MAX_DEPTH {
        bail!(
            "{} is nested more than {COPY_TREE_MAX_DEPTH} levels deep — refusing to copy \
             further (a symlink or junction loop?)",
            src.display()
        );
    }
    std::fs::create_dir_all(dst).with_context(|| format!("creating {}", dst.display()))?;
    for entry in std::fs::read_dir(src).with_context(|| format!("reading {}", src.display()))? {
        let entry = entry.with_context(|| format!("reading an entry of {}", src.display()))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry
            .file_type()
            .with_context(|| format!("inspecting {}", from.display()))?
            .is_dir()
        {
            copy_tree_at_depth(&from, &to, depth + 1)?;
        } else {
            std::fs::copy(&from, &to)
                .with_context(|| format!("copying {} to {}", from.display(), to.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn creator_values() -> Values {
        let mut values = Values::new();
        values.insert("hdr".into(), "on".into());
        values
    }

    #[test]
    fn begin_swap_backs_up_the_runner_file_and_applies_the_creator_picture() {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir.path().join("settings.ini");
        std::fs::write(&ini, "hdr=off\r\n").unwrap();

        begin_swap(LayerId::VODKA, &ini, &creator_values()).unwrap();

        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=on\r\n");
        assert_eq!(
            std::fs::read_to_string(backup_path(&ini)).unwrap(),
            "hdr=off\r\n"
        );
        assert!(marker_path(&ini).exists());
    }

    /// A fresh install the game has never run: the settings file's directory
    /// doesn't exist yet. The swap creates it (the picture write would too),
    /// and the restore removes the file again — no backup was ever planted.
    #[test]
    fn begin_swap_creates_a_missing_settings_directory() {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir
            .path()
            .join("game")
            .join("data")
            .join("7952987A")
            .join("settings.ini");

        begin_swap(LayerId::VODKA, &ini, &creator_values()).unwrap();

        assert!(ini.is_file());
        assert!(marker_path(&ini).exists());
        assert!(!backup_path(&ini).exists());

        end_swap(&ini).unwrap();
        assert!(!ini.exists());
        assert!(!marker_path(&ini).exists());
    }

    #[test]
    fn end_swap_restores_the_runner_file_and_clears_the_marker() {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir.path().join("settings.ini");
        std::fs::write(&ini, "hdr=off\r\n").unwrap();

        begin_swap(LayerId::VODKA, &ini, &creator_values()).unwrap();
        end_swap(&ini).unwrap();

        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
        assert!(!backup_path(&ini).exists());
        assert!(!marker_path(&ini).exists());
    }

    #[test]
    fn end_swap_without_a_swap_in_flight_is_a_noop() {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir.path().join("settings.ini");
        std::fs::write(&ini, "hdr=off\r\n").unwrap();

        end_swap(&ini).unwrap();

        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
        assert!(!marker_path(&ini).exists());
    }

    #[test]
    fn recover_pending_swap_restores_after_a_crash_between_swap_and_restore() {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir.path().join("settings.ini");
        std::fs::write(&ini, "hdr=off\r\n").unwrap();

        // begin_swap ran, then the app died before end_swap: the marker is
        // in flight with the creator's picture on the real path.
        begin_swap(LayerId::VODKA, &ini, &creator_values()).unwrap();

        assert!(recover_pending_swap(&ini).unwrap());
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
        assert!(!backup_path(&ini).exists());
        assert!(!marker_path(&ini).exists());
    }

    #[test]
    fn recover_pending_swap_without_a_marker_is_a_noop() {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir.path().join("settings.ini");
        std::fs::write(&ini, "hdr=off\r\n").unwrap();

        assert!(!recover_pending_swap(&ini).unwrap());
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
    }

    #[test]
    fn begin_swap_refuses_while_a_swap_is_pending() {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir.path().join("settings.ini");
        std::fs::write(&ini, "hdr=off\r\n").unwrap();

        begin_swap(LayerId::VODKA, &ini, &creator_values()).unwrap();

        let err = begin_swap(LayerId::VODKA, &ini, &creator_values()).unwrap_err();
        assert!(
            err.to_string().contains("already in progress"),
            "expected the pending-swap refusal, got: {err:#}"
        );
        // The pending swap is untouched: the creator's picture is still on
        // the real path, waiting for recovery.
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=on\r\n");
    }

    #[test]
    fn a_swap_restores_a_file_that_did_not_exist_before_it() {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir.path().join("settings.ini"); // never created

        begin_swap(LayerId::VODKA, &ini, &creator_values()).unwrap();
        assert!(ini.is_file());
        assert!(
            !backup_path(&ini).exists(),
            "no backup: the file was absent"
        );

        end_swap(&ini).unwrap();
        assert!(!ini.exists(), "restored to the pre-swap state: no file");
        assert!(!marker_path(&ini).exists());
    }

    #[test]
    fn recovery_removes_a_file_created_by_an_interrupted_swap() {
        let dir = tempfile::tempdir().unwrap();
        let ini = dir.path().join("settings.ini"); // never created

        begin_swap(LayerId::VODKA, &ini, &creator_values()).unwrap();

        assert!(recover_pending_swap(&ini).unwrap());
        assert!(!ini.exists());
        assert!(!marker_path(&ini).exists());
    }

    #[test]
    fn prepare_data_root_copy_copies_the_data_folder_and_applies_into_the_copy() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("install");
        let title = root.join("data").join("abcd1234");
        std::fs::create_dir_all(title.join("saves")).unwrap();
        std::fs::write(title.join("settings.ini"), "hdr=off\r\n").unwrap();
        std::fs::write(title.join("saves").join("slot1.bin"), "save").unwrap();

        let dest = dir.path().join("dataroot");
        let ini =
            prepare_data_root_copy(LayerId::LARP_MORE_BETTER, &root, &dest, &creator_values())
                .unwrap();

        assert_eq!(ini, dest.join("data").join("abcd1234").join("settings.ini"));
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=on\r\n");
        assert_eq!(
            std::fs::read_to_string(
                dest.join("data")
                    .join("abcd1234")
                    .join("saves")
                    .join("slot1.bin")
            )
            .unwrap(),
            "save"
        );
        // The install is untouched: the runner's own picture is intact.
        assert_eq!(
            std::fs::read_to_string(title.join("settings.ini")).unwrap(),
            "hdr=off\r\n"
        );
    }

    #[test]
    fn prepare_data_root_copy_handles_a_missing_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("install"); // fresh install, no data\ yet
        let dest = dir.path().join("dataroot");

        let ini =
            prepare_data_root_copy(LayerId::LARP_MORE_BETTER, &root, &dest, &creator_values())
                .unwrap();

        assert_eq!(ini, dest.join("data").join("00000000").join("settings.ini"));
        assert_eq!(
            std::fs::read_to_string(&ini).unwrap(),
            "[ViceBench]\r\nhdr=on\r\n"
        );
    }

    /// A symlink loop under the runner's `data\` (a directory containing a
    /// symlink back to one of its own ancestors) must fail cleanly — an
    /// `Err`, not a stack overflow or an unbounded copy — whether the loop is
    /// caught by the depth guard or (as on this platform, where
    /// `DirEntry::file_type` doesn't follow a symlink, so `std::fs::copy`
    /// refuses the non-regular-file source) by the plain file-type mismatch.
    /// Unix-only: the shipped binary is Windows-only, but the guard logic
    /// itself is platform-agnostic, and a real symlink loop is only free to
    /// create here.
    #[cfg(unix)]
    #[test]
    fn prepare_data_root_copy_fails_cleanly_on_a_symlink_loop() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("install");
        let title = root.join("data").join("abcd1234");
        std::fs::create_dir_all(&title).unwrap();
        std::fs::write(title.join("settings.ini"), "hdr=off\r\n").unwrap();
        // A symlink inside the title dir pointing back at the title dir
        // itself — following it forever would recurse without bound.
        std::os::unix::fs::symlink(&title, title.join("loop")).unwrap();

        let dest = dir.path().join("dataroot");
        let result =
            prepare_data_root_copy(LayerId::LARP_MORE_BETTER, &root, &dest, &creator_values());
        assert!(
            result.is_err(),
            "a symlink loop must fail cleanly, not hang or panic"
        );
    }

    /// Pins the depth guard itself, independent of symlink/platform
    /// behavior: a directory tree nested past [`COPY_TREE_MAX_DEPTH`] is
    /// refused with a clear error instead of recursing further.
    #[test]
    fn copy_tree_refuses_to_descend_past_the_depth_guard() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        let mut deepest = src.clone();
        for i in 0..(COPY_TREE_MAX_DEPTH + 5) {
            deepest = deepest.join(format!("d{i}"));
        }
        std::fs::create_dir_all(&deepest).unwrap();
        std::fs::write(deepest.join("file.txt"), "leaf").unwrap();

        let dst = dir.path().join("dst");
        let err = copy_tree(&src, &dst).unwrap_err();
        assert!(
            err.to_string().contains("nested more than"),
            "expected the depth-guard refusal, got: {err:#}"
        );
    }

    #[test]
    fn prepare_data_root_copy_replaces_a_leftover_dest() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("install");
        let title = root.join("data").join("abcd1234");
        std::fs::create_dir_all(&title).unwrap();
        std::fs::write(title.join("settings.ini"), "hdr=off\r\n").unwrap();

        // A leftover from an earlier interrupted run: a stale picture plus a
        // stray file that must not survive into the fresh copy.
        let dest = dir.path().join("dataroot");
        let stale = dest.join("data").join("abcd1234");
        std::fs::create_dir_all(&stale).unwrap();
        std::fs::write(stale.join("settings.ini"), "hdr=stale\r\n").unwrap();
        std::fs::write(stale.join("stray.txt"), "leftover").unwrap();

        let ini =
            prepare_data_root_copy(LayerId::LARP_MORE_BETTER, &root, &dest, &creator_values())
                .unwrap();

        assert_eq!(ini, dest.join("data").join("abcd1234").join("settings.ini"));
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=on\r\n");
        assert!(!stale.join("stray.txt").exists());
    }
}
