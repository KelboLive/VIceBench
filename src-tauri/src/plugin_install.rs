//! One-click acquisition of the two optional companion plugins.
//!
//! The app carries the plugins built from its own commit (see `build.rs`), so
//! what it installs is always what it was made to work with. This module finds
//! the game folder, checks whether each plugin in it is that one, and puts it
//! there when it isn't.
//!
//! A build made without them downloads the latest release's instead (see
//! `.github/workflows/build-plugins.yml`), and only installs them if they're
//! the ones it was made for. The rest of this text is about that download.
//!
//! Network work is deliberately kept off the Tauri main thread: the command
//! in `commands/settings.rs` runs it through `spawn_blocking`, and every failure
//! degrades to a clear message pointing at the manual route (the releases
//! page), never a crash.
//!
//! Authenticity has two anchors. A release that ships an ed25519 signature
//! (`<asset>.sig`, signed in CI by the PLUGIN_SIGNING_KEY secret) is verified
//! against the baked [`PLUGIN_SIGNING_PUBLIC_KEY`] — the stronger anchor, since
//! only the key holder could have produced it. A release without one (anything
//! published before signing landed) falls back to the SHA-256 [`PINNED_SHA256`]
//! pin. A signature that is present but does not verify is always a hard
//! failure, never silently downgraded to the pin.

use std::path::{Path, PathBuf};
use std::time::Duration;

use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::app::App;
use crate::config_snapshot;
use crate::runner::{LayerId, SettingsLayout, contracts};

/// The repo whose releases carry the prebuilt plugins.
const REPO: &str = "KelboLive/VIceBench";
/// The two release asset names (attached by `build-plugins.yml`).
pub(crate) const NATIVES_ASSET: &str = "ViceBenchNatives.asi";
pub(crate) const CONTROL_ASSET: &str = "ViceBenchControl.asi";

/// Pinned SHA-256 (lowercase hex) of each prebuilt `.asi` on the release these
/// installs pull from. Checked after download and BEFORE writing, so a corrupted
/// transfer or a swapped/replaced artifact is rejected instead of loaded into the
/// game. UPDATE THESE whenever a release ships new `.asi` builds
/// (build-plugins.yml) — a stale pin fails the install with a clear message
/// rather than silently installing the wrong bytes.
///
/// Reproducibility: both plugins build with `/Brepro` (see each build.bat)
/// against a pinned ViceHook SDK commit, so rebuilding the same sources yields
/// identical bytes. build-plugins.yml rewrites these pins on main when a
/// plugin's bytes change, and a release fails when they don't match.
const PINNED_SHA256: &[(&str, &str)] = &[
    (
        NATIVES_ASSET,
        "e5888516dfab53e92057c4efaeed1151646fc2628695c569fc3ca8cf35c06b5c",
    ),
    (
        CONTROL_ASSET,
        "3b9125d4fe816e796e914fd4bf1295fd70719b21d55abbb2fda8388d255e2517",
    ),
];

/// The ed25519 public key (32 bytes, lowercase hex) that signs every companion
/// plugin `.asi` on the releases. The matching private key lives only as the
/// PLUGIN_SIGNING_KEY repository secret and signs each `.asi` in CI (see
/// `.github/workflows/build-plugins.yml` and `tools/plugin-sign`), producing a
/// `<asset>.sig` asset next to each `.asi`. When a release ships that
/// signature, [`install`] verifies it against this key — the stronger anchor,
/// since only the key holder could have produced it — and the SHA-256 pin above
/// stays as the fallback for releases published before signing landed.
///
/// Rotating the key means generating a new keypair, updating this constant and
/// the secret together, and re-signing; an app built against the old key will
/// reject signatures made with the new one, so the two must change in lockstep.
const PLUGIN_SIGNING_PUBLIC_KEY: &str =
    "1428e3eb8fd764ec9ea784b90a6bbb391d670b87a99ea4ed16f8d731038b3339";

/// The plugin this app carries, or `None` in a build made without them.
fn bundled(asset: &str) -> Option<&'static [u8]> {
    let bytes: &'static [u8] = match asset {
        NATIVES_ASSET => include_bytes!(concat!(env!("OUT_DIR"), "/ViceBenchNatives.asi")),
        CONTROL_ASSET => include_bytes!(concat!(env!("OUT_DIR"), "/ViceBenchControl.asi")),
        _ => &[],
    };
    (!bytes.is_empty()).then_some(bytes)
}

/// The checksum of the one build of `asset` this version works with.
fn expected_sha256(asset: &str) -> Option<String> {
    bundled(asset)
        .map(sha256_hex)
        .or_else(|| pinned_sha256(asset).map(str::to_string))
}

/// The pinned checksum for one asset, if it has one.
fn pinned_sha256(asset: &str) -> Option<&'static str> {
    PINNED_SHA256
        .iter()
        .find(|(name, _)| *name == asset)
        .map(|(_, hash)| *hash)
}

/// Lowercase hex SHA-256 of `bytes`, in the same form [`PINNED_SHA256`] pins.
/// Shared with [`crate::kerosene_install`], which pins its download the same way.
pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Decodes a hex string (either case) into bytes. Returns `None` on any
/// malformed input — odd length or a non-hex character — so a truncated or
/// corrupted signature reads as "not a valid signature" instead of panicking or
/// silently producing wrong bytes.
fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    let chars: Vec<char> = hex.chars().collect();
    if !chars.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(chars.len() / 2);
    for pair in chars.chunks(2) {
        let hi = pair[0].to_digit(16)?;
        let lo = pair[1].to_digit(16)?;
        out.push((hi * 16 + lo) as u8);
    }
    Some(out)
}

/// Verifies an ed25519 signature over `bytes` against the baked
/// [`PLUGIN_SIGNING_PUBLIC_KEY`]. `sig_hex` is the lowercase-hex signature (64
/// bytes) from the release's `<asset>.sig`. Every failure mode — a malformed
/// public key, malformed signature hex, wrong signature length, or a signature
/// that simply doesn't match — is an `Err` with a clear message, so a bad or
/// swapped signature is never treated as a pass.
fn verify_plugin_signature(bytes: &[u8], sig_hex: &str, asset: &str) -> Result<(), String> {
    verify_signature_with_key(bytes, sig_hex, PLUGIN_SIGNING_PUBLIC_KEY, asset)
}

/// Checks that `bytes` were signed with VIceBench's own key. Its update note is,
/// like the plugins ([`crate::app_update`]).
pub(crate) fn verify_signature(bytes: &[u8], sig_hex: &str, what: &str) -> Result<(), String> {
    verify_signature_with_key(bytes, sig_hex, PLUGIN_SIGNING_PUBLIC_KEY, what)
}

/// The core of [`verify_plugin_signature`], taking the public key explicitly so
/// tests can exercise the whole verify path against a test-local keypair (the
/// baked key's private half is a secret and never enters the repo).
fn verify_signature_with_key(
    bytes: &[u8],
    sig_hex: &str,
    pub_key_hex: &str,
    asset: &str,
) -> Result<(), String> {
    let key_bytes: [u8; 32] = decode_hex(pub_key_hex)
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| {
            format!(
                "the built-in signing key is malformed, so {asset} cannot be verified — update the app"
            )
        })?;
    let verifying_key = VerifyingKey::from_bytes(&key_bytes).map_err(|_| {
        format!(
            "the built-in signing key is invalid, so {asset} cannot be verified — update the app"
        )
    })?;
    let sig_bytes: [u8; 64] = decode_hex(sig_hex)
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| {
            format!(
                "{asset}'s signature is malformed — it was not installed. Try again, or download it manually from https://github.com/{REPO}/releases"
            )
        })?;
    let signature = Signature::from_bytes(&sig_bytes);
    verifying_key.verify(bytes, &signature).map_err(|_| {
        format!(
            "{asset}'s signature did not verify — the download may be corrupted or the artifact was swapped. Nothing was installed. Try again, or download it manually from https://github.com/{REPO}/releases"
        )
    })
}

