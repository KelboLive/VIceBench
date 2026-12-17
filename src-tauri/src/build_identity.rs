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

use std::path::Path;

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

fn hash_exe(path: &Path) -> Option<(String, u64, String)> {
    // Stream the file in chunks rather than reading it whole into memory:
    // the target exe can be ~100 MB, and this runs under the global state
    // lock at run completion (`stop_benchmark` → `probe`). Streaming keeps
    // the memory peak at one buffer instead of the whole file, and the
    // blake3 result is identical to `blake3::hash` over the same bytes.
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut size = 0u64;
    loop {
        let n = std::io::Read::read(&mut file, &mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        size += n as u64;
    }
    let hash = hasher.finalize().to_hex().to_string();
    let modified = std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .map(chrono::DateTime::<chrono::Local>::from)
        .map(|t| t.to_rfc3339())
        .unwrap_or_default();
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
