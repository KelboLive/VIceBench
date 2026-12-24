//! VIceBench updating itself from its GitHub releases.
//!
//! A release carries the installer and [`NOTE`]: a few lines naming the version,
//! the installer and its checksum, signed in CI with the key the companion
//! plugins are signed with (`build-app.yml`). The note is what's trusted. It says
//! which version it's for, so an older signed installer can't be passed off as a
//! new one, and the installer has to match its checksum before it's started.
//!
//! The installer runs by itself: it closes VIceBench, replaces it and starts it
//! again. That's only right for a copy the installer put there. For any other (the
//! .msi, a build of one's own), and for a release without a note, the person gets
//! the download page instead.

use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

const REPO: &str = "KelboLive/VIceBench";
/// The signed note on a release; its signature is `<NOTE>.sig`.
pub const NOTE: &str = "VIceBench-update.txt";
/// The folder an update is downloaded to starts like this.
const FOLDER: &str = "vicebench-update-";
/// Nothing that big is an installer of ours.
const MOST: u64 = 300 * 1024 * 1024;

/// A newer VIceBench than this one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AppUpdate {
    pub version: String,
    /// What's new, as written on the release.
    pub notes: String,
    /// The release's page.
    pub page: String,
    /// Whether VIceBench can install it by itself.
    pub can_install: bool,
}

/// The three numbers of a version. `None` for anything else, a pre-release too.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.trim().trim_start_matches('v').split('.');
    let mut next = || parts.next()?.parse().ok();
    let found = [next()?, next()?, next()?];
    parts.next().is_none().then_some(found)
}

/// What the latest release is to a VIceBench of version `current`: an update, or
/// nothing.
fn update_in(release: &Value, current: &str, installed: bool) -> Option<AppUpdate> {
    let text = |key: &str| release.get(key).and_then(Value::as_str).unwrap_or_default();
    let is = |key: &str| release.get(key).and_then(Value::as_bool) == Some(true);
    let version = text("tag_name").trim_start_matches('v').to_string();
    if is("draft") || is("prerelease") || numbers(&version)? <= numbers(current)? {
        return None;
    }
    let assets: Vec<&str> = release
        .get("assets")
        .and_then(Value::as_array)
        .map(|assets| {
            assets
                .iter()
                .filter_map(|asset| asset.get("name")?.as_str())
                .collect()
        })
        .unwrap_or_default();
    let has = |name: &str| assets.contains(&name);
    // A release is published before its installers are built: not one yet.
    if !assets.iter().any(|name| name.ends_with("-setup.exe")) {
        return None;
    }
    Some(AppUpdate {
        can_install: installed && has(NOTE) && has(&format!("{NOTE}.sig")),
        page: format!("https://github.com/{REPO}/releases/tag/v{version}"),
        notes: text("body").to_string(),
        version,
    })
}

/// Whether this copy was put here by the installer an update comes as: that one
/// leaves its uninstaller next to the program.
fn installed_here() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.with_file_name("uninstall.exe").is_file())
}

fn agent(patience: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(patience))
        .build()
        .new_agent()
}

/// Asks GitHub for the latest release. `None` when this is it.
pub fn check() -> Result<Option<AppUpdate>, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let failed = |e: ureq::Error| format!("Couldn't look for a new version: {e}");
    let release: Value = agent(Duration::from_secs(20))
        .get(&url)
        .header("User-Agent", "VIceBench")
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(failed)?
        .body_mut()
        .read_json()
        .map_err(failed)?;
    Ok(update_in(
        &release,
        env!("CARGO_PKG_VERSION"),
        installed_here(),
    ))
}

/// What a note says to install.
#[derive(Debug, PartialEq, Eq)]
struct Installer {
    file: String,
    sha256: String,
}

