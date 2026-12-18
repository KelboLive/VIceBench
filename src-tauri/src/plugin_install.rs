//! One-click acquisition of the two optional companion plugins.
//!
//! The plugins (`vicehook-plugin/` and `kerosene-addon/`) ship as prebuilt
//! `.asi` files attached to every GitHub release (see
//! `.github/workflows/build-plugins.yml`). This module finds the game
//! folder, checks whether each plugin is already in place, and downloads +
//! installs a missing one straight from the latest release — no browsing
//! releases, no manual copying.
//!
//! Network work is deliberately kept off the Tauri main thread: the command
//! in `commands/settings.rs` runs it through `spawn_blocking`, and every failure
//! degrades to a clear message pointing at the manual route (the releases
//! page), never a crash.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::app::App;
use crate::config_snapshot;

/// The repo whose releases carry the prebuilt plugins.
const REPO: &str = "KelboLive/VIceBench";
/// The two release asset names (attached by `build-plugins.yml`).
const NATIVES_ASSET: &str = "ViceBenchNatives.asi";
const CONTROL_ASSET: &str = "ViceBenchControl.asi";

/// Pinned SHA-256 (lowercase hex) of each prebuilt `.asi` on the release these
/// installs pull from. Checked after download and BEFORE writing, so a corrupted
/// transfer or a swapped/replaced artifact is rejected instead of loaded into the
/// game. UPDATE THESE whenever a release ships new `.asi` builds
/// (build-plugins.yml) — a stale pin fails the install with a clear message
/// rather than silently installing the wrong bytes.
///
/// Reproducibility: both plugins build with `/Brepro` (see each build.bat)
/// against a pinned ViceHook SDK commit, so rebuilding the same sources yields
/// identical bytes. build-plugins.yml verifies the built hashes against these
/// pins on every release/dispatch run and fails loudly on a mismatch, so drift
/// is caught at build time instead of at install time.
///
/// Convergence caveat: after a build-flag or toolchain change (e.g. the first
/// `/Brepro` build), the new release's hashes differ from the pins below until
/// they are updated to the hashes the failed run prints. Until then, installs
/// from that release fail the checksum check — a safe failure, never wrong
/// bytes. Update the pins, then re-run build-plugins.yml (workflow_dispatch
/// with `release_tag` set) to re-attach the release assets.
const PINNED_SHA256: &[(&str, &str)] = &[
    (
        NATIVES_ASSET,
        "cf17a0d0c14ebc2b0e190fb1132aa8c040f2cecde9e77ce0b385561f130e820f",
    ),
    (
        CONTROL_ASSET,
        "8c82747de0609b9edae682203b8311ff423c5800d186f8826d735308ef3c6e73",
    ),
];

/// The pinned checksum for one asset, if it has one.
fn pinned_sha256(asset: &str) -> Option<&'static str> {
    PINNED_SHA256
        .iter()
        .find(|(name, _)| *name == asset)
        .map(|(_, hash)| *hash)
}

/// Lowercase hex SHA-256 of `bytes`, in the same form [`PINNED_SHA256`] pins.
fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Whether the file at `path` matches `asset`'s pinned checksum: `None` when
/// the file doesn't exist or this asset has no pin (nothing to compare);
/// `Some(true)`/`Some(false)` once a file is actually read. A read failure
/// (permissions, a lock) with a file present reads as `Some(false)` — unknown
/// health is treated as unhealthy for a status indicator, never as healthy.
fn verify_installed(path: &Path, asset: &str) -> Option<bool> {
    if !path.is_file() {
        return None;
    }
    let expected = pinned_sha256(asset)?;
    let matches = std::fs::read(path).is_ok_and(|bytes| sha256_hex(&bytes) == expected);
    Some(matches)
}

/// Total budget for one HTTP request (API lookup or asset download).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// Which companion plugin a command or install targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompanionPlugin {
    /// `ViceBenchNatives.asi` — the standalone ViceHook plugin.
    Natives,
    /// `ViceBenchControl.asi` — the Kerosene addon.
    Control,
}

