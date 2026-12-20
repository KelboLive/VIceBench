//! One-click acquisition of Kerosene — the mod menu vehicle spawning needs.
//!
//! VIceBench's vehicle capture/respawn rides Kerosene's own Vehicle Spawner
//! (see [`crate::kerosene_addon_plugin`]), so the game has to actually have
//! Kerosene loaded. This module downloads the pinned Kerosene release zip and
//! installs it where the layer in effect loads native mods from — the folder
//! beside `vodka.exe` for VODKA (its `apps/larp/src/mods.rs` `mod_dirs()` only
//! ever reads `LARP_MODS_DIR` and the exe-adjacent `mods`, never the game
//! folder's), resolved by [`crate::plugin_install::native_mods_dir`].
//!
//! Authenticity anchor: Kerosene's releases ship a `SHA256SUMS` file but no
//! ed25519 `.sig` assets, so unlike VIceBench's own plugins (which verify a CI
//! signature) the SHA-256 [`KEROSENE_PINNED_SHA256`] pin IS the anchor. The pin
//! was verified three ways against the v0.14.0-alpha larp asset — the GitHub
//! API `digest`, the release's own `SHA256SUMS` file, and a local download — so
//! a corrupted transfer or a swapped artifact is rejected before anything is
//! written. The version is pinned too (not "latest"), so the pin always matches
//! the bytes the URL serves; a future Kerosene release simply isn't installed by
//! this build until the pin is updated.
//!
//! Network + file work is deliberately kept off the Tauri main thread: the
//! command in `commands/settings.rs` runs it through `spawn_blocking`, and every
//! failure degrades to a clear message pointing at the manual route (the
//! releases page), never a crash.

use std::io::Read;
use std::path::Path;

use serde::Serialize;
use zip::ZipArchive;

use crate::app::App;
use crate::plugin_install;

/// The Kerosene repo whose releases carry the mod menu.
const KEROSENE_REPO: &str = "ACDevkit/Kerosene";
/// The pinned release tag. Pinned (not "latest") so the SHA-256 pin below always
/// matches the bytes this URL serves.
const KEROSENE_TAG: &str = "v0.14.0-alpha";
/// The larp zip asset for this tag — the build that covers larp/CNF and its
/// forks (GIMZZY, larp-amd, larp-more-better, Nerr, Vodka, vodka-rdna, MiniXS,
/// bandaid, SHADDER).
const KEROSENE_ASSET: &str = "Kerosene-0.14.0-alpha-larp.zip";
/// Pinned SHA-256 (lowercase hex) of the larp zip above, verified against the
/// GitHub API `digest`, the release's `SHA256SUMS`, and a local download. UPDATE
/// this whenever the pinned tag moves to a new release — a stale pin fails the
/// install with a clear message rather than silently installing wrong bytes.
const KEROSENE_PINNED_SHA256: &str =
    "96670568da388bc843266c3d0da31a5c756065734b75f6f12d9f8e829375ec5a";
/// Generous read cap for the download. The pinned zip is ~10.2 MB; this leaves
/// headroom and documents intent rather than leaning on ureq's 10 MB default.
const KEROSENE_MAX_BYTES: u64 = 32 * 1024 * 1024;

/// The mod-menu ASI that must land in the native mods folder.
const KEROSENE_ASI: &str = "Kerosene.asi";
/// The proxy DLL VODKA loads from beside `vodka.exe` (not from a bin folder).
const KEROSENE_DLL: &str = "xinput1_4.dll";
/// The zip entry holding the DLL (`bin/` in the archive, exe-adjacent on disk).
const BIN_DLL_ENTRY: &str = "bin/xinput1_4.dll";
/// The zip prefix whose contents form the native mods folder.
const MODS_PREFIX: &str = "mods/";

/// The pinned download URL for the larp zip.
fn download_url() -> String {
    format!("https://github.com/{KEROSENE_REPO}/releases/download/{KEROSENE_TAG}/{KEROSENE_ASSET}")
}