/// Whether the file at `path` is the build of `asset` this version works with:
/// `None` when the file doesn't exist or there's nothing to compare it to;
/// `Some(true)`/`Some(false)` once a file is actually read. A read failure
/// (permissions, a lock) with a file present reads as `Some(false)` — unknown
/// health is treated as unhealthy for a status indicator, never as healthy.
fn verify_installed(path: &Path, asset: &str) -> Option<bool> {
    if !path.is_file() {
        return None;
    }
    let expected = expected_sha256(asset)?;
    let matches = std::fs::read(path).is_ok_and(|bytes| sha256_hex(&bytes) == expected);
    Some(matches)
}

/// Total budget for one HTTP request (API lookup or asset download).
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// What to say when something can't be done without a plugin. The last sentence
/// is the app's cue to put an Install button on the message (`lib/plugins.ts`),
/// so say it this way everywhere.
pub fn needs_plugin(what: &str, plugin: &str) -> String {
    format!("{what} needs {plugin}. Install it in App settings.")
}
/// Everything VIceBench does in the game itself.
pub const VICEBENCH_PLUGIN: &str = "the VIceBench plugin";
/// Vehicles.
pub const KEROSENE: &str = "Kerosene";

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

/// A layer's own `launcher-config.json`, when it keeps one. Which layers do
/// that is the descriptor's [`SettingsLayout::LauncherConfigJson`] (VODKA and
/// any runtime layer that opts into the same launcher shape), not a hard-coded
/// layer id.
fn launcher_config_for(app: &App, layer: LayerId) -> Option<config_snapshot::LauncherConfig> {
    if layer.descriptor().settings_layout != SettingsLayout::LauncherConfigJson {
        return None;
    }
    let root = app.config.root_for(layer)?;
    config_snapshot::read(&layer.launcher_config_path(root))
}

/// The folder of the layer's own program, when it's in the install folder or its
/// `bin`. Known without the game having to run. A layer that runs the title as
/// a program of its own, like VODKA, doesn't have one there.
fn program_dir(app: &App, layer: LayerId) -> Option<PathBuf> {
    if layer.descriptor().settings_layout == SettingsLayout::LauncherConfigJson {
        return None;
    }
    layer.program_dir(app.config.root_for(layer)?)
}

/// The layer that loads mods from this folder by itself, if one does.
fn loads_itself(mods_dir: &Path) -> Option<LayerId> {
    LayerId::all().into_iter().find(|layer| {
        layer
            .descriptor()
            .mods_folder
            .and_then(crate::runner::filled_in)
            .is_some_and(|dir| dir == mods_dir)
            || (*layer == LayerId::DARNER && is_darners_own(mods_dir))
    })
}

/// Whether this is the `mods` folder beside Darner, which it reads as well as
/// the one that's only its own.
fn is_darners_own(mods_dir: &Path) -> bool {
    mods_dir.ends_with("mods")
        && mods_dir
            .parent()
            .and_then(crate::layer_finder::layer_at)
            .is_some_and(|found| found.layer == LayerId::DARNER)
}

/// Whether mods in this folder load without Kerosene's loader.
pub(crate) fn needs_no_loader(mods_dir: &Path) -> bool {
    loads_itself(mods_dir).is_some() || is_native_builds(mods_dir)
}

/// Whether this is the `mods` folder of a native build. It loads them by itself,
/// once it has checked its own changes to the game. Kerosene's loader is earlier:
/// ViceHook has changed the same places by then, and the game quits.
pub(crate) fn is_native_builds(mods_dir: &Path) -> bool {
    mods_dir.ends_with("mods")
        && mods_dir
            .parent()
            .is_some_and(|root| LayerId::all().into_iter().any(|l| l.is_native(root)))
}

/// Switches loading mods on, for a layer that leaves it off until it's told to.
/// The rest of its settings file stays as it is.
pub(crate) fn switch_mods_on(mods_dir: &Path) -> Result<(), String> {
    let Some((file, line)) = loads_itself(mods_dir).and_then(|l| l.descriptor().mods_switch) else {
        return Ok(());
    };
    let Some(file) = crate::runner::filled_in(file) else {
        return Ok(());
    };
    let was = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(format!("Couldn't read {}: {e}", file.display())),
    };
    let key = line.split('=').next().unwrap_or(line);
    let is_it = |l: &str| l.split('=').next().is_some_and(|k| k.trim() == key);
    if was.lines().any(|l| l.trim() == line) {
        return Ok(());
    }
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    }
    let mut lines: Vec<&str> = was.lines().filter(|l| !is_it(l)).collect();
    lines.push(line);
    crate::store_util::write_atomic(&file, (lines.join("\r\n") + "\r\n").as_bytes())
        .map_err(|e| format!("Couldn't write {}: {e:#}", file.display()))
}

/// Whether larp-more-better's own mod runtime, VISE, is installed in `bin`. It
/// brings ViceHook itself, in the same `xinput1_4.dll` Kerosene's loader uses.
pub(crate) fn has_vise(bin: &Path) -> bool {
    ["xinput1_4.dll", "vise_core.dll", "vise-bundle.json"]
        .iter()
        .all(|file| bin.join(file).is_file())
}

/// Where plugins load from when the layer's program is in `dir`. VISE has a
/// folder of its own. Without it Kerosene's loader does it, which looks for
/// ViceHook in the install folder's `mods` first and in the one beside the
/// program after that, and loads the plugins beside the one it finds.
fn mods_dir_for(dir: &Path) -> PathBuf {
    if has_vise(dir) {
        return dir.join("plugins");
    }
    let above = dir
        .ends_with(contracts::BIN_DIR)
        .then(|| dir.parent().map(|root| root.join("mods")))
        .flatten();
    match above {
        Some(mods) if mods.join("ViceHook.dll").is_file() => mods,
        _ => dir.join("mods"),
    }
}

/// Where the plugins were before the install at `root` became a native build. That
/// reads the `mods` beside its own program, and nothing in `bin` anymore.
fn mods_before_native(layer: LayerId, root: &Path) -> Option<PathBuf> {
    let bin = root.join(contracts::BIN_DIR);
    let mods = if has_vise(&bin) { "plugins" } else { "mods" };
    layer.is_native(root).then(|| bin.join(mods))
}

/// Takes the plugins a layer had before it became a native build out of use, by
/// name. The game doesn't read that folder anymore, but the layer's launcher does,
/// and warns about every plugin that's in both. Only what VIceBench puts there,
/// and only what's in the new folder by now: somebody's other mods stay. One that
/// can't be renamed does no harm.
pub(crate) fn set_old_plugins_aside(mods_dir: &Path) {
    let Some(root) = mods_dir.parent().filter(|_| is_native_builds(mods_dir)) else {
        return;
    };
    let aside = |file: &Path| {
        let mut name = file.as_os_str().to_owned();
        name.push(".off");
        std::fs::rename(file, name).is_ok()
    };
    let bin = root.join(contracts::BIN_DIR);
    let mut had_vicehook = false;
    for old in [bin.join("mods"), bin.join("plugins")] {
        for plugin in [NATIVES_ASSET, CONTROL_ASSET, "Kerosene.asi", "ViceHook.dll"] {
            let before = old.join(plugin);
            if mods_dir.join(plugin).is_file() && before.is_file() && aside(&before) {
                had_vicehook |= plugin == "ViceHook.dll";
            }
        }
    }
    // What loaded that ViceHook. VISE's file of the same name is its own.
    let loader = bin.join("xinput1_4.dll");
    if had_vicehook && !has_vise(&bin) && loader.is_file() {
        aside(&loader);
    }
}

pub(crate) fn plugin_files(mods_dir: &Path) -> [PathBuf; 2] {
    [NATIVES_ASSET, CONTROL_ASSET].map(|plugin| mods_dir.join(plugin))
}

/// Whether either of VIceBench's plugins is in this folder.
pub(crate) fn has_plugins(mods_dir: &Path) -> bool {
    plugin_files(mods_dir).iter().any(|file| file.is_file())
}

/// Whether what each of the plugins there needs is there too. Somebody can have
/// only one of them.
pub(crate) fn can_load(mods_dir: &Path) -> bool {
    let [natives, control] = plugin_files(mods_dir);
    (!natives.is_file() || crate::kerosene_install::gets_loaded(mods_dir))
        && (!control.is_file() || crate::kerosene_install::in_place(mods_dir))
}