impl CompanionPlugin {
    /// Parses the frontend's plugin id.
    pub fn parse(id: &str) -> Option<Self> {
        match id {
            "natives" => Some(Self::Natives),
            "control" => Some(Self::Control),
            _ => None,
        }
    }

    /// The release asset name this plugin ships as.
    fn asset(self) -> &'static str {
        match self {
            Self::Natives => NATIVES_ASSET,
            Self::Control => CONTROL_ASSET,
        }
    }
}

/// One plugin's row on the App-settings status card.
#[derive(Clone, Debug, Serialize)]
pub struct PluginRowStatus {
    /// Whether the plugin's `.asi` file is in place. Existence only — see
    /// [`Self::verified`] for whether its content is actually healthy.
    pub installed: bool,
    /// Where the `.asi` lives (or would be installed to), when known.
    pub asi_path: Option<String>,
    /// Whether the file in place matches its pinned SHA-256: `None` when
    /// nothing is installed (nothing to check) or this asset has no pin;
    /// `Some(true)`/`Some(false)` once something IS on disk. `Some(false)`
    /// means a present `.asi` is truncated or corrupted (e.g. a prior
    /// install interrupted mid-write) and the game will likely fail to load
    /// it even though [`Self::installed`] reads true.
    pub verified: Option<bool>,
}

/// Everything the App-settings "Companion plugins" card renders.
#[derive(Clone, Debug, Serialize)]
pub struct CompanionPluginStatus {
    /// The game folder, if it could be found.
    pub game_dir: Option<String>,
    /// How the game folder was found: "running process" or "launcher config".
    pub game_dir_source: Option<String>,
    pub natives: PluginRowStatus,
    pub control: PluginRowStatus,
}

/// What a successful install did, for the command to apply + notify.
pub struct InstallOutcome {
    /// The toast summary.
    pub message: String,
    /// The `vicehook_plugin_dir` to fill in (Natives only).
    pub vicehook_plugin_dir: Option<PathBuf>,
    /// The `kerosene_addon_dir` to fill in (Control only).
    pub kerosene_addon_dir: Option<PathBuf>,
}

/// Finds the game folder, in order of confidence:
///
/// 1. the running game process's own folder (the monitor's exe path) — the
///    title runs from its game folder under VODKA, and LARPCity's `larp.exe`
///    sits in the tree the mods folder lives under;
/// 2. VODKA's `launcher-config.json` `paths.gameDir` — the launcher's own
///    record of where the title lives.
///
/// `None` when neither works (game never launched, no launcher config yet) —
/// the person can still set the plugin dirs by hand in Paths.
pub fn detect_game_dir(app: &App) -> Option<(PathBuf, &'static str)> {
    if let Some(exe) = app.monitor.exe_path()
        && let Some(dir) = exe.parent()
    {
        return Some((dir.to_path_buf(), "running process"));
    }
    if let Some(root) = &app.config.vodka_root {
        let launcher_config = root.join("launcher-config.json");
        if let Some(config) = config_snapshot::read(&launcher_config)
            && let Some(dir) = config.game_dir
        {
            return Some((dir, "launcher config"));
        }
    }
    None
}

/// Local-only status for the card: where the game folder was found, and
/// whether each plugin's `.asi` is in place. No network — safe to call
/// freely.
pub fn status(app: &App) -> CompanionPluginStatus {
    let detected = detect_game_dir(app);
    let game_dir = detected.as_ref().map(|(dir, _)| dir.clone());

    // ViceBenchNatives: the `.asi` lives in the mods folder the config points
    // at — or the detected game folder's mods, when the config is unset.
    let natives_dir = app
        .config
        .vicehook_plugin_dir
        .clone()
        .or_else(|| game_dir.as_ref().map(|dir| dir.join("mods")));
    let natives = match &natives_dir {
        Some(dir) => {
            let path = dir.join(NATIVES_ASSET);
            PluginRowStatus {
                installed: path.is_file(),
                verified: verify_installed(&path, NATIVES_ASSET),
                asi_path: Some(path.display().to_string()),
            }
        }
        None => PluginRowStatus {
            installed: false,
            verified: None,
            asi_path: None,
        },
    };

    // ViceBenchControl: the `.asi` sits next to Kerosene.asi in the game's
    // mods folder. The config field is the addon's *data* folder (a different
    // path), so status is keyed off the detected game dir only.
    let control = match &game_dir {
        Some(dir) => {
            let asi = dir.join("mods").join(CONTROL_ASSET);
            PluginRowStatus {
                installed: asi.is_file(),
                verified: verify_installed(&asi, CONTROL_ASSET),
                asi_path: Some(asi.display().to_string()),
            }
        }
        None => PluginRowStatus {
            installed: false,
            verified: None,
            asi_path: None,
        },
    };

    CompanionPluginStatus {
        game_dir: game_dir.map(|dir| dir.display().to_string()),
        game_dir_source: detected.map(|(_, source)| source.to_string()),
        natives,
        control,
    }
}

