//! One-click acquisition of PresentMon itself.
//!
//! [`crate::presentmon::find_presentmon`]'s own doc calls its auto-detection
//! "the most fragile of the startup auto-detections" — PresentMon is a
//! separate tool with no registry footprint, so today it has to be installed
//! by hand before VIceBench can see it. This module downloads Intel's
//! pinned, versioned release of the console application and installs it next
//! to the VIceBench executable, mirroring [`crate::plugin_install`] and
//! [`crate::kerosene_install`]'s download-and-install pattern.
//!
//! Authenticity anchor: PresentMon's GitHub releases ship no `.sig` or
//! `SHA256SUMS` asset (checked against the v2.6.0 release), so — like
//! Kerosene — the SHA-256 [`PRESENTMON_PINNED_SHA256`] pin IS the anchor,
//! checked before anything is written. The version is pinned too (not
//! "latest"), so the pin always matches the bytes the URL serves; a future
//! PresentMon release simply isn't installed by this build until the pin is
//! updated.
//!
//! Network + file work is deliberately kept off the Tauri main thread: the
//! command in `commands/settings.rs` runs it through `spawn_blocking`, and
//! every failure degrades to a clear message pointing at the manual route
//! (App Settings' own path field, or the releases page), never a crash.

use std::path::PathBuf;

use serde::Serialize;

/// The repo whose releases carry the PresentMon console application.
const PRESENTMON_REPO: &str = "GameTechDev/PresentMon";
/// The pinned release tag. Pinned (not "latest") so the SHA-256 pin below
/// always matches the bytes this URL serves.
const PRESENTMON_TAG: &str = "v2.6.0";
/// The console-application asset for this tag (see
/// `README-ConsoleApplication.md` in the PresentMon repo — the GUI's own
/// "PresentMon Capture Application" is a separate, service-backed thing;
/// this is the standalone CLI binary VIceBench drives as a child process).
const PRESENTMON_ASSET: &str = "PresentMon-2.6.0-x64.exe";
/// Pinned SHA-256 (lowercase hex) of the asset above, verified against two
/// independent downloads of the published release asset (the release ships
/// no signature or checksum file to cross-check against — see the module
/// doc). UPDATE this whenever [`PRESENTMON_TAG`] moves to a new release — a
/// stale pin fails the install with a clear message rather than silently
/// installing wrong bytes.
const PRESENTMON_PINNED_SHA256: &str =
    "b2a706bc6ad475749e3b7e3409263aa1e6906d45bdcf993f6dbc0f660188f1af";
/// Generous read cap for the download. The pinned exe is under 1 MB; this
/// leaves ample headroom and documents intent rather than leaning on ureq's
/// 10 MB default.
const PRESENTMON_MAX_BYTES: u64 = 16 * 1024 * 1024;

/// The exe name VIceBench writes the download under, regardless of the
/// version-stamped asset name — [`crate::presentmon::find_presentmon`] and
/// the command template's `{exe}` both expect a plain `PresentMon.exe`.
const PRESENTMON_EXE_NAME: &str = "PresentMon.exe";

/// The pinned download URL for the console-application asset.
fn download_url() -> String {
    format!(
        "https://github.com/{PRESENTMON_REPO}/releases/download/{PRESENTMON_TAG}/{PRESENTMON_ASSET}"
    )
}

/// The folder this module installs PresentMon into: a `presentmon` folder
/// beside the VIceBench executable — portable, like `vicebench-config.json`
/// and the rest of [`crate::app_config`]'s layout, with nothing written to
/// the registry or `%APPDATA%`.
fn install_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("presentmon")))
        .unwrap_or_else(|| PathBuf::from("presentmon"))
}

/// Where this module would install (or has installed) `PresentMon.exe`.
pub fn target_exe_path() -> PathBuf {
    install_dir().join(PRESENTMON_EXE_NAME)
}

/// Everything the App-settings "Companion plugins" PresentMon row renders.
#[derive(Clone, Debug, Serialize)]
pub struct PresentMonStatus {
    /// Whether a usable PresentMon executable is in place — either the
    /// configured [`crate::app_config::AppConfig::presentmon_exe`], one found
    /// by [`crate::presentmon::find_presentmon`]'s own PATH/Program-Files
    /// search, or this module's own install target.
    pub installed: bool,
    /// The executable's path: the one in place, or — when none is — where
    /// installing would put it.
    pub exe_path: Option<String>,
}

/// Local-only status for the row: whether PresentMon is already usable (by
/// any of the ways VIceBench can find it) and where. No network — safe to
/// call freely.
pub fn status(configured: Option<&std::path::Path>) -> PresentMonStatus {
    if let Some(configured) = configured
        && configured.is_file()
    {
        return PresentMonStatus {
            installed: true,
            exe_path: Some(configured.display().to_string()),
        };
    }
    if let Some(found) = crate::presentmon::find_presentmon() {
        return PresentMonStatus {
            installed: true,
            exe_path: Some(found.display().to_string()),
        };
    }
    let target = target_exe_path();
    PresentMonStatus {
        installed: target.is_file(),
        exe_path: Some(target.display().to_string()),
    }
}