/// Reads a note whose signature has been checked. It has to be for `version`.
fn installer_in(note: &str, version: &str) -> Result<Installer, String> {
    let line = |key: &str| {
        note.lines()
            .find_map(|line| line.trim().strip_prefix(key)?.strip_prefix('='))
            .map(|value| value.trim().to_string())
            .ok_or_else(|| format!("the release's update note has no {key}"))
    };
    let of = line("version")?;
    if of != version {
        return Err(format!("the release's update note is for {of}"));
    }
    let file = line("file")?;
    let plain = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    if !file.ends_with("-setup.exe") || !file.chars().all(plain) || file.contains("..") {
        return Err("the release's update note names something that isn't an installer".into());
    }
    let sha256 = line("sha256")?.to_ascii_lowercase();
    if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("the release's update note has no usable checksum".into());
    }
    Ok(Installer { file, sha256 })
}

/// Copies `from` into `to`, telling `progress` how much has come in. The checksum
/// of all of it.
fn take(
    mut from: impl Read,
    to: &mut impl Write,
    mut progress: impl FnMut(u64),
) -> std::io::Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut done = 0u64;
    loop {
        let n = from.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        to.write_all(&buffer[..n])?;
        done += n as u64;
        progress(done);
    }
    to.flush()?;
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Downloads the installer of `version` and checks it's the one that was released.
/// `progress` gets how far along it is, from 0 to 1.
pub fn download(version: &str, mut progress: impl FnMut(f64)) -> Result<PathBuf, String> {
    if numbers(version) <= numbers(env!("CARGO_PKG_VERSION")) {
        return Err(format!("{version} isn't newer than this VIceBench"));
    }
    let failed = |e: ureq::Error| format!("Couldn't download the update: {e}");
    let base = format!("https://github.com/{REPO}/releases/download/v{version}");
    let quick = agent(Duration::from_secs(30));
    let text = |name: String| {
        quick
            .get(format!("{base}/{name}"))
            .call()
            .and_then(|mut answer| answer.body_mut().read_to_string())
            .map_err(failed)
    };
    let note = text(NOTE.to_string())?;
    let signature = text(format!("{NOTE}.sig"))?;
    crate::plugin_install::verify_signature(note.as_bytes(), signature.trim(), "the update")?;
    let installer = installer_in(&note, version)?;

    let mut answer = agent(Duration::from_secs(20 * 60))
        .get(format!("{base}/{}", installer.file))
        .call()
        .map_err(failed)?;
    let size = answer.body().content_length().unwrap_or(0);
    let folder = std::env::temp_dir().join(format!("{FOLDER}{}", std::process::id()));
    let saved = |e: std::io::Error| format!("Couldn't save the update: {e}");
    std::fs::create_dir_all(&folder).map_err(saved)?;
    let path = folder.join(&installer.file);
    let mut file = std::fs::File::create(&path).map_err(saved)?;
    let got = take(
        answer.body_mut().with_config().limit(MOST).reader(),
        &mut file,
        |done| {
            if size > 0 {
                progress((done as f64 / size as f64).min(1.0));
            }
        },
    );
    drop(file);
    let give_up = |why: String| {
        let _ = std::fs::remove_dir_all(&folder);
        Err(why)
    };
    match got {
        Err(e) => give_up(format!("The download of the update broke off: {e}")),
        Ok(sha256) if sha256 != installer.sha256 => give_up(
            "The update didn't arrive the way it was released, so it wasn't installed. Try again."
                .to_string(),
        ),
        Ok(_) => Ok(path),
    }
}

/// Starts the installer. It shows its progress, asks nothing, waits for VIceBench
/// to close and starts the new one.
pub fn start(installer: &Path) -> Result<(), String> {
    std::process::Command::new(installer)
        .args(["/P", "/R", "/UPDATE"])
        .spawn()
        .map(drop)
        .map_err(|e| format!("Couldn't start the installer: {e}"))
}