/// Downloads + installs one plugin into the game's mods folder.
///
/// Returns the toast summary plus whichever config field to fill in. Every
/// failure is a `String` the command surfaces directly. Blocking network +
/// file I/O — the command runs this through `spawn_blocking`.
pub fn install(plugin: CompanionPlugin, game_dir: &Path) -> Result<InstallOutcome, String> {
    let mods_dir = game_dir.join("mods");
    let asi_path = mods_dir.join(plugin.asset());

    // 1. Find the asset on the latest release.
    let (url, tag) = latest_asset_url(plugin.asset())?;

    // 2. Download it.
    let bytes = download(&url, plugin.asset())?;

    // 3. Verify the download matches the pinned SHA-256 for this release, so a
    // corrupted transfer or a swapped artifact is never written into the game.
    if let Some(expected) = pinned_sha256(plugin.asset()) {
        let actual = sha256_hex(&bytes);
        if actual != expected {
            return Err(format!(
                "{} didn't match its pinned checksum — the download may be corrupted or the release artifact changed. Nothing was installed. Try again, or download it manually from https://github.com/{REPO}/releases",
                plugin.asset()
            ));
        }
    }

    // 4. Write it into the mods folder (created if the game never made one),
    // through store_util's shared tmp + rename helper so an interrupted
    // write (crash, disk full, power loss) can never leave a truncated
    // `.asi` at the final path — the game would try to load it and fail
    // with no clue why, and `status()` would keep reporting it as
    // installed. `write_atomic_verified` re-hashes the bytes actually on
    // disk after the write (not just the in-memory download) before the
    // rename, so a write that silently corrupted the data (a flaky disk, a
    // race with antivirus) is caught here instead of shipping a broken
    // file under the real name.
    std::fs::create_dir_all(&mods_dir)
        .map_err(|e| format!("Couldn't create {}: {e}", mods_dir.display()))?;
    let asset = plugin.asset();
    crate::store_util::write_atomic_verified(&asi_path, &bytes, |on_disk| {
        if let Some(expected) = pinned_sha256(asset)
            && sha256_hex(on_disk) != expected
        {
            anyhow::bail!(
                "{asset} didn't match its pinned checksum after being written to disk - the write may have been corrupted. Nothing was installed. Try again."
            );
        }
        Ok(())
    })
    .map_err(|e| {
        format!(
            "Couldn't install {asset} into {}: {e:#} - if 'coming soon' is running, close it first so the file isn't locked.",
            asi_path.display()
        )
    })?;

    // 5. Build the toast + the config fill-in.
    let from = match &tag {
        Some(tag) => format!(" from {tag}"),
        None => String::new(),
    };
    let outcome = match plugin {
        CompanionPlugin::Natives => InstallOutcome {
            message: format!(
                "Installed ViceBenchNatives.asi into {}{from}. Restart 'coming soon' to load it.",
                mods_dir.display()
            ),
            vicehook_plugin_dir: Some(mods_dir),
            kerosene_addon_dir: None,
        },
        CompanionPlugin::Control => {
            // The addon only loads next to Kerosene.asi; flag it when that's
            // missing so the person knows why nothing happened in-game yet.
            let kerosene_missing = !mods_dir.join("Kerosene.asi").is_file();
            let mut message = format!(
                "Installed ViceBenchControl.asi into {}{from}. Restart 'coming soon' to load it.",
                mods_dir.display()
            );
            if kerosene_missing {
                message.push_str(" Kerosene.asi wasn't found next to it — ViceBenchControl won't load until Kerosene is installed.");
            }
            InstallOutcome {
                message,
                vicehook_plugin_dir: None,
                // Kerosene's addon data folder for ViceBenchControl (its own
                // README: `mods\Kerosene\addons\<id>\`).
                kerosene_addon_dir: Some(
                    game_dir
                        .join("mods")
                        .join("Kerosene")
                        .join("addons")
                        .join("io.github.vicebench.control"),
                ),
            }
        }
    };
    Ok(outcome)
}