/// What a successful install did, for the command to apply + notify.
pub struct PresentMonInstallOutcome {
    /// The toast summary.
    pub message: String,
    /// The `presentmon_exe` config field to fill in.
    pub exe_path: PathBuf,
}

/// Downloads + installs the pinned PresentMon console application beside the
/// VIceBench executable. Every failure is a `String` the command surfaces
/// directly. Blocking network + file I/O — the command runs this through
/// `spawn_blocking`.
///
/// The pin is checked BEFORE anything is written, so a corrupted download
/// never touches the disk. The file is then written through `store_util`'s
/// tmp + rename helper, so an interrupted write can't leave a truncated exe
/// at the final path.
pub fn install() -> Result<PresentMonInstallOutcome, String> {
    // 1. Download the pinned exe.
    let bytes = download()?;

    // 2. Verify authenticity. This release carries no signature or checksum
    // file (see the module doc), so the SHA-256 pin is the anchor — checked
    // before anything is written.
    let actual = crate::plugin_install::sha256_hex(&bytes);
    if actual != PRESENTMON_PINNED_SHA256 {
        return Err(format!(
            "PresentMon {PRESENTMON_TAG} didn't match its pinned checksum — the download may be corrupted or the release artifact changed. Nothing was installed. Try again, or download it manually from https://github.com/{PRESENTMON_REPO}/releases"
        ));
    }

    // 3. Write it beside the executable, through store_util's shared tmp +
    // rename helper so an interrupted write (crash, disk full, power loss)
    // can never leave a truncated exe at the final path.
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    let exe_path = dir.join(PRESENTMON_EXE_NAME);
    crate::store_util::write_atomic(&exe_path, &bytes).map_err(|e| {
        format!(
            "Couldn't install PresentMon.exe into {}: {e:#} - if a benchmark is running, close it first so the file isn't locked.",
            dir.display()
        )
    })?;

    Ok(PresentMonInstallOutcome {
        message: format!(
            "Installed PresentMon {PRESENTMON_TAG} into {}.",
            exe_path.display()
        ),
        exe_path,
    })
}

/// Downloads the pinned console-application exe to memory.
fn download() -> Result<Vec<u8>, String> {
    let url = download_url();
    let agent = crate::plugin_install::agent();
    let mut response = agent.get(&url).call().map_err(|e| match e {
        ureq::Error::StatusCode(404) => format!(
            "PresentMon {PRESENTMON_TAG} isn't on GitHub anymore — nothing to download. Download it manually from https://github.com/{PRESENTMON_REPO}/releases"
        ),
        other => format!("Couldn't download PresentMon: {other}"),
    })?;
    response
        .body_mut()
        .with_config()
        .limit(PRESENTMON_MAX_BYTES)
        .read_to_vec()
        .map_err(|e| format!("Couldn't download PresentMon: {e}"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// The pin constant must be well-formed lowercase hex, or every download
    /// would fail verification with a confusing message. Typo guard on the pin.
    #[test]
    fn the_pinned_checksum_is_well_formed() {
        assert_eq!(
            PRESENTMON_PINNED_SHA256.len(),
            64,
            "the pin must be 64 hex chars"
        );
        assert!(
            PRESENTMON_PINNED_SHA256
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "the pin must be lowercase hex"
        );
    }

    /// The download URL must point at the pinned tag + asset, so the bytes
    /// the pin describes are the bytes the URL serves.
    #[test]
    fn the_download_url_matches_the_pinned_tag_and_asset() {
        let url = download_url();
        assert!(url.contains(PRESENTMON_TAG), "unexpected url: {url}");
        assert!(url.ends_with(PRESENTMON_ASSET), "unexpected url: {url}");
        assert!(url.contains(PRESENTMON_REPO), "unexpected url: {url}");
    }

    /// With nothing configured and nothing found on PATH / Program Files (the
    /// case in a CI/test environment), `status()` must report the module's
    /// own install target rather than panicking or reporting a bogus path.
    #[test]
    fn status_falls_back_to_the_install_target_when_nothing_is_found() {
        let status = status(None);
        assert!(!status.installed, "no PresentMon.exe exists in a test run");
        let path = status.exe_path.expect("a target path is always reported");
        assert!(path.ends_with("PresentMon.exe"), "unexpected path: {path}");
    }

    /// A configured path that doesn't exist must NOT be reported as
    /// installed — `is_file()` is the health check, not "something is set".
    #[test]
    fn status_rejects_a_configured_path_that_does_not_exist() {
        let bogus = std::path::Path::new("Z:\\does\\not\\exist\\PresentMon.exe");
        let status = status(Some(bogus));
        assert!(!status.installed);
    }

    /// A configured path that DOES exist must be reported as installed, at
    /// that exact path — the strongest source, checked before any fallback.
    #[test]
    fn status_accepts_an_existing_configured_path() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("PresentMon.exe");
        std::fs::write(&exe, b"not a real exe, just needs to exist").unwrap();
        let status = status(Some(&exe));
        assert!(status.installed);
        assert_eq!(
            status.exe_path.as_deref(),
            Some(exe.display().to_string()).as_deref()
        );
    }
}