/// Everything the App-settings Kerosene card renders.
#[derive(Clone, Debug, Serialize)]
pub struct KeroseneStatus {
    /// The native mods folder Kerosene installs into, if it could be located.
    pub mods_dir: Option<String>,
    /// Whether `Kerosene.asi` is in place in that folder.
    pub installed: bool,
    /// Where `Kerosene.asi` is (or would be installed to), when known.
    pub asi_path: Option<String>,
    /// Whether `xinput1_4.dll` is in place beside the layer's executable.
    pub dll_installed: bool,
    /// Where `xinput1_4.dll` is (or would be installed to), when known.
    pub dll_path: Option<String>,
}

/// Local-only status for the card: where Kerosene would install, and whether
/// its files are in place. No network — safe to call freely.
pub fn status(app: &App) -> KeroseneStatus {
    let mods_dir = plugin_install::native_mods_dir(app).map(|(dir, _)| dir);
    match mods_dir {
        Some(dir) => {
            let asi = dir.join(KEROSENE_ASI);
            // The DLL sits beside the layer's executable — the mods folder's
            // parent (for VODKA, beside vodka.exe).
            let dll = dir.parent().map(|p| p.join(KEROSENE_DLL));
            KeroseneStatus {
                mods_dir: Some(dir.display().to_string()),
                installed: asi.is_file(),
                asi_path: Some(asi.display().to_string()),
                dll_installed: dll.as_ref().is_some_and(|p| p.is_file()),
                dll_path: dll.map(|p| p.display().to_string()),
            }
        }
        None => KeroseneStatus {
            mods_dir: None,
            installed: false,
            asi_path: None,
            dll_installed: false,
            dll_path: None,
        },
    }
}

/// What a successful install did, for the command to notify.
pub struct KeroseneInstallOutcome {
    /// The toast summary.
    pub message: String,
}

/// Downloads + installs Kerosene into the layer's native mods folder (and the
/// DLL beside the executable). Every failure is a `String` the command surfaces
/// directly. Blocking network + file I/O — the command runs this through
/// `spawn_blocking`.
///
/// The pin is checked BEFORE anything is written, so a corrupted download never
/// touches the disk. Each file is then written through `store_util`'s tmp +
/// rename helper, so an interrupted write can't leave a truncated file at a
/// final path. (A multi-file install can't be atomic as a whole; a failure
/// midway leaves a partial install, which a re-run repairs.)
pub fn install(mods_dir: &Path) -> Result<KeroseneInstallOutcome, String> {
    // 1. Download the pinned zip.
    let bytes = download()?;

    // 2. Verify authenticity. Kerosene releases carry no signature, so the
    // SHA-256 pin is the anchor — checked before anything is written.
    let actual = plugin_install::sha256_hex(&bytes);
    if actual != KEROSENE_PINNED_SHA256 {
        return Err(format!(
            "Kerosene {KEROSENE_TAG} didn't match its pinned checksum — the download may be corrupted or the release artifact changed. Nothing was installed. Try again, or download it manually from https://github.com/{KEROSENE_REPO}/releases"
        ));
    }

    // 3. Extract into the native mods folder (+ the DLL beside the executable).
    let dll_dir = mods_dir.parent().ok_or_else(|| {
        format!(
            "Couldn't work out where {} sits — its folder has no parent, so the DLL can't be placed beside the executable",
            mods_dir.display()
        )
    })?;
    extract(&bytes, mods_dir, dll_dir)?;

    Ok(KeroseneInstallOutcome {
        message: format!(
            "Installed Kerosene {KEROSENE_TAG} into {} (and {} beside the executable). Restart 'coming soon' and press F4 to open the menu.",
            mods_dir.display(),
            dll_dir.join(KEROSENE_DLL).display()
        ),
    })
}