/// Finds the latest release's asset URL, preferring the GitHub API (which
/// also gives the release tag for the toast) and falling back to the
/// `/releases/latest/download/<name>` redirect endpoint when the API is
/// unreachable or rate-limited (unauthenticated API is 60 req/hr per IP).
fn latest_asset_url(asset: &str) -> Result<(String, Option<String>), String> {
    let agent = agent();
    let api_url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    match agent.get(&api_url).call() {
        Ok(mut response) => {
            let value: Value = response
                .body_mut()
                .read_json()
                .map_err(|e| format!("Couldn't read the latest release info: {e}"))?;
            let tag = value
                .get("tag_name")
                .and_then(Value::as_str)
                .map(str::to_string);
            match asset_url(&value, asset) {
                Some(url) => Ok((url, tag)),
                None => {
                    let where_ = match &tag {
                        Some(tag) => format!("the latest release ({tag})"),
                        None => "the latest release".to_string(),
                    };
                    Err(format!(
                        "{where_} has no {asset} attached — download it manually from https://github.com/{REPO}/releases"
                    ))
                }
            }
        }
        Err(ureq::Error::StatusCode(404)) => Err(format!(
            "no GitHub release found for {REPO} yet — nothing to download. Download the plugin manually from https://github.com/{REPO}/releases"
        )),
        // API unreachable or rate-limited: the redirect endpoint doesn't
        // share the API's rate limit, so fall back to it.
        Err(_) => Ok((
            format!("https://github.com/{REPO}/releases/latest/download/{asset}"),
            None,
        )),
    }
}