/// Whether one of them isn't this version's.
pub(crate) fn any_outdated(mods_dir: &Path) -> bool {
    [NATIVES_ASSET, CONTROL_ASSET]
        .into_iter()
        .any(|plugin| verify_installed(&mods_dir.join(plugin), plugin) == Some(false))
}

/// The folders to look for plugins in, for the layer in effect.
pub(crate) fn layer_folders(app: &App) -> Option<crate::plugin_need::Folders> {
    let active = app.config.active_runner()?;
    let (mods, _) = mods_dir_of(app, active)?;
    let others = LayerId::all()
        .into_iter()
        .filter(|layer| *layer != active)
        .filter_map(|layer| Some(mods_dir_of(app, layer)?.0))
        .chain(app.config.vicehook_plugin_dir.clone())
        .chain(
            app.config
                .root_for(active)
                .and_then(|root| mods_before_native(active, root)),
        )
        .filter(|dir| *dir != mods && !is_vicehooks_copy(dir))
        .collect();
    Some(crate::plugin_need::Folders {
        second: second_mods_dir(active, &mods),
        mods,
        others,
    })
}

/// The other folder a layer loads mods from, when it isn't using its own.
fn second_mods_dir(layer: LayerId, mods: &Path) -> Option<PathBuf> {
    let own = crate::runner::filled_in(layer.descriptor().mods_folder?)?;
    (own != mods).then_some(own)
}

/// Leaves one set of plugins to load: takes the ones in the layer's second
/// folder out of use, by name, so nothing is lost.
pub(crate) fn set_second_aside(layer: LayerId, mods: &Path) -> Result<(), String> {
    let Some(second) = second_mods_dir(layer, mods).filter(|dir| has_plugins(dir)) else {
        return Ok(());
    };
    for name in [NATIVES_ASSET, CONTROL_ASSET, "Kerosene.asi", "ViceHook.dll"] {
        let file = second.join(name);
        if file.is_file() {
            std::fs::rename(&file, second.join(format!("{name}.off")))
                .map_err(|e| format!("Couldn't take {} out of use: {e}", file.display()))?;
        }
    }
    Ok(())
}

/// Finds the game folder, in order of confidence:
///
/// 1. the running game's own folder, whichever layer is driving it;
/// 2. the `paths.gameDir` in the launcher config of the layer in effect, if it
///    keeps one;
/// 3. the folder of that layer's own program.
///
/// Only ever the layer in effect: another one's folder is the wrong place for
/// its plugins. `None` until there's something to go by, and starting the game
/// once is always enough.
fn detect_game_dir(app: &App) -> Option<(PathBuf, &'static str)> {
    if let Some(exe) = app.monitor.exe_path()
        && let Some(dir) = exe.parent()
    {
        return Some((dir.to_path_buf(), "running process"));
    }
    let layer = app.config.active_runner()?;
    if let Some(dir) = launcher_config_for(app, layer).and_then(|config| config.game_dir) {
        return Some((dir, "launcher config"));
    }
    Some((program_dir(app, layer)?, "install folder"))
}

/// The folder the layer in effect loads native mods from, where the `.asi`
/// plugins and Kerosene go:
///
/// - a layer that loads mods by itself says where from;
/// - with the layer's own program in its install folder, see [`mods_dir_for`];
/// - with a `launcher-config.json`, `mods` beside the `paths.larpExe` in it
///   (VODKA only looks there, never in the game's folder);
/// - otherwise `mods` in the folder the game runs from.
///
/// Returns `(folder, source)`.
pub fn native_mods_dir(app: &App) -> Option<(PathBuf, &'static str)> {
    app.config
        .active_runner()
        .and_then(|layer| mods_dir_of(app, layer))
        .or_else(|| detect_game_dir(app).map(|(dir, source)| (dir.join("mods"), source)))
}

/// The folder `layer` loads native mods from, as far as that's known without it
/// running.
fn mods_dir_of(app: &App, layer: LayerId) -> Option<(PathBuf, &'static str)> {
    // Darner reads the game's folder too, where an install for another layer can
    // have left them. A second set of its own would be loaded on top.
    if layer == LayerId::DARNER
        && let Some(mods) = app.config.root_for(layer).map(|root| root.join("mods"))
        && has_plugins(&mods)
        && is_darners_own(&mods)
    {
        return Some((mods, "layer"));
    }
    if let Some(dir) = layer
        .descriptor()
        .mods_folder
        .and_then(crate::runner::filled_in)
    {
        return Some((dir, "layer"));
    }
    if let Some(dir) = program_dir(app, layer) {
        return Some((mods_dir_for(&dir), "install folder"));
    }
    if let Some(exe) = launcher_config_for(app, layer).and_then(|config| config.larp_exe) {
        return Some((exe.parent()?.join("mods"), "launcher config"));
    }
    // Its launcher hasn't saved a config yet.
    let root = app.config.root_for(layer)?;
    root.join(layer.default_target_exe())
        .is_file()
        .then(|| (root.join("mods"), "install folder"))
}

/// Kerosene's folder for ViceBenchControl's own files (its README:
/// `mods\Kerosene\addons\<id>\`).
fn control_data_dir(mods_dir: &Path) -> PathBuf {
    mods_dir
        .join("Kerosene")
        .join("addons")
        .join("io.github.vicebench.control")
}

/// After another layer is picked: talks to the plugins in that one's folder, and
/// not on to the last one's. A folder that isn't any layer's was set by hand,
/// and stays.
pub fn follow_layer(app: &mut App) {
    leave_other_copies(app);
    let Some(active) = app.config.active_runner() else {
        return;
    };
    let Some((now, _)) = mods_dir_of(app, active) else {
        return;
    };
    let others: Vec<PathBuf> = LayerId::all()
        .into_iter()
        .filter(|layer| *layer != active)
        .filter_map(|layer| mods_dir_of(app, layer))
        .map(|(dir, _)| dir)
        .filter(|dir| *dir != now)
        .collect();
    if let Some(dir) = &app.config.vicehook_plugin_dir
        && others.contains(dir)
    {
        app.config.vicehook_plugin_dir = Some(now.clone());
        app.input.set_scout_plugin_dir(Some(now.clone()));
    }
    if let Some(dir) = &app.config.kerosene_addon_dir
        && others.iter().any(|other| control_data_dir(other) == *dir)
    {
        app.config.kerosene_addon_dir = Some(control_data_dir(&now));
    }
}

/// Stops talking to the plugins in another copy of the layer in effect, like an
/// old version's, which the game that's played never loads. Uses the ones in
/// this copy, or none until they're installed. A folder that isn't in a copy of
/// the layer was set by hand, and stays. Returns whether anything changed.
pub fn leave_other_copies(app: &mut App) -> bool {
    let Some(layer) = app.config.active_runner() else {
        return false;
    };
    let Some(root) = app.config.root_for(layer).map(Path::to_path_buf) else {
        return false;
    };
    let now = mods_dir_of(app, layer).map(|(dir, _)| dir);
    let with = |plugin: &str| now.clone().filter(|dir| dir.join(plugin).is_file());
    let before = mods_before_native(layer, &root);
    let elsewhere = |dir: &Option<PathBuf>| {
        let outdated = dir
            .as_ref()
            .zip(before.as_ref())
            .is_some_and(|(dir, before)| dir.starts_with(before));
        outdated
            || dir
                .as_ref()
                .and_then(|dir| dir.ancestors().find_map(crate::layer_finder::layer_at))
                .is_some_and(|copy| {
                    copy.layer == layer && !crate::layer_finder::same_folder(&copy.root, &root)
                })
    };
    let (natives, control) = (
        elsewhere(&app.config.vicehook_plugin_dir),
        elsewhere(&app.config.kerosene_addon_dir),
    );
    if natives {
        app.config.vicehook_plugin_dir = with(NATIVES_ASSET);
        app.input
            .set_scout_plugin_dir(app.config.vicehook_plugin_dir.clone());
    }
    if control {
        app.config.kerosene_addon_dir = with(CONTROL_ASSET).map(|dir| control_data_dir(&dir));
    }
    natives || control
}