/// Removes the installers of earlier updates.
pub fn clear_leftovers() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(FOLDER) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn release(tag: &str, assets: &[&str]) -> Value {
        let assets: Vec<Value> = assets.iter().map(|name| json!({ "name": name })).collect();
        json!({ "tag_name": tag, "body": "New things", "draft": false, "prerelease": false, "assets": assets })
    }
    const ALL: &[&str] = &[
        "VIceBench_0.17.0_x64-setup.exe",
        NOTE,
        "VIceBench-update.txt.sig",
    ];

    #[test]
    fn a_newer_release_is_an_update() {
        let found = update_in(&release("v0.17.0", ALL), "0.16.0", true).unwrap();
        assert_eq!(found.version, "0.17.0");
        assert_eq!(found.notes, "New things");
        assert!(found.can_install);
        assert!(found.page.ends_with("/releases/tag/v0.17.0"));
        // By number, not by letter.
        assert!(update_in(&release("v0.10.0", ALL), "0.9.9", true).is_some());
    }

    #[test]
    fn the_same_an_older_or_an_unfinished_one_is_not() {
        for tag in ["v0.16.0", "v0.15.9", "nightly", "v0.17", "v0.17.0-beta"] {
            assert_eq!(update_in(&release(tag, ALL), "0.16.0", true), None, "{tag}");
        }
        let mut early = release("v0.17.0", ALL);
        early["prerelease"] = true.into();
        assert_eq!(update_in(&early, "0.16.0", true), None);
        // Its installers are still being built.
        assert_eq!(
            update_in(&release("v0.17.0", &[NOTE]), "0.16.0", true),
            None
        );
        assert_eq!(update_in(&json!({}), "0.16.0", true), None);
    }

    #[test]
    fn only_what_the_installer_installed_updates_by_itself() {
        let new = |assets, installed| {
            update_in(&release("v0.17.0", assets), "0.16.0", installed)
                .unwrap()
                .can_install
        };
        assert!(!new(ALL, false));
        assert!(!new(&ALL[..1], true), "nothing signed to check it against");
        assert!(!new(&ALL[..2], true), "no signature");
    }

    #[test]
    fn a_note_names_the_installer_of_its_own_version() {
        let sum = "ab".repeat(32);
        let note = |version: &str, file: &str, sha: &str| {
            format!("version={version}\nfile={file}\nsha256={sha}\n")
        };
        let good = "VIceBench_0.17.0_x64-setup.exe";
        assert_eq!(
            installer_in(&note("0.17.0", good, &sum), "0.17.0").unwrap(),
            Installer {
                file: good.into(),
                sha256: sum.clone()
            }
        );
        // An older note, on a newer release.
        assert!(installer_in(&note("0.16.0", good, &sum), "0.17.0").is_err());
        for file in [
            "../evil-setup.exe",
            "a/b-setup.exe",
            "notes.txt",
            "a..b-setup.exe",
        ] {
            assert!(
                installer_in(&note("0.17.0", file, &sum), "0.17.0").is_err(),
                "{file}"
            );
        }
        assert!(installer_in(&note("0.17.0", good, "abc"), "0.17.0").is_err());
        assert!(installer_in("", "0.17.0").is_err());
    }

    #[test]
    fn taking_it_in_counts_and_sums_it() {
        let bytes = vec![7u8; 200_000];
        let (mut out, mut seen) = (Vec::new(), Vec::new());
        let sum = take(&bytes[..], &mut out, |done| seen.push(done)).unwrap();
        assert_eq!(out, bytes);
        assert_eq!(sum, crate::plugin_install::sha256_hex(&bytes));
        assert_eq!(seen.last(), Some(&200_000));
        assert!(seen.len() > 1);
    }

    #[test]
    fn a_note_not_signed_by_us_is_refused() {
        let note = b"version=0.17.0";
        assert!(crate::plugin_install::verify_signature(note, &"00".repeat(64), "x").is_err());
        assert!(crate::plugin_install::verify_signature(note, "nonsense", "x").is_err());
    }

    /// This version can never be replaced with itself or one before it, whatever
    /// asks for it.
    #[test]
    fn it_never_goes_back() {
        assert!(download(env!("CARGO_PKG_VERSION"), |_| {}).is_err());
        assert!(download("0.0.1", |_| {}).is_err());
        assert!(download("nonsense", |_| {}).is_err());
    }
}