/// Downloads the pinned larp zip to memory.
fn download() -> Result<Vec<u8>, String> {
    let url = download_url();
    let agent = plugin_install::agent();
    let mut response = agent.get(&url).call().map_err(|e| match e {
        ureq::Error::StatusCode(404) => format!(
            "Kerosene {KEROSENE_TAG} isn't on GitHub anymore — nothing to download. Download it manually from https://github.com/{KEROSENE_REPO}/releases"
        ),
        other => format!("Couldn't download Kerosene: {other}"),
    })?;
    response
        .body_mut()
        .with_config()
        .limit(KEROSENE_MAX_BYTES)
        .read_to_vec()
        .map_err(|e| format!("Couldn't download Kerosene: {e}"))
}

/// Extracts the DLL (from `bin/`) and the mods folder (from `mods/`) out of the
/// verified zip. Everything else in the archive (install scripts, docs, `sdl3`,
/// licenses) is skipped — VODKA only needs the DLL beside the executable and the
/// mods folder beside it.
fn extract(bytes: &[u8], mods_dir: &Path, dll_dir: &Path) -> Result<(), String> {
    let mut archive = ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("Couldn't read the Kerosene archive: {e}"))?;
    std::fs::create_dir_all(mods_dir)
        .map_err(|e| format!("Couldn't create {}: {e}", mods_dir.display()))?;

    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| format!("Couldn't read a Kerosene archive entry: {e}"))?;
        // Own the name first so the borrow on `file` ends before `read_to_end`.
        let name = file
            .name()
            .map_err(|e| format!("Couldn't read a Kerosene archive entry name: {e}"))?
            .into_owned();

        if name == BIN_DLL_ENTRY {
            let mut buf = Vec::new();
            file.read_to_end(&mut buf)
                .map_err(|e| format!("Couldn't read {name} from the archive: {e}"))?;
            write_file(&dll_dir.join(KEROSENE_DLL), &buf, &name)?;
        } else if let Some(rest) = name.strip_prefix(MODS_PREFIX) {
            if file.is_dir() {
                std::fs::create_dir_all(mods_dir.join(rest)).map_err(|e| {
                    format!("Couldn't create {}: {e}", mods_dir.join(rest).display())
                })?;
            } else {
                let mut buf = Vec::new();
                file.read_to_end(&mut buf)
                    .map_err(|e| format!("Couldn't read {name} from the archive: {e}"))?;
                write_file(&mods_dir.join(rest), &buf, &name)?;
            }
        }
        // Anything else is skipped (see the function doc).
    }
    Ok(())
}