/// Talks to the plugins the running game has loaded, wherever that is: they only
/// look beside themselves, so any other folder is one nobody reads. `loaded` is
/// what the game has open. `None` while VIceBench's plugin isn't among it, and
/// otherwise whether that's another folder than before.
///
/// ViceHook can run copies of the plugins, from a folder it makes for each start
/// of the game. It tells a copy the path of the file it was made from, so the
/// files are still beside that one. Only when ViceHook couldn't do that are they
/// beside the copy, until the game closes ([`leave_vicehooks_copy`]).
pub fn talk_to_loaded(app: &mut App, loaded: &[PathBuf]) -> Option<bool> {
    let folder_of = |plugin: &str| {
        loaded
            .iter()
            .find(|file| {
                file.file_name()
                    .is_some_and(|name| name.eq_ignore_ascii_case(plugin))
            })
            .and_then(|file| file.parent())
            .map(Path::to_path_buf)
    };
    let mut natives = folder_of(NATIVES_ASSET)?;
    if is_vicehooks_copy(&natives)
        && let Some(installed) = folder_of("ViceHook.dll")
            .filter(|dir| dir.join(NATIVES_ASSET).is_file())
            .or_else(|| native_mods_dir(app).map(|(mods, _)| mods))
        && !copies_know_they_are(&installed)
    {
        natives = installed;
    }
    let differs = |set: &Option<PathBuf>, dir: &Path| {
        set.as_deref()
            .is_none_or(|set| !crate::layer_finder::same_folder(set, dir))
    };
    let mut changed = false;
    if differs(&app.config.vicehook_plugin_dir, &natives) {
        app.config.vicehook_plugin_dir = Some(natives.clone());
        app.input.set_scout_plugin_dir(Some(natives));
        changed = true;
    }
    // Kerosene keeps its addons' files where it's installed, whichever copy of it
    // is running.
    let control = folder_of(CONTROL_ASSET).and_then(|dir| {
        if is_vicehooks_copy(&dir) {
            native_mods_dir(app).map(|(mods, _)| mods)
        } else {
            Some(dir)
        }
    });
    if let Some(control) = control.map(|dir| control_data_dir(&dir))
        && differs(&app.config.kerosene_addon_dir, &control)
    {
        app.config.kerosene_addon_dir = Some(control);
        changed = true;
    }
    Some(changed)
}

/// Whether this is a folder ViceHook runs copies of the plugins from:
/// `%TEMP%\ViceHook\<process>-<count>`.
fn is_vicehooks_copy(dir: &Path) -> bool {
    let named = |dir: Option<&Path>, name: &str| {
        dir.and_then(Path::file_name)
            .is_some_and(|is| is.eq_ignore_ascii_case(name))
    };
    let above = dir.parent();
    named(above, "ViceHook") && named(above.and_then(Path::parent), "Temp")
}

/// Whether ViceHook said that its copies of the plugins see their own path, and
/// not that of the file they were made from. Its log starts anew with the game.
fn copies_know_they_are(vicehooks: &Path) -> bool {
    std::fs::read(vicehooks.join("ViceHook.log")).is_ok_and(|log| {
        String::from_utf8_lossy(&log).contains("plugins may see their copy's path")
    })
}

/// Whether VIceBench talks to a copy of the plugin that isn't there anymore.
pub fn copy_is_gone(app: &App) -> bool {
    let dir = app.config.vicehook_plugin_dir.as_deref();
    dir.is_some_and(|dir| is_vicehooks_copy(dir) && !dir.join(NATIVES_ASSET).is_file())
}

/// Goes back to the plugins that are installed, once the game that ran copies of
/// them has closed. Returns whether anything changed.
pub fn leave_vicehooks_copy(app: &mut App) -> bool {
    let is_copy = |dir: &Option<PathBuf>, up: usize| {
        dir.as_deref()
            .and_then(|dir| dir.ancestors().nth(up))
            .is_some_and(is_vicehooks_copy)
    };
    let (natives, control) = (
        is_copy(&app.config.vicehook_plugin_dir, 0),
        // In `Kerosene\addons\<id>` there.
        is_copy(&app.config.kerosene_addon_dir, 3),
    );
    if !natives && !control {
        return false;
    }
    let mods = native_mods_dir(app).map(|(mods, _)| mods);
    if natives {
        let dir = mods.clone().filter(|dir| dir.join(NATIVES_ASSET).is_file());
        app.config.vicehook_plugin_dir = dir.clone();
        app.input.set_scout_plugin_dir(dir);
    }
    if control {
        app.config.kerosene_addon_dir = mods
            .filter(|dir| dir.join(CONTROL_ASSET).is_file())
            .map(|dir| control_data_dir(&dir));
    }
    true
}

/// The lightweight half of the plugin-status probe: everything that only
/// needs the App state and cheap filesystem checks (game-folder detection,
/// mods-folder detection, each `.asi`'s path and presence). Resolved under
/// the short App lock; the heavy half — reading each `.asi` in full and
/// hashing it — runs OFF the lock in [`verify_status`], so mounting the
/// settings tab never freezes telemetry (M5).
pub struct PendingPluginStatus {
    game_dir: Option<String>,
    game_dir_source: Option<String>,
    /// ViceBenchNatives `.asi` path, when the mods folder is known.
    natives: Option<PathBuf>,
    natives_installed: bool,
    /// ViceBenchControl `.asi` path, when the mods folder is known.
    control: Option<PathBuf>,
    control_installed: bool,
}

/// Local-only status for the card: where the game folder was found, and
/// whether each plugin's `.asi` is in place. No network — safe to call
/// freely. Split across the lock boundary: [`status_paths`] resolves the
/// paths + presence under the short App lock, [`verify_status`] does the
/// heavy `.asi` reads + hashing off it.
pub fn status_paths(app: &App) -> PendingPluginStatus {
    let detected = detect_game_dir(app);
    let game_dir = detected.as_ref().map(|(dir, _)| dir.clone());
    // Where the `.asi` plugins actually load from - beside the launcher's own
    // executable for a launcher-config layer, or the game folder's `mods`
    // otherwise (see [`native_mods_dir`]).
    let mods_dir = native_mods_dir(app).map(|(dir, _)| dir);

    // ViceBenchNatives: the `.asi` lives in the mods folder the config points
    // at — or the layer's native mods folder, when the config is unset.
    let natives_dir = app
        .config
        .vicehook_plugin_dir
        .clone()
        .filter(|dir| !is_vicehooks_copy(dir))
        .or(mods_dir.clone());
    let natives = natives_dir.map(|dir| dir.join(NATIVES_ASSET));
    // ViceBenchControl: the `.asi` sits next to Kerosene.asi in the layer's
    // native mods folder. The config field is the addon's *data* folder (a
    // different path), so status is keyed off the mods folder only.
    let control = mods_dir.map(|dir| dir.join(CONTROL_ASSET));

    let natives_installed = natives.as_ref().is_some_and(|p| p.is_file());
    let control_installed = control.as_ref().is_some_and(|p| p.is_file());

    PendingPluginStatus {
        game_dir: game_dir.map(|dir| dir.display().to_string()),
        game_dir_source: detected.map(|(_, source)| source.to_string()),
        natives,
        natives_installed,
        control,
        control_installed,
    }
}

/// The heavy half of the plugin-status probe: reads each `.asi` in full and
/// hashes it against the pinned checksum. Real file I/O — runs OFF the App
/// lock (see [`status_paths`]).
pub fn verify_status(pending: PendingPluginStatus) -> CompanionPluginStatus {
    let natives = match &pending.natives {
        Some(path) => PluginRowStatus {
            installed: pending.natives_installed,
            verified: verify_installed(path, NATIVES_ASSET),
            asi_path: Some(path.display().to_string()),
        },
        None => PluginRowStatus {
            installed: false,
            verified: None,
            asi_path: None,
        },
    };
    let control = match &pending.control {
        Some(path) => PluginRowStatus {
            installed: pending.control_installed,
            verified: verify_installed(path, CONTROL_ASSET),
            asi_path: Some(path.display().to_string()),
        },
        None => PluginRowStatus {
            installed: false,
            verified: None,
            asi_path: None,
        },
    };

    CompanionPluginStatus {
        game_dir: pending.game_dir,
        game_dir_source: pending.game_dir_source,
        natives,
        control,
    }
}

