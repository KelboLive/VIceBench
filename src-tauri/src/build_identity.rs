//! Identifies *which layer build* a run was taken against, so History can
//! group and compare runs by build rather than just by date. Both layers
//! cut many releases, and the whole point of a benchmark is usually "did
//! build B help over build A" — so the identity has to be trustworthy
//! enough to answer that, not just a label the user typed and might
//! mistype or forget to update.
//!
//! Three independent signals, cheapest and most specific first:
//! 1. `git describe` in the layer's folder, if it's a source checkout (the
//!    common case for this project's own contributors).
//! 2. The running executable's BLAKE3 hash + size + modified time — true
//!    regardless of whether it's a git checkout, a downloaded release
//!    ZIP, or a CI artifact; two runs with the same hash are provably the
//!    same build, full stop.
//! 3. An optional free-text label the user can set before a run (e.g.
//!    "v0.4.0 release", "shader-branch #214"), always shown alongside
//!    the automatic identity, never instead of it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BuildIdentity {
    /// `git describe --tags --always --long --dirty` in the layer's repo,
    /// when the active layer's folder is (or is inside) a git checkout.
    /// `None` for a plain release install with no `.git` folder.
    pub git_describe: Option<String>,
    pub git_commit: Option<String>,
    pub git_dirty: bool,
    /// BLAKE3 of the target executable, hex-encoded. The one signal that
    /// always works and is always exact.
    pub exe_blake3: Option<String>,
    pub exe_size_bytes: Option<u64>,
    pub exe_modified: Option<String>,
    /// User-supplied label, purely for readability in History/Compare —
    /// never used to decide whether two runs are "the same build".
    pub label: Option<String>,
}

impl BuildIdentity {
    /// A short, human string for list rows and chips: prefers the git
    /// description, falls back to a short hash, falls back to "unknown
    /// build". The user label, if any, is prepended.
    pub fn short(&self) -> String {
        let auto = self
            .git_describe
            .clone()
            .or_else(|| {
                self.exe_blake3
                    .as_ref()
                    .map(|h| format!("exe {}", &h[..h.len().min(10)]))
            })
            .unwrap_or_else(|| "unknown build".to_string());
        match &self.label {
            Some(label) if !label.trim().is_empty() => format!("{label} ({auto})"),
            _ => auto,
        }
    }
}

fn run_git(repo: &Path, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git")
        .current_dir(repo)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Cache key: the exe's own size + mtime are enough to detect "this isn't
/// the file we hashed before" (a rebuild changes at least one of them), so
/// repeated `probe()` calls against an unchanged binary skip the read+hash
/// entirely instead of streaming it again under the state lock every time.
type ExeHashCache = HashMap<PathBuf, (u64, SystemTime, String, String)>;

fn exe_hash_cache() -> &'static Mutex<ExeHashCache> {
    static CACHE: std::sync::OnceLock<Mutex<ExeHashCache>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn hash_exe(path: &Path) -> Option<(String, u64, String)> {
    let meta = std::fs::metadata(path).ok()?;
    let size = meta.len();
    let mtime = meta.modified().ok()?;

    let cache = exe_hash_cache();
    {
        let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached_size, cached_mtime, hash, cached_modified)) = cache.get(path)
            && *cached_size == size
            && *cached_mtime == mtime
        {
            return Some((hash.clone(), *cached_size, cached_modified.clone()));
        }
    }

    // Stream the file in chunks rather than reading it whole into memory:
    // the target exe can be ~100 MB, and this runs under the global state
    // lock at run completion (`stop_benchmark` → `probe`) on a cache miss.
    // Streaming keeps the memory peak at one buffer instead of the whole
    // file, and the blake3 result is identical to `blake3::hash` over the
    // same bytes.
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = std::io::Read::read(&mut file, &mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let hash = hasher.finalize().to_hex().to_string();
    let modified = chrono::DateTime::<chrono::Local>::from(mtime).to_rfc3339();

    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
    cache.insert(
        path.to_path_buf(),
        (size, mtime, hash.clone(), modified.clone()),
    );
    Some((hash, size, modified))
}