/// Writes one extracted file through `store_util`'s tmp + rename helper, making
/// sure its parent folder exists first (the archive's directory entries don't
/// guarantee they're seen before the files inside them).
fn write_file(path: &Path, bytes: &[u8], entry: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Couldn't create {}: {e}", parent.display()))?;
    }
    crate::store_util::write_atomic(path, bytes)
        .map_err(|e| format!("Couldn't write {entry}: {e:#}"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::io::Write;

    use super::*;

    /// Builds a tiny in-memory zip mirroring the real archive's shape: a `bin/`
    /// DLL entry and a `mods/` tree (ASI + DLL + a nested data folder), plus an
    /// unrelated top-level file that must be skipped.
    fn build_test_zip() -> Vec<u8> {
        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut w = zip::ZipWriter::new(&mut cursor);
            let opts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);

            w.start_file(BIN_DLL_ENTRY, opts).unwrap();
            w.write_all(b"DLL-BYTES").unwrap();

            w.start_file("mods/Kerosene.asi", opts).unwrap();
            w.write_all(b"ASI-BYTES").unwrap();

            w.start_file("mods/ViceHook.dll", opts).unwrap();
            w.write_all(b"VICEHOOK-BYTES").unwrap();

            w.start_file("mods/Kerosene/data/weapons.txt", opts)
                .unwrap();
            w.write_all(b"weapon-data").unwrap();

            // A directory entry, like the real archive has.
            w.add_directory("mods/Kerosene/themes/", opts).unwrap();

            // Unrelated top-level file — must be skipped.
            w.start_file("CHANGELOG.md", opts).unwrap();
            w.write_all(b"# changelog").unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn extract_places_dll_beside_exe_and_mods_in_the_mods_folder() {
        let dir = tempfile::tempdir().unwrap();
        // Layout: <root>/vodka-dir/mods is the native mods folder; the DLL goes
        // in <root>/vodka-dir (its parent), mirroring "beside vodka.exe".
        let vodka_dir = dir.path().join("vodka-dir");
        let mods_dir = vodka_dir.join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();

        let zip = build_test_zip();
        extract(&zip, &mods_dir, &vodka_dir).unwrap();

        assert_eq!(
            std::fs::read(vodka_dir.join(KEROSENE_DLL)).unwrap(),
            b"DLL-BYTES",
            "the DLL lands beside the executable"
        );
        assert_eq!(
            std::fs::read(mods_dir.join(KEROSENE_ASI)).unwrap(),
            b"ASI-BYTES"
        );
        assert_eq!(
            std::fs::read(mods_dir.join("ViceHook.dll")).unwrap(),
            b"VICEHOOK-BYTES"
        );
        assert_eq!(
            std::fs::read(mods_dir.join("Kerosene/data/weapons.txt")).unwrap(),
            b"weapon-data",
            "nested data files land under the mods folder"
        );
        assert!(
            mods_dir.join("Kerosene/themes").is_dir(),
            "directory entries are created"
        );
        assert!(
            !vodka_dir.join("CHANGELOG.md").exists() && !mods_dir.join("CHANGELOG.md").exists(),
            "unrelated top-level entries are skipped"
        );
    }

    /// The DLL write goes through `store_util::write_atomic` (tmp + rename): a
    /// blocked temp write fails without clobbering a previously installed DLL,
    /// and a successful write leaves no `.tmp` sibling behind.
    #[test]
    fn dll_write_is_atomic_and_preserves_an_existing_dll_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let vodka_dir = dir.path().join("vodka-dir");
        let mods_dir = vodka_dir.join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        let dll = vodka_dir.join(KEROSENE_DLL);
        std::fs::write(&dll, b"old working dll").unwrap();

        let blocker = vodka_dir.join(format!("{KEROSENE_DLL}.tmp"));
        std::fs::create_dir_all(&blocker).unwrap();
        let err = extract(&build_test_zip(), &mods_dir, &vodka_dir)
            .unwrap_err()
            .to_string();
        assert!(err.contains("xinput1_4.dll"), "unexpected error: {err}");
        assert_eq!(
            std::fs::read(&dll).unwrap(),
            b"old working dll",
            "a failed write must preserve the existing DLL"
        );

        std::fs::remove_dir_all(&blocker).unwrap();
        extract(&build_test_zip(), &mods_dir, &vodka_dir).unwrap();
        assert_eq!(std::fs::read(&dll).unwrap(), b"DLL-BYTES");
        assert!(!blocker.exists(), "rename must consume the temp file");
    }

    /// The pin constant must be well-formed lowercase hex, or every download
    /// would fail verification with a confusing message. Typo guard on the pin.
    #[test]
    fn the_pinned_checksum_is_well_formed() {
        assert_eq!(
            KEROSENE_PINNED_SHA256.len(),
            64,
            "the pin must be 64 hex chars"
        );
        assert!(
            KEROSENE_PINNED_SHA256
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "the pin must be lowercase hex"
        );
    }

    /// The download URL must point at the pinned tag + asset, so the bytes the
    /// pin describes are the bytes the URL serves.
    #[test]
    fn the_download_url_matches_the_pinned_tag_and_asset() {
        let url = download_url();
        assert!(url.contains(KEROSENE_TAG), "unexpected url: {url}");
        assert!(url.ends_with(KEROSENE_ASSET), "unexpected url: {url}");
        assert!(url.contains(KEROSENE_REPO), "unexpected url: {url}");
    }
}