/// Says so once, at startup, when the plugin in the game's folder isn't the
/// one this version was built with. Updating VIceBench doesn't touch the game,
/// so without this the old one would stay and scenes would fail to set up.
pub fn warn_if_outdated(app: &crate::commands::SharedApp) {
    let pending = status_paths(&crate::commands::lock_app(app));
    if verify_status(pending).natives.verified == Some(false) {
        crate::commands::lock_app(app).notify(
            "The plugin in your game is from another version of VIceBench. Close the game and update it in App settings.",
            crate::app::MessageKind::Warn,
        );
    }
}

/// Installs one plugin, the app's own or else a downloaded one, into the
/// layer's native mods folder
/// (resolved by [`native_mods_dir`] - beside the launcher's executable for a
/// launcher-config layer, the game folder's `mods` otherwise).
///
/// Returns the toast summary plus whichever config field to fill in. Every
/// failure is a `String` the command surfaces directly. Blocking network +
/// file I/O — the command runs this through `spawn_blocking`.
pub fn install(plugin: CompanionPlugin, mods_dir: &Path) -> Result<InstallOutcome, String> {
    switch_mods_on(mods_dir)?;
    if let Some(bytes) = bundled(plugin.asset()) {
        // In place already. A running game holds on to the file, so writing it
        // again could only fail.
        if std::fs::read(mods_dir.join(plugin.asset())).is_ok_and(|there| there == bytes) {
            return Ok(installed(plugin, mods_dir, None));
        }
        write_plugin(plugin.asset(), mods_dir, bytes, |on_disk| {
            if on_disk != bytes {
                anyhow::bail!("the file came out different from what was written. Try again");
            }
            Ok(())
        })?;
        return Ok(installed(plugin, mods_dir, None));
    }

    // 1. Find the asset on the latest release.
    let (url, tag) = latest_asset_url(plugin.asset())?;

    // 2. Download it.
    let bytes = download(&url, plugin.asset())?;

    let asset = plugin.asset();

    // 3. Verify authenticity. Prefer the release's ed25519 signature when it
    // ships one — the stronger anchor, since only the signing key could have
    // produced it — and fall back to the SHA-256 pin for releases published
    // before signing landed. A signature that is present but does not verify is
    // a hard failure, never silently downgraded to the pin. With NO anchor at
    // all (no signature AND no pin) the install also hard-fails — unverified
    // bytes never land. (Every asset in PINNED_SHA256 has a pin, enforced by
    // the tests below, so this arm is insurance against a pin-table edit.) The
    // signature hex is kept so step 4 can re-verify it against the bytes that
    // actually land on disk.
    let signature_hex: Option<String> = match download_optional(&format!("{url}.sig")) {
        Ok(Some(sig)) => {
            let raw = String::from_utf8(sig).map_err(|_| {
                format!(
                    "{asset}'s signature is not valid text — it was not installed. Try again, or download it manually from https://github.com/{REPO}/releases"
                )
            })?;
            let hex = raw.trim();
            verify_plugin_signature(&bytes, hex, asset)?;
            Some(hex.to_string())
        }
        // A 404 (this release carries no signature) or a transfer error both
        // fall back to the pin: the pin is still a valid integrity check, and a
        // signature we simply couldn't fetch must not block the install.
        Ok(None) | Err(_) => {
            let expected = pinned_sha256(asset).ok_or_else(|| {
                format!(
                    "{asset} carries no signature on this release and VIceBench has no pinned checksum for it — there is nothing to verify against, so nothing was installed. Try again, or download it manually from https://github.com/{REPO}/releases"
                )
            })?;
            let actual = sha256_hex(&bytes);
            if actual != expected {
                return Err(format!(
                    "{} didn't match its pinned checksum — the download may be corrupted or the release artifact changed. Nothing was installed. Try again, or download it manually from https://github.com/{REPO}/releases",
                    asset
                ));
            }
            None
        }
    };

    // A genuine plugin can still be another version's. Installing that would
    // only bring back the message that it needs updating.
    if expected_sha256(asset).is_some_and(|expected| sha256_hex(&bytes) != expected) {
        return Err(format!(
            "The latest release's {asset} is made for another version of VIceBench than this one, so nothing was installed. Update VIceBench and try again."
        ));
    }

    // 4. Write it into the mods folder (created if the game never made one),
    // through store_util's shared tmp + rename helper so an interrupted
    // write (crash, disk full, power loss) can never leave a truncated
    // `.asi` at the final path — the game would try to load it and fail
    // with no clue why, and `status()` would keep reporting it as
    // installed. `write_atomic_verified` re-checks the bytes actually on disk
    // (not just the in-memory download) before the rename, re-running the same
    // anchor step 3 used — the signature when the release shipped one, else the
    // pin — so a write that silently corrupted the data (a flaky disk, a race
    // with antivirus) is caught here instead of shipping a broken file under
    // the real name.
    write_plugin(asset, mods_dir, &bytes, |on_disk| {
        match signature_hex.as_deref() {
            Some(hex) => verify_plugin_signature(on_disk, hex, asset).map_err(anyhow::Error::msg),
            None => {
                if let Some(expected) = pinned_sha256(asset)
                    && sha256_hex(on_disk) != expected
                {
                    anyhow::bail!(
                        "{asset} didn't match its pinned checksum after being written to disk — the write may have been corrupted. Nothing was installed. Try again."
                    );
                }
                Ok(())
            }
        }
    })?;

    // 5. Build the toast + the config fill-in.
    Ok(installed(plugin, mods_dir, tag.as_deref()))
}

fn write_plugin(
    asset: &str,
    mods_dir: &Path,
    bytes: &[u8],
    verify: impl FnOnce(&[u8]) -> anyhow::Result<()>,
) -> Result<(), String> {
    std::fs::create_dir_all(mods_dir)
        .map_err(|e| format!("Couldn't create {}: {e}", mods_dir.display()))?;
    let asi_path = mods_dir.join(asset);
    crate::store_util::write_atomic_verified(&asi_path, bytes, verify).map_err(|e| {
        format!(
            "Couldn't install {asset} into {}: {e:#} - if the game is running, close it first so the file isn't locked.",
            asi_path.display()
        )
    })
}