/// Probes everything available. `layer_root` (the active runner's install
/// folder) is used both as the git repo root to check and as the base to
/// resolve `exe_relative_path` against (the target executable, typically
/// inside it or its `bin` folder). Every field degrades to `None`
/// independently — a release install with no git repo still gets a full,
/// exact exe hash.
pub fn probe(
    layer_root: Option<&Path>,
    exe_path: Option<&Path>,
    label: Option<String>,
) -> BuildIdentity {
    let (git_describe, git_commit, git_dirty) = match layer_root {
        Some(root) if root.join(".git").exists() => (
            run_git(
                root,
                &["describe", "--tags", "--always", "--long", "--dirty"],
            ),
            run_git(root, &["rev-parse", "HEAD"]),
            run_git(root, &["status", "--porcelain"]).is_some_and(|s| !s.is_empty()),
        ),
        _ => (None, None, false),
    };

    let (exe_blake3, exe_size_bytes, exe_modified) = match exe_path.and_then(hash_exe) {
        Some((hash, size, modified)) => (Some(hash), Some(size), Some(modified)),
        None => (None, None, None),
    };

    BuildIdentity {
        git_describe,
        git_commit,
        git_dirty,
        exe_blake3,
        exe_size_bytes,
        exe_modified,
        label,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::{BuildIdentity, hash_exe, probe, run_git};

    fn identity(
        git_describe: Option<&str>,
        exe_blake3: Option<&str>,
        label: Option<&str>,
    ) -> BuildIdentity {
        BuildIdentity {
            git_describe: git_describe.map(str::to_string),
            git_commit: None,
            git_dirty: false,
            exe_blake3: exe_blake3.map(str::to_string),
            exe_size_bytes: None,
            exe_modified: None,
            label: label.map(str::to_string),
        }
    }

    // ---- BuildIdentity::short -------------------------------------------

    #[test]
    fn short_prefers_the_git_description() {
        let hash64 = "a".repeat(64);
        let id = identity(Some("v0.4.0-12-gabcdef1"), Some(&hash64), None);
        assert_eq!(id.short(), "v0.4.0-12-gabcdef1");
    }

    #[test]
    fn short_falls_back_to_a_ten_char_exe_hash() {
        let hash = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let id = identity(None, Some(hash), None);
        assert_eq!(id.short(), "exe 0123456789");
    }

    #[test]
    fn short_without_any_signal_says_unknown_build() {
        let id = identity(None, None, None);
        assert_eq!(id.short(), "unknown build");
    }

    #[test]
    fn short_prepends_a_non_blank_label() {
        let id = identity(Some("v0.4.0-3-g1234567"), None, Some("nightly"));
        assert_eq!(id.short(), "nightly (v0.4.0-3-g1234567)");
    }

    #[test]
    fn short_ignores_blank_labels() {
        let with_empty = identity(None, None, Some(""));
        assert_eq!(with_empty.short(), "unknown build");
        let with_whitespace = identity(None, None, Some("   "));
        assert_eq!(with_whitespace.short(), "unknown build");
    }

    #[test]
    fn short_truncates_a_hash_shorter_than_ten_chars() {
        let id = identity(None, Some("abc12"), None);
        assert_eq!(id.short(), "exe abc12");
    }

    // ---- hash_exe ---------------------------------------------------------

    #[test]
    fn hash_exe_matches_blake3_over_the_same_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fake.exe");
        // Larger than the 64 KiB streaming buffer, so the chunked read loop
        // is exercised across several iterations.
        let bytes: Vec<u8> = (0..150_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &bytes).unwrap();

        let (hash, size, modified) = hash_exe(&path).unwrap();
        assert_eq!(hash, blake3::hash(&bytes).to_hex().to_string());
        assert_eq!(size, bytes.len() as u64);
        assert!(!modified.is_empty());
    }

    #[test]
    fn hash_exe_handles_an_empty_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("empty.exe");
        std::fs::write(&path, []).unwrap();

        let (hash, size, _) = hash_exe(&path).unwrap();
        assert_eq!(hash, blake3::hash(&[]).to_hex().to_string());
        assert_eq!(size, 0);
    }

    #[test]
    fn hash_exe_returns_none_for_a_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        assert!(hash_exe(&dir.path().join("no_such_file.exe")).is_none());
    }

    /// `hash_exe` caches by (size, mtime) so repeated `probe()` calls against
    /// an unchanged binary skip the read+hash. The cache key must still pick
    /// up a real rebuild (new content, a different size) rather than
    /// silently keep returning a stale hash for the exe's old contents.
    #[test]
    fn hash_exe_cache_detects_a_rebuilt_exe() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("game.exe");
        std::fs::write(&path, b"build one").unwrap();
        let (hash1, size1, _) = hash_exe(&path).unwrap();

        // A later rebuild overwrites the same path with different, differently
        // sized content -- the cache must not keep reporting build one's hash.
        std::fs::write(&path, b"build two has different content and length").unwrap();
        let (hash2, size2, _) = hash_exe(&path).unwrap();

        assert_ne!(
            hash1, hash2,
            "a rebuilt exe must not return the previous build's cached hash"
        );
        assert_ne!(size1, size2);
        assert_eq!(
            hash2,
            blake3::hash(b"build two has different content and length")
                .to_hex()
                .to_string()
        );
    }

    /// Hashing the same unchanged file twice must return identical results
    /// (and, equally important, must not panic/error on the cache-hit path).
    #[test]
    fn hash_exe_cache_is_stable_across_repeated_calls_on_an_unchanged_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("game.exe");
        std::fs::write(&path, b"stable content").unwrap();

        let (hash1, size1, modified1) = hash_exe(&path).unwrap();
        let (hash2, size2, modified2) = hash_exe(&path).unwrap();

        assert_eq!(hash1, hash2);
        assert_eq!(size1, size2);
        assert_eq!(modified1, modified2);
    }

    // ---- run_git ----------------------------------------------------------

    #[test]
    fn run_git_returns_none_outside_a_repository() {
        // Whether or not git is installed on this machine, a folder that is
        // not a checkout yields no output: either git exits non-zero, or the
        // command cannot spawn at all. Both paths return None.
        let dir = tempfile::tempdir().unwrap();
        assert!(
            run_git(
                dir.path(),
                &["describe", "--tags", "--always", "--long", "--dirty"]
            )
            .is_none()
        );
        assert!(run_git(dir.path(), &["rev-parse", "HEAD"]).is_none());
    }

    #[test]
    fn run_git_returns_none_when_the_directory_does_not_exist() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("no_such_dir");
        assert!(run_git(&missing, &["status", "--porcelain"]).is_none());
    }

    // ---- probe ------------------------------------------------------------

    #[test]
    fn probe_with_no_inputs_degrades_to_an_unknown_build() {
        let id = probe(None, None, None);
        assert!(id.git_describe.is_none());
        assert!(id.git_commit.is_none());
        assert!(!id.git_dirty);
        assert!(id.exe_blake3.is_none());
        assert!(id.exe_size_bytes.is_none());
        assert!(id.exe_modified.is_none());
        assert!(id.label.is_none());
        assert_eq!(id.short(), "unknown build");
    }

    #[test]
    fn probe_hashes_the_executable_when_given() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("target.exe");
        let bytes = b"deterministic test payload".to_vec();
        std::fs::write(&exe, &bytes).unwrap();

        let id = probe(None, Some(&exe), Some("nightly".to_string()));
        let expected_hash = blake3::hash(&bytes).to_hex().to_string();
        assert_eq!(id.exe_blake3.as_deref(), Some(expected_hash.as_str()));
        assert_eq!(id.exe_size_bytes, Some(bytes.len() as u64));
        assert!(id.exe_modified.is_some());
        assert_eq!(id.label.as_deref(), Some("nightly"));
        // No git signals without a repo root.
        assert!(id.git_describe.is_none());
        assert!(id.git_commit.is_none());
        assert!(!id.git_dirty);
        let hash = id.exe_blake3.clone().unwrap();
        assert_eq!(id.short(), format!("nightly (exe {})", &hash[..10]));
    }

    #[test]
    fn probe_degrades_when_the_executable_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let id = probe(None, Some(&dir.path().join("gone.exe")), None);
        assert!(id.exe_blake3.is_none());
        assert!(id.exe_size_bytes.is_none());
        assert!(id.exe_modified.is_none());
        assert_eq!(id.short(), "unknown build");
    }

    #[test]
    fn probe_skips_git_for_a_folder_without_a_dot_git() {
        let dir = tempfile::tempdir().unwrap();
        // No `.git` folder: probe must not shell out to git at all.
        let id = probe(Some(dir.path()), None, None);
        assert!(id.git_describe.is_none());
        assert!(id.git_commit.is_none());
        assert!(!id.git_dirty);
    }

    #[test]
    fn probe_treats_a_dot_git_folder_that_is_not_a_repo_as_no_git_signals() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".git")).unwrap();
        // The folder has a `.git` entry but is not a real checkout, so every
        // git call fails and each field degrades independently — whether or
        // not git is installed on this machine.
        let id = probe(Some(dir.path()), None, None);
        assert!(id.git_describe.is_none());
        assert!(id.git_commit.is_none());
        assert!(!id.git_dirty);
    }
}
