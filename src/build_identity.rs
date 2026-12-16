//! Identifies *which VODKA build* a run was taken against, so History can
//! group and compare runs by build rather than just by date. This repo
//! cuts many releases (see `CHANGELOG.md`), and the whole point of a
//! benchmark is usually "did build B help over build A" — so the
//! identity has to be trustworthy enough to answer that, not just a
//! label the user typed and might mistype or forget to update.
//!
//! Three independent signals, cheapest and most specific first:
//! 1. `git describe` in the VODKA folder, if it's a source checkout (the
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
    /// `git describe --tags --always --long --dirty` in the VODKA repo,
    /// when `vodka_root` is (or is inside) a git checkout. `None` for a
    /// plain release install with no `.git` folder.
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
            .or_else(|| self.exe_blake3.as_ref().map(|h| format!("exe {}", &h[..h.len().min(10)])))
            .unwrap_or_else(|| "unknown build".to_string());
        match &self.label {
            Some(label) if !label.trim().is_empty() => format!("{label} ({auto})"),
            _ => auto,
        }
    }

    /// Two identities are "the same build" when either their git commit
    /// matches (and neither is dirty — a dirty tree can differ from the
    /// same commit) or their exe hashes match.
    pub fn same_build(&self, other: &BuildIdentity) -> bool {
        if let (Some(a), Some(b)) = (&self.exe_blake3, &other.exe_blake3) {
            return a == b;
        }
        match (&self.git_commit, &other.git_commit) {
            (Some(a), Some(b)) => a == b && !self.git_dirty && !other.git_dirty,
            _ => false,
        }
    }
}

fn run_git(repo: &Path, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git").current_dir(repo).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn hash_exe(path: &Path) -> Option<(String, u64, String)> {
    let bytes = std::fs::read(path).ok()?;
    let size = bytes.len() as u64;
    let hash = blake3::hash(&bytes).to_hex().to_string();
    let modified = std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .map(chrono::DateTime::<chrono::Local>::from)
        .map(|t| t.to_rfc3339())
        .unwrap_or_default();
    Some((hash, size, modified))
}

/// A short, human list of commit subjects between two commits in the
/// VODKA repo, newest first — History's Compare view uses this to answer
/// "what actually changed" between two compared builds, not just "by how
/// much did it change". `None` when `repo_root` isn't a git checkout,
/// either commit is missing or unreachable from the other, or git itself
/// isn't on PATH; this is a nice-to-have shown only when available, never
/// required for Compare to work.
pub fn shortlog_between(repo_root: &Path, from_commit: &str, to_commit: &str) -> Option<Vec<String>> {
    if !repo_root.join(".git").exists() || from_commit.is_empty() || to_commit.is_empty() || from_commit == to_commit {
        return None;
    }
    let range = format!("{from_commit}..{to_commit}");
    let text = run_git(repo_root, &["log", "--oneline", "--no-decorate", &range])?;
    let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    (!lines.is_empty()).then_some(lines)
}

/// Probes everything available. `vodka_root` is used both as the git
/// repo root to check and as the base to resolve `exe_relative_path`
/// against (the target executable, typically inside it or its `bin`
/// folder). Every field degrades to `None` independently — a release
/// install with no git repo still gets a full, exact exe hash.
pub fn probe(vodka_root: Option<&Path>, exe_path: Option<&Path>, label: Option<String>) -> BuildIdentity {
    let (git_describe, git_commit, git_dirty) = match vodka_root {
        Some(root) if root.join(".git").exists() => (
            run_git(root, &["describe", "--tags", "--always", "--long", "--dirty"]),
            run_git(root, &["rev-parse", "HEAD"]),
            run_git(root, &["status", "--porcelain"]).is_some_and(|s| !s.is_empty()),
        ),
        _ => (None, None, false),
    };

    let (exe_blake3, exe_size_bytes, exe_modified) = match exe_path.and_then(hash_exe) {
        Some((hash, size, modified)) => (Some(hash), Some(size), Some(modified)),
        None => (None, None, None),
    };

    BuildIdentity { git_describe, git_commit, git_dirty, exe_blake3, exe_size_bytes, exe_modified, label }
}