/// What to say, and which folder to remember, once `plugin` is in place.
fn installed(plugin: CompanionPlugin, mods_dir: &Path, tag: Option<&str>) -> InstallOutcome {
    set_old_plugins_aside(mods_dir);
    let from = match &tag {
        Some(tag) => format!(" from {tag}"),
        None => String::new(),
    };
    match plugin {
        CompanionPlugin::Natives => InstallOutcome {
            message: {
                let mut message = format!(
                    "Installed ViceBenchNatives.asi into {}{from}. Restart the game to load it.",
                    mods_dir.display()
                );
                // Only certain beside the layer's own program: under VISE, or with ViceHook
                // somewhere else, it may be fine.
                if mods_dir.ends_with("bin/mods") && !mods_dir.join("ViceHook.dll").is_file() {
                    message.push_str(
                        " It needs ViceHook to load, and there's none beside it: install Kerosene below, which brings it.",
                    );
                }
                message
            },
            vicehook_plugin_dir: Some(mods_dir.to_path_buf()),
            kerosene_addon_dir: None,
        },
        CompanionPlugin::Control => {
            // The addon only loads next to Kerosene.asi; flag it when that's
            // missing so the person knows why nothing happened in-game yet.
            let kerosene_missing = !mods_dir.join("Kerosene.asi").is_file();
            let mut message = format!(
                "Installed ViceBenchControl.asi into {}{from}. Restart the game to load it.",
                mods_dir.display()
            );
            if kerosene_missing {
                message.push_str(" Kerosene.asi wasn't found next to it — ViceBenchControl won't load until Kerosene is installed.");
            }
            InstallOutcome {
                message,
                vicehook_plugin_dir: None,
                // Kerosene's addon data folder for ViceBenchControl (its own
                // README: `mods\Kerosene\addons\<id>\`), rooted at the same
                // native mods folder the `.asi` landed in.
                kerosene_addon_dir: Some(control_data_dir(mods_dir)),
            }
        }
    }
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

/// Downloads one asset to memory, telling "the release doesn't carry it" (a 404)
/// apart from a real transfer failure: `Ok(Some(bytes))` when it downloaded,
/// `Ok(None)` when it isn't there, and `Err` for anything else. Used for the
/// optional `<asset>.sig`, so a release that simply predates signing isn't a
/// hard failure — the caller falls back to the SHA-256 pin instead.
fn download_optional(url: &str) -> Result<Option<Vec<u8>>, String> {
    let agent = agent();
    match agent.get(url).call() {
        Ok(mut response) => response
            .body_mut()
            .read_to_vec()
            .map(Some)
            .map_err(|e| format!("Couldn't download the signature: {e}")),
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(other) => Err(format!("Couldn't download the signature: {other}")),
    }
}

/// A blocking agent with one shared timeout budget per request. Shared with
/// [`crate::kerosene_install`], which downloads its pinned zip the same way.
pub(crate) fn agent() -> ureq::Agent {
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

    /// M5 regression: the plugin-status probe is split across the lock
    /// boundary so mounting the settings tab never holds the global App lock
    /// during the heavy `.asi` reads. `status_paths` (the locked half)
    /// resolves each `.asi`'s path + presence with cheap checks only;
    /// `verify_status` (the unlocked half) does the read + hash. This pins
    /// the composition: a present-but-non-matching `.asi` is reported
    /// installed by the light half and unhealthy by the heavy half — the same
    /// rows the old monolithic `status` produced, now without the lock held
    /// during the reads.
    #[test]
    fn status_split_reports_presence_under_the_light_half_and_health_under_the_heavy_half() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(NATIVES_ASSET);
        std::fs::write(&path, b"not the real plugin bytes").unwrap();

        let mut app = crate::app::epoch_app();
        app.config.vicehook_plugin_dir = Some(dir.path().to_path_buf());

        // Light half (runs under the short App lock): presence + path only,
        // no content read — a junk file still counts as "present".
        let pending = status_paths(&app);
        assert_eq!(pending.natives.as_deref(), Some(path.as_path()));
        assert!(pending.natives_installed);
        assert!(
            pending.control.is_none(),
            "no mods folder is detected in a test binary, so Control has no path"
        );

        // Heavy half (runs off the lock): reads + hashes the file against the
        // pin, so the junk bytes read as unhealthy rather than healthy.
        let status = verify_status(pending);
        assert!(status.natives.installed);
        assert_eq!(
            status.natives.verified,
            Some(false),
            "a present file that doesn't match the pin must read as unhealthy"
        );
        assert_eq!(
            status.natives.asi_path.as_deref(),
            Some(path.to_str().unwrap()),
            "the resolved path must survive the split"
        );
    }

    /// Installing always leaves the plugin that this version calls healthy.
    /// v0.16.0 didn't: it installed the release's plugin and went on asking
    /// for an update. Only a build that carries the plugins can check that
    /// without a network, and CI's always does.
    #[test]
    fn what_gets_installed_is_what_is_expected() {
        let dir = tempfile::tempdir().unwrap();
        for plugin in [CompanionPlugin::Natives, CompanionPlugin::Control] {
            if bundled(plugin.asset()).is_none() {
                continue;
            }
            let path = dir.path().join(plugin.asset());
            std::fs::write(&path, b"another version's").unwrap();
            assert_eq!(verify_installed(&path, plugin.asset()), Some(false));
            install(plugin, dir.path()).unwrap();
            assert_eq!(verify_installed(&path, plugin.asset()), Some(true));
        }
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

    #[test]
    fn decode_hex_accepts_valid_hex_and_rejects_malformed_input() {
        assert_eq!(decode_hex(""), Some(Vec::new()));
        assert_eq!(decode_hex("0a1b"), Some(vec![0x0a, 0x1b]));
        assert_eq!(
            decode_hex("0A1B"),
            Some(vec![0x0a, 0x1b]),
            "either case decodes"
        );
        assert_eq!(decode_hex("abc"), None, "odd length is malformed");
        assert_eq!(decode_hex("zz"), None, "non-hex characters are malformed");
        assert_eq!(decode_hex("0a 1b"), None, "stray whitespace is malformed");
    }

    /// The baked public key must be well-formed, or every signed release would
    /// fail verification with a confusing "update the app" message. This is the
    /// typo guard on the constant itself.
    #[test]
    fn the_baked_public_key_is_well_formed() {
        assert_eq!(
            PLUGIN_SIGNING_PUBLIC_KEY.len(),
            64,
            "the baked public key must be 64 hex chars"
        );
        assert!(
            PLUGIN_SIGNING_PUBLIC_KEY
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "the baked public key must be lowercase hex"
        );
        let key_bytes: [u8; 32] = decode_hex(PLUGIN_SIGNING_PUBLIC_KEY)
            .and_then(|b| b.try_into().ok())
            .expect("the baked public key must decode to 32 bytes");
        VerifyingKey::from_bytes(&key_bytes)
            .expect("the baked public key must be a valid ed25519 key");
    }

    /// The full verify path against a test-local keypair (the baked key's
    /// private half is a secret and never enters the repo): a real signature
    /// verifies, and any tampering — with the bytes or the signature — fails.
    #[test]
    fn signature_verify_roundtrips_and_detects_tampering() {
        use ed25519_dalek::{Signer, SigningKey};

        // A deterministic, non-weak test key derived from a hash, not the
        // production key.
        let seed: [u8; 32] = Sha256::digest(b"plugin_install test keypair").into();
        let signing_key = SigningKey::from_bytes(&seed);
        let pub_hex: String = signing_key
            .verifying_key()
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        let bytes = b"plugin bytes to sign";
        let sig_hex: String = signing_key
            .sign(bytes)
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        verify_signature_with_key(bytes, &sig_hex, &pub_hex, "Test.asi")
            .expect("a real signature must verify");

        let tampered = b"plugin bytes to sigN";
        assert!(
            verify_signature_with_key(tampered, &sig_hex, &pub_hex, "Test.asi").is_err(),
            "tampered bytes must not verify"
        );

        // Flip one character of the signature itself.
        let mut chars: Vec<char> = sig_hex.chars().collect();
        chars[0] = if chars[0] == '0' { '1' } else { '0' };
        let bad_sig: String = chars.into_iter().collect();
        assert!(
            verify_signature_with_key(bytes, &bad_sig, &pub_hex, "Test.asi").is_err(),
            "a tampered signature must not verify"
        );
    }

    /// A signature made with any key other than the baked one must fail: this
    /// is the regression guard that the install path can't be fooled by an
    /// artifact signed by an attacker's key.
    #[test]
    fn verify_plugin_signature_rejects_a_signature_from_a_foreign_key() {
        use ed25519_dalek::{Signer, SigningKey};

        let seed: [u8; 32] = Sha256::digest(b"attacker key, not the baked one").into();
        let signing_key = SigningKey::from_bytes(&seed);
        let bytes = b"plugin bytes";
        let sig_hex: String = signing_key
            .sign(bytes)
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        let err = verify_plugin_signature(bytes, &sig_hex, "Test.asi")
            .expect_err("a foreign signature must not verify against the baked key");
        assert!(err.contains("did not verify"), "unexpected error: {err}");
    }

    /// Malformed signature hex — odd length, non-hex characters, or the wrong
    /// length — must read as a clear failure, never as a pass.
    #[test]
    fn malformed_signature_hex_is_rejected() {
        use ed25519_dalek::{Signer, SigningKey};

        let seed: [u8; 32] = Sha256::digest(b"plugin_install malformed-sig test").into();
        let signing_key = SigningKey::from_bytes(&seed);
        let bytes = b"plugin bytes";
        let sig_hex: String = signing_key
            .sign(bytes)
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();

        let odd = &sig_hex[..sig_hex.len() - 1];
        assert!(
            verify_signature_with_key(bytes, odd, &sig_hex_of(&signing_key), "Test.asi").is_err(),
            "odd-length signature hex must be rejected"
        );
        let non_hex = "z".repeat(128);
        assert!(
            verify_signature_with_key(bytes, &non_hex, &sig_hex_of(&signing_key), "Test.asi")
                .is_err(),
            "non-hex signature must be rejected"
        );
        let short = &sig_hex[..64];
        assert!(
            verify_signature_with_key(bytes, short, &sig_hex_of(&signing_key), "Test.asi").is_err(),
            "a 32-byte signature must be rejected"
        );
    }

    /// Helper: the test keypair's public half as hex, for the malformed-hex
    /// test (which needs a valid key to isolate the signature-side failure).
    fn sig_hex_of(signing_key: &ed25519_dalek::SigningKey) -> String {
        signing_key
            .verifying_key()
            .to_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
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

    /// `detect_game_dir` / `native_mods_dir` are keyed on the descriptor's
    /// settings layout, not a hard-coded layer id: only a `LauncherConfigJson`
    /// layer's `launcher-config.json` is consulted (VODKA today, plus any
    /// runtime layer declaring the same layout), with `gameDir` feeding the
    /// game folder and `larpExe`'s parent feeding the native mods folder.
    #[test]
    fn launcher_config_layers_resolve_game_dir_and_mods_from_their_config() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("VODKA");
        std::fs::create_dir_all(&root).unwrap();
        let game_dir = dir.path().join("game");
        let vodka_exe = root.join("vodka.exe");
        std::fs::write(
            root.join(contracts::LAUNCHER_CONFIG_JSON),
            serde_json::json!({
                "paths": {
                    "gameDir": game_dir.to_string_lossy(),
                    "larpExe": vodka_exe.to_string_lossy(),
                }
            })
            .to_string(),
        )
        .unwrap();
        let mut app = crate::app::epoch_app();
        app.config.set_root(LayerId::VODKA, root.clone());

        assert_eq!(detect_game_dir(&app), Some((game_dir, "launcher config")));
        assert_eq!(
            native_mods_dir(&app),
            Some((root.join("mods"), "launcher config"))
        );
    }

    /// A non-`LauncherConfigJson` layer does not read a stray launcher config
    /// and does not fall back to its configured root - built-in behavior for
    /// larp-more-better / LARPCity is unchanged: with no running game there
    /// is no game folder to resolve yet.
    #[test]
    fn non_launcher_config_layers_do_not_read_a_launcher_config_or_guess_a_root() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(contracts::LAUNCHER_CONFIG_JSON),
            serde_json::json!({
                "paths": {
                    "gameDir": dir.path().join("game").to_string_lossy(),
                    "larpExe": dir.path().join("larp.exe").to_string_lossy(),
                }
            })
            .to_string(),
        )
        .unwrap();
        let mut app = crate::app::epoch_app();
        app.config
            .set_root(LayerId::LARP_MORE_BETTER, dir.path().to_path_buf());

        assert_eq!(detect_game_dir(&app), None);
        assert_eq!(native_mods_dir(&app), None);
    }

    /// ViceHook runs copies of the plugins, which look for their files where they
    /// were installed, unless it says otherwise.
    #[test]
    fn talks_to_vicehooks_copy_only_while_the_game_runs() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("VODKA");
        let mods = root.join("mods");
        let copy = dir.path().join("Temp").join("ViceHook").join("21516-1");
        for dir in [&mods, &copy] {
            std::fs::create_dir_all(dir).unwrap();
            for file in plugin_files(dir) {
                std::fs::write(file, b"").unwrap();
            }
        }
        std::fs::write(root.join("vodka.exe"), b"").unwrap();
        std::fs::write(
            root.join(contracts::LAUNCHER_CONFIG_JSON),
            serde_json::json!({ "paths": { "larpExe": root.join("vodka.exe") } }).to_string(),
        )
        .unwrap();
        let mut app = crate::app::epoch_app();
        app.config.set_root(LayerId::VODKA, root);
        app.config.runner = Some(LayerId::VODKA);
        app.config.vicehook_plugin_dir = Some(mods.clone());

        // An earlier version talked to the copy.
        let mut loaded = plugin_files(&copy).to_vec();
        loaded.push(mods.join("ViceHook.dll"));
        app.config.vicehook_plugin_dir = Some(copy.clone());
        assert_eq!(talk_to_loaded(&mut app, &loaded), Some(true));
        assert_eq!(app.config.vicehook_plugin_dir, Some(mods.clone()));
        assert_eq!(talk_to_loaded(&mut app, &loaded), Some(false));

        std::fs::write(
            mods.join("ViceHook.log"),
            "GetModuleFileName: a hook did not enable; plugins may see their copy's path",
        )
        .unwrap();
        assert_eq!(talk_to_loaded(&mut app, &loaded), Some(true));
        assert_eq!(app.config.vicehook_plugin_dir, Some(copy.clone()));
        assert_eq!(app.config.kerosene_addon_dir, Some(control_data_dir(&mods)));
        // What's installed is still what the settings are about.
        assert_eq!(status_paths(&app).natives, Some(mods.join(NATIVES_ASSET)));
        assert!(!layer_folders(&app).unwrap().others.contains(&copy));
        assert!(!copy_is_gone(&app));
        std::fs::remove_dir_all(&copy).unwrap();
        assert!(copy_is_gone(&app));

        // An earlier version kept both in its settings.
        app.config.kerosene_addon_dir = Some(control_data_dir(&copy));
        assert!(leave_vicehooks_copy(&mut app));
        assert_eq!(app.config.vicehook_plugin_dir, Some(mods.clone()));
        assert_eq!(app.config.kerosene_addon_dir, Some(control_data_dir(&mods)));
        assert!(!leave_vicehooks_copy(&mut app));
    }

    /// Darner reads two folders, so plugins that are in the game's already are
    /// completed there, and a second set is taken out of use.
    #[test]
    fn darner_gets_one_set_of_plugins() {
        let (home, game) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        crate::runner::set_localappdata_for_test(home.path());
        std::fs::write(game.path().join("darner.exe"), b"").unwrap();
        let mut app = crate::app::epoch_app();
        app.config
            .set_root(LayerId::DARNER, game.path().to_path_buf());
        app.config.runner = Some(LayerId::DARNER);
        let own = home.path().join("darner").join("mods");
        let beside = game.path().join("mods");
        assert_eq!(native_mods_dir(&app).unwrap().0, own);

        for dir in [&own, &beside] {
            std::fs::create_dir_all(dir).unwrap();
            for file in [NATIVES_ASSET, "ViceHook.dll", "someone-elses.asi"] {
                std::fs::write(dir.join(file), b"").unwrap();
            }
        }
        assert_eq!(native_mods_dir(&app).unwrap().0, beside);
        assert!(needs_no_loader(&beside));
        assert!(
            layer_folders(&app)
                .unwrap()
                .second
                .is_some_and(|dir| dir == own)
        );
        set_second_aside(LayerId::DARNER, &beside).unwrap();
        assert!(!has_plugins(&own));
        assert!(own.join("ViceBenchNatives.asi.off").is_file());
        assert!(own.join("someone-elses.asi").is_file());
        assert!(has_plugins(&beside));
        // Its own folder is never the second one.
        set_second_aside(LayerId::DARNER, &own).unwrap();
        set_second_aside(LayerId::VODKA, &beside).unwrap();
    }

    /// The launcher warns about a plugin that's in both folders.
    #[test]
    fn the_plugins_from_before_a_native_build_are_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let (old, new) = (root.join("bin").join("mods"), root.join("mods"));
        for folder in [&old, &new] {
            std::fs::create_dir_all(folder).unwrap();
            for file in [NATIVES_ASSET, "Kerosene.asi", "ViceHook.dll"] {
                std::fs::write(folder.join(file), b"").unwrap();
            }
        }
        std::fs::write(old.join(CONTROL_ASSET), b"").unwrap();
        std::fs::write(old.join("Somebodys.asi"), b"").unwrap();
        let loader = root.join("bin").join("xinput1_4.dll");
        std::fs::write(&loader, b"").unwrap();

        // The game still runs from `bin`: that's the folder in use.
        set_old_plugins_aside(&new);
        assert!(old.join("Kerosene.asi").is_file() && loader.is_file());

        let program = LayerId::LARP_MORE_BETTER.default_target_exe();
        std::fs::write(root.join(program), b"").unwrap();
        std::fs::write(root.join(contracts::NATIVE_BUILD_SIGNS[0]), b"").unwrap();
        set_old_plugins_aside(&new);
        for file in [NATIVES_ASSET, "Kerosene.asi", "ViceHook.dll"] {
            assert!(!old.join(file).exists());
            assert!(old.join(format!("{file}.off")).is_file());
            assert!(new.join(file).is_file());
        }
        assert!(!loader.exists());
        // Not in the new folder yet, and not ours.
        assert!(old.join(CONTROL_ASSET).is_file());
        assert!(old.join("Somebodys.asi").is_file());
    }

    /// A layer that moved to a native build loads nothing from `bin` anymore, so
    /// plugins from before are asked for again and not talked to.
    #[test]
    fn a_native_builds_plugins_are_beside_its_program() {
        for layer in [LayerId::LARP_MORE_BETTER, LayerId::LARP_CITY] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let (old, new) = (root.join("bin").join("mods"), root.join("mods"));
            std::fs::create_dir_all(&old).unwrap();
            std::fs::write(root.join("bin").join(contracts::LARP_EXE), b"old").unwrap();
            std::fs::write(old.join(NATIVES_ASSET), b"").unwrap();
            let mut app = crate::app::epoch_app();
            app.config.set_root(layer, root.to_path_buf());
            app.config.runner = Some(layer);
            app.config.vicehook_plugin_dir = Some(old.clone());
            app.config.kerosene_addon_dir = Some(control_data_dir(&old));
            assert_eq!(native_mods_dir(&app).unwrap().0, old);
            assert!(!leave_other_copies(&mut app));

            // Converted, with the old program still there.
            std::fs::write(root.join(contracts::LARP_EXE), b"new").unwrap();
            std::fs::write(root.join("larp-manifest.json"), b"{}").unwrap();
            assert_eq!(native_mods_dir(&app).unwrap().0, new);
            assert!(leave_other_copies(&mut app));
            assert_eq!(app.config.vicehook_plugin_dir, None);
            assert_eq!(app.config.kerosene_addon_dir, None);
            let folders = layer_folders(&app).unwrap();
            assert_eq!(folders.mods, new);
            assert!(folders.others.contains(&old));

            // Installed again, and still set to the old folder.
            std::fs::create_dir_all(&new).unwrap();
            for file in [NATIVES_ASSET, "ViceHook.dll"] {
                std::fs::write(new.join(file), b"").unwrap();
            }
            app.config.vicehook_plugin_dir = Some(old.clone());
            assert!(leave_other_copies(&mut app));
            assert_eq!(app.config.vicehook_plugin_dir, Some(new));
        }
    }

    #[test]
    fn a_layers_own_mods_folder_needs_no_loader_only_its_switch() {
        let home = tempfile::tempdir().unwrap();
        crate::runner::set_localappdata_for_test(home.path());
        crate::runtime_registry::inject_standard_test_layers();
        let mods = home.path().join("own").join("mods");
        assert!(needs_no_loader(&mods));
        assert!(!needs_no_loader(home.path()));
        let file = home.path().join("own").join("own-settings.txt");
        switch_mods_on(&mods).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "OWN_MODS=1\r\n");
        std::fs::write(&file, "A=2\r\nOWN_MODS=0\r\nB=3\r\n").unwrap();
        switch_mods_on(&mods).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "A=2\r\nB=3\r\nOWN_MODS=1\r\n"
        );
    }

    #[test]
    fn the_plugin_folders_follow_the_layer_unless_set_by_hand() {
        let (larp, vodka) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let bin = larp.path().join(contracts::BIN_DIR);
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(contracts::LARP_EXE), "").unwrap();
        let exe = vodka.path().join("vodka.exe");
        std::fs::write(
            vodka.path().join(contracts::LAUNCHER_CONFIG_JSON),
            serde_json::json!({ "paths": { "larpExe": exe } }).to_string(),
        )
        .unwrap();
        let (in_larp, in_vodka) = (bin.join("mods"), vodka.path().join("mods"));
        let mut app = crate::app::epoch_app();
        app.config
            .set_root(LayerId::VODKA, vodka.path().to_path_buf());
        app.config
            .set_root(LayerId::LARP_MORE_BETTER, larp.path().to_path_buf());
        app.config.vicehook_plugin_dir = Some(in_larp.clone());
        app.config.kerosene_addon_dir = Some(control_data_dir(&in_larp));
        app.config.runner = Some(LayerId::VODKA);
        follow_layer(&mut app);
        assert_eq!(app.config.vicehook_plugin_dir, Some(in_vodka.clone()));
        assert_eq!(
            app.config.kerosene_addon_dir,
            Some(control_data_dir(&in_vodka))
        );
        let mine = larp.path().join("mine");
        app.config.vicehook_plugin_dir = Some(mine.clone());
        app.config.runner = Some(LayerId::LARP_MORE_BETTER);
        follow_layer(&mut app);
        assert_eq!(app.config.vicehook_plugin_dir, Some(mine));
    }

    /// A layer VIceBench doesn't know gets its plugins in its own folder, with
    /// VODKA installed as well, or none until the game has run.
    #[test]
    fn another_layer_never_gets_vodkas_folder() {
        crate::runtime_registry::inject_standard_test_layers();
        let layer = LayerId::all()
            .into_iter()
            .find(|layer| layer.descriptor().id == "runtime_scan")
            .unwrap();
        let (vodka, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(
            vodka.path().join(contracts::LAUNCHER_CONFIG_JSON),
            r#"{"paths":{"gameDir":"C:\\Game","larpExe":"C:\\Vodka\\vodka.exe"}}"#,
        )
        .unwrap();
        let mut app = crate::app::epoch_app();
        app.config
            .set_root(LayerId::VODKA, vodka.path().to_path_buf());
        app.config.set_root(layer, other.path().to_path_buf());
        app.config.runner = Some(layer);
        assert_eq!(native_mods_dir(&app), None);
        std::fs::write(other.path().join(layer.default_target_exe()), "").unwrap();
        assert_eq!(native_mods_dir(&app).unwrap().0, other.path().join("mods"));
    }

    /// larp-more-better's folder is known without the game running, and the
    /// plugins go wherever its loader will find them.
    #[test]
    fn larp_more_better_is_found_while_the_game_is_closed() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(contracts::LARP_EXE), b"").unwrap();
        let mut app = crate::app::epoch_app();
        app.config.runner = Some(LayerId::LARP_MORE_BETTER);
        app.config
            .set_root(LayerId::LARP_MORE_BETTER, dir.path().to_path_buf());

        assert_eq!(detect_game_dir(&app), Some((bin.clone(), "install folder")));
        let mods = |app: &App| native_mods_dir(app).unwrap().0;
        assert_eq!(mods(&app), bin.join("mods"));

        // Kerosene installed by hand, the way its own guide says.
        let root_mods = dir.path().join("mods");
        std::fs::create_dir_all(&root_mods).unwrap();
        std::fs::write(root_mods.join("ViceHook.dll"), b"").unwrap();
        assert_eq!(mods(&app), root_mods);

        for file in ["xinput1_4.dll", "vise_core.dll", "vise-bundle.json"] {
            std::fs::write(bin.join(file), b"").unwrap();
        }
        assert_eq!(mods(&app), bin.join("plugins"));
    }

    /// A runtime layer from `layers.json` is part of [`LayerId::all`], so the
    /// descriptor-driven checks see it the same way as a built-in (with the
    /// standard test layers: a script-launched `Generic` layer resolves from
    /// the running process only, just like the built-in larp layers).
    #[test]
    fn runtime_layers_use_their_descriptor_shape_for_game_dir_and_mods() {
        crate::runtime_registry::inject_standard_test_layers();
        let runtime: LayerId = serde_json::from_str(r#""runtime_generic""#).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::epoch_app();
        app.config.set_root(runtime, dir.path().to_path_buf());

        assert_eq!(detect_game_dir(&app), None);
        assert_eq!(native_mods_dir(&app), None);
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