/// Pulls one asset's `browser_download_url` out of the releases API JSON.
fn asset_url(release: &Value, asset: &str) -> Option<String> {
    release
        .get("assets")
        .and_then(Value::as_array)?
        .iter()
        .find(|a| a.get("name").and_then(Value::as_str) == Some(asset))?
        .get("browser_download_url")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Downloads one asset to memory. The `.asi` files are a few hundred KB, so
/// the default 10 MB body limit is plenty; the timeout bounds a stalled
/// connection.
fn download(url: &str, asset: &str) -> Result<Vec<u8>, String> {
    let agent = agent();
    let mut response = agent.get(url).call().map_err(|e| match e {
        ureq::Error::StatusCode(404) => format!(
            "the latest release has no {asset} to download — download it manually from https://github.com/{REPO}/releases"
        ),
        other => format!("Couldn't download {asset}: {other}"),
    })?;
    response
        .body_mut()
        .read_to_vec()
        .map_err(|e| format!("Couldn't download {asset}: {e}"))
}

/// A blocking agent with one shared timeout budget per request.
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(REQUEST_TIMEOUT))
        .build()
        .new_agent()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn parse_accepts_both_ids_and_rejects_others() {
        assert_eq!(
            CompanionPlugin::parse("natives"),
            Some(CompanionPlugin::Natives)
        );
        assert_eq!(
            CompanionPlugin::parse("control"),
            Some(CompanionPlugin::Control)
        );
        assert_eq!(CompanionPlugin::parse("Natives"), None);
        assert_eq!(CompanionPlugin::parse(""), None);
    }

    /// `status()`'s health check (`verify_installed`): a missing file has
    /// nothing to verify (`None`); a file present but not matching the pin
    /// — exactly what a truncated/corrupted write (a crash mid-install,
    /// before the install path used a tmp+rename + re-hash) leaves behind —
    /// must read as `Some(false)`, not as healthy just because it exists.
    /// This is the regression guard: before the fix, `status()` only ever
    /// checked `path.is_file()`, so this exact corrupted-file case would
    /// have reported `installed: true` with no way to tell it apart from a
    /// real install.
    #[test]
    fn verify_installed_catches_a_present_but_corrupted_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(NATIVES_ASSET);

        assert_eq!(
            verify_installed(&path, NATIVES_ASSET),
            None,
            "nothing on disk yet — nothing to verify"
        );

        std::fs::write(&path, b"not the real plugin bytes").unwrap();
        assert_eq!(
            verify_installed(&path, NATIVES_ASSET),
            Some(false),
            "a present file that doesn't match the pin must read as unhealthy"
        );
    }

    #[test]
    fn asset_names_match_the_release_workflow() {
        assert_eq!(CompanionPlugin::Natives.asset(), "ViceBenchNatives.asi");
        assert_eq!(CompanionPlugin::Control.asset(), "ViceBenchControl.asi");
    }

    #[test]
    fn every_plugin_asset_has_a_lowercase_sha256_pin() -> Result<(), String> {
        for plugin in [CompanionPlugin::Natives, CompanionPlugin::Control] {
            let pin = pinned_sha256(plugin.asset())
                .ok_or_else(|| format!("{} has no pinned checksum", plugin.asset()))?;
            assert_eq!(
                pin.len(),
                64,
                "pin for {} must be 64 hex chars",
                plugin.asset()
            );
            assert!(
                pin.chars()
                    .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
                "pin for {} must be lowercase hex",
                plugin.asset()
            );
        }
        Ok(())
    }

    /// The `.asi` write must stage a temp file and atomically rename it over
    /// the target: a blocked temp write fails with the existing user-facing
    /// error and leaves a previously working `.asi` untouched, while a
    /// successful write replaces the bytes and leaves no `.tmp` sibling.
    /// Before the fix the direct `std::fs::write` ignored the blocked `.tmp`
    /// path, overwrote the old plugin and returned `Ok`.
    #[test]
    fn write_is_atomic_and_preserves_an_existing_asi_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        let asi = mods.join("ViceBenchNatives.asi");
        std::fs::write(&asi, b"old working plugin").unwrap();

        let blocker = mods.join("ViceBenchNatives.asi.tmp");
        std::fs::create_dir_all(&blocker).unwrap();
        let err = crate::store_util::write_atomic_verified(&asi, b"new plugin bytes", |_| Ok(()))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("writing") && err.contains("ViceBenchNatives.asi"),
            "unexpected error: {err}"
        );
        assert_eq!(
            std::fs::read(&asi).unwrap(),
            b"old working plugin",
            "failed write must preserve the existing .asi"
        );

        std::fs::remove_dir_all(&blocker).unwrap();
        crate::store_util::write_atomic_verified(&asi, b"new plugin bytes", |_| Ok(())).unwrap();
        assert_eq!(std::fs::read(&asi).unwrap(), b"new plugin bytes");
        assert!(!blocker.exists(), "rename must consume the temp file");
    }

    #[test]
    fn asset_url_finds_the_named_asset_and_ignores_others() {
        let release: Value = serde_json::json!({
            "tag_name": "v0.2.0",
            "assets": [
                {"name": "ViceBenchNatives.asi", "browser_download_url": "https://example.test/n.asi"},
                {"name": "ViceBenchControl.asi", "browser_download_url": "https://example.test/c.asi"},
            ],
        });
        assert_eq!(
            asset_url(&release, "ViceBenchNatives.asi").as_deref(),
            Some("https://example.test/n.asi")
        );
        assert_eq!(asset_url(&release, "Missing.asi"), None);
        assert_eq!(
            asset_url(&serde_json::json!({}), "ViceBenchNatives.asi"),
            None
        );
    }
}
