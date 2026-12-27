//! Which compatibility layer ViceBench is benchmarking: the four built-ins
//! (VODKA Continued, larp-more-better, LARPCity, Darner) plus any runtime layer loaded from
//! `layers.json` (see [`crate::runtime_registry`]). All run the game's story
//! mode through the same title, but they differ in where they install, where
//! their `settings.ini` lives, what their window caption's stats marker looks
//! like, and which process runs the title (VODKA maps it into its own program,
//! larp-more-better and LARPCity into `larp.exe`, so that's the process to
//! watch). Everything that differs
//! per layer is one per-layer descriptor in the registry, so the rest of the
//! app never branches on the layer by name.
//!
//! The layer in effect is picked once at launch: a manual pick in App
//! settings always wins and is remembered; with no pick, whichever
//! layer's install folder is found first is used (VODKA checked first,
//! so a machine with several keeps benchmarking VODKA until the person
//! switches).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config_snapshot;

/// The external contracts ViceBench depends on: every process name, window
/// caption marker, and file path shape it expects from the layers it drives.
/// These are the riskiest strings in the codebase — when an upstream layer
/// renames a process, changes a caption, or moves a settings file, these are
/// the values that go stale, and the app fails silently (a process never
/// found, a caption never matched, a settings file never resolved).
///
/// They live here, in one place, so the coupling is explicit and the tests
/// pin them: an accidental edit to any value fails a test instead of
/// shipping. Each constant documents which layer(s) it belongs to and where
/// it's consumed. ViceBench drives each layer's own launcher per run (a
/// creator-settings run relaunches the game with the layer's launcher), so
/// the launch arguments are part of the same pin; PresentMon is the only
/// other process ViceBench spawns (see [`crate::presentmon`]). PresentMon's
/// pinned GitHub release — the repo, tag, asset name and checksum
/// [`crate::presentmon_install`] downloads and verifies — is pinned here
/// too: it's exactly as fragile as a layer renaming a process or moving a
/// settings file, just drifting upstream on GitHub instead of on the
/// person's machine.
///
/// Crate-visible (not just `runner`-private) because the settings-apply
/// machinery in [`crate::settings_apply`] builds the same file layouts
/// (`data\`, the placeholder title id) and must read them from this one
/// place, never re-spell them.
pub(crate) mod contracts {
    // -- Process names ---------------------------------------------------------
    //
    // The executable ViceBench watches for each layer
    // ([`crate::runner::LayerId::default_target_exe`]), matched
    // case-insensitively against running processes by
    // [`crate::process_util::ProcessWatch`].

    /// The title's own executable. A layer loads it into its own process, so it
    /// says where the game is and not what to watch.
    pub const TITLE_EXE: &str = "game_scarlett_master.exe";
    /// Both larp layers map the title in-process into this executable, so it
    /// is both the process to watch and the `bin\` install marker
    /// ([`crate::runner::LayerId::has_root_marker`]).
    pub const LARP_EXE: &str = "larp.exe";

    // -- Window caption markers ---------------------------------------------------
    //
    // The stats suffix each layer appends to its window caption every frame,
    // searched for with `rfind` by [`crate::window_util::parse_caption_stats`]
    // ([`crate::runner::LayerId::caption_marker`]). The trailing space is part
    // of the contract: the numbers follow it directly.

    /// VODKA and larp-more-better both write `" | larp 87 fps …"`.
    pub const LARP_CAPTION_MARKER: &str = "| larp ";
    /// LARPCity writes `" | LarpCity <build> 87 fps …"`, with a build token
    /// between the marker and the numbers.
    pub const LARPCITY_CAPTION_MARKER: &str = "| LarpCity ";

    // -- Install-folder markers ----------------------------------------------------
    //
    // The files that identify each layer's install folder
    // ([`crate::runner::LayerId::has_root_marker`]).

    /// VODKA's program, which it loads the title into. VODKA itself was shut
    /// down; VODKA Continued goes over the same folder with names of its own.
    pub const VODKA_EXE: &str = "vodka-continued.exe";
    /// What [`VODKA_EXE`] was called in VODKA itself.
    pub const VODKA_OLD_EXE: &str = "vodka.exe";
    pub const VODKA_LAUNCHER_EXE: &str = "vodka-continued-launcher.exe";
    /// What [`VODKA_LAUNCHER_EXE`] was called before, the last one first.
    pub const VODKA_OLD_LAUNCHER_EXES: &[&str] = &["vodka-launcher.exe", "larp-launcher.exe"];
    /// Darner is one program, without a launcher.
    pub const DARNER_EXE: &str = "darner.exe";
    /// Where VODKA's launcher keeps its config, under `%APPDATA%`. Older ones
    /// had it beside the launcher.
    pub const VODKA_CONFIG_DIR: &str = "app.skuza.vodka";
    /// larp-more-better's launcher since 0.7. The same argument as VODKA's starts
    /// the game.
    pub const LMB_LAUNCHER_EXE: &str = "larp-launcher.exe";
    /// The `bin\` subfolder both larp layers run their executable from.
    pub const BIN_DIR: &str = "bin";
    /// What a native build has beside its program: the record of how the game was
    /// converted, or the runtime the converted game runs on. Either one tells it
    /// from a program that's only passing through a folder.
    pub const NATIVE_BUILD_SIGNS: &[&str] = &["larp-manifest.json", "larp_runtime.dll"];
    /// The script a native build is started with, written when it's converted.
    pub const NATIVE_LAUNCH_SCRIPT: &str = "launch-larp.ps1";
    /// What larp-more-better calls [`LARP_EXE`] in the builds it ships for
    /// particular processors. Its launcher picks one of them to run.
    pub const LARP_EXE_VARIANTS: &[&str] = &["larp-znver5.exe", "larp-alderlake.exe"];
    /// larp-more-better's launcher ships this F10 options template; LARPCity
    /// never does, which is what separates the two layers that share
    /// [`LARP_EXE`].
    pub const SETTINGS_TEMPLATE_INI: &str = "settings-template.ini";

    // -- Launch arguments ------------------------------------------------------
    //
    // How ViceBench launches each layer for a run
    // ([`crate::launch::launch_command`]).

    /// Stands for the game's own program in a layer's arguments, for a layer
    /// that has to be told where it is with every start.
    pub const GAME_ARG: &str = "{game}";
    /// How Darner starts a game that isn't in its own folder. Which console it is
    /// stays the choice in its own settings.
    pub const DARNER_LAUNCH_ARGS: &[&str] = &["run", GAME_ARG, "--execute"];
    pub const DARNER_DATA: &str = "%LOCALAPPDATA%\\darner\\data";
    /// The folder Darner puts a second `darner.exe` in, which runs the game.
    pub const DARNER_NATIVE_DIR: &str = "native";
    /// VODKA's launcher takes `--play` to start the game with its saved config.
    pub const VODKA_LAUNCH_ARG: &str = "--play";
    /// Both larp layers launch through their `bin\launch.ps1` PowerShell script.
    pub const LAUNCH_SCRIPT: &str = "launch.ps1";
    /// The PowerShell executable (`powershell.exe`) that runs `launch.ps1`.
    pub const POWERSHELL_EXE: &str = "powershell.exe";
    /// larp-more-better's `launch.ps1` accepts `-DataRoot <folder>` to read the
    /// game's saves and settings from `<folder>\data` in place of its install's
    /// `data\` — what a creator-settings run points at its throwaway copy.
    pub const DATA_ROOT_ARG: &str = "-DataRoot";

    // -- Settings-file layout --------------------------------------------------------
    //
    // Where each layer keeps `settings.ini`
    // ([`crate::runner::LayerId::resolve_settings_ini`]).

    /// VODKA's launcher config, which owns the `dataDir` the settings file
    /// lives under.
    pub const LAUNCHER_CONFIG_JSON: &str = "launcher-config.json";
    /// The data subfolder under a layer root (both larp layers).
    pub const DATA_DIR: &str = "data";
    /// The settings file itself, under the title-id subdirectory.
    pub const SETTINGS_INI: &str = "settings.ini";
    /// The placeholder title id used when no title dir exists yet, so saving
    /// creates the file (larp-more-better).
    pub const PLACEHOLDER_TITLE_ID: &str = "00000000";
    /// Title ids are 8-hex-named subdirectories of `data\`
    /// (larp-more-better).
    pub const TITLE_ID_HEX_LEN: usize = 8;
    /// The folder LARPCity's bundled launchers point `%LOCALAPPDATA%` at
    /// (`%LOCALAPPDATA%\larp\data\…`). The title-id subdirectory itself is
    /// [`crate::config_snapshot::SETTINGS_SUBDIR`], owned by that module.
    pub const LOCALAPPDATA_LARP_DIR: &str = "larp";

    // -- PresentMon install ---------------------------------------------------------
    //
    // The pinned GitHub release ViceBench downloads PresentMon from
    // ([`crate::presentmon_install`]). PresentMon ships no `.sig` or
    // `SHA256SUMS` asset, so the checksum pin below IS the authenticity
    // anchor, checked before anything is written. These are exactly as
    // fragile as the layer contracts above: if GameTechDev renames or
    // reshapes the release asset, or the tag moves, the pin goes stale.

    /// The repo whose releases carry the PresentMon console application.
    pub const PRESENTMON_REPO: &str = "GameTechDev/PresentMon";
    /// The pinned release tag. Pinned (not "latest") so the SHA-256 pin below
    /// always matches the bytes the download URL serves.
    pub const PRESENTMON_TAG: &str = "v2.6.0";
    /// The console-application asset for this tag (see
    /// `README-ConsoleApplication.md` in the PresentMon repo — the GUI's own
    /// "PresentMon Capture Application" is a separate, service-backed thing;
    /// this is the standalone CLI binary VIceBench drives as a child
    /// process).
    pub const PRESENTMON_ASSET: &str = "PresentMon-2.6.0-x64.exe";
    /// Pinned SHA-256 (lowercase hex) of the asset above, verified against
    /// two independent downloads of the published release asset. UPDATE this
    /// whenever [`PRESENTMON_TAG`] moves to a new release — a stale pin fails
    /// the install with a clear message rather than silently installing
    /// wrong bytes.
    pub const PRESENTMON_PINNED_SHA256: &str =
        "b2a706bc6ad475749e3b7e3409263aa1e6906d45bdcf993f6dbc0f660188f1af";
    /// The exe name ViceBench writes the download under, regardless of the
    /// version-stamped asset name — [`crate::presentmon::find_presentmon`]
    /// and the command template's `{exe}` both expect a plain
    /// `PresentMon.exe`.
    pub const PRESENTMON_EXE_NAME: &str = "PresentMon.exe";

    // -- Auto-detect locations --------------------------------------------------------
    //
    // Where layers are commonly dropped or installed, probed before asking
    // the person to browse ([`crate::runner::LayerId::autodetect_root`]).

    /// The drives probed, in order.
    pub const AUTODETECT_DRIVES: &[&str] = &["C:", "D:", "E:"];
    /// The desktop folder under `USERPROFILE` probed for each layer.
    pub const DESKTOP_DIR: &str = "Desktop";
    /// Conventional install folder names per layer, probed on each drive.
    pub const VODKA_INSTALL_FOLDERS: &[&str] = &[
        "VODKA",
        "VODKA Continued",
        "vodka-continued",
        "vodka-continued-win64",
        "Games\\VODKA",
        "Games\\VODKA Continued",
        "Games\\vodka-continued",
        "Program Files\\VODKA",
    ];
    pub const DARNER_INSTALL_FOLDERS: &[&str] = &["Darner", "Games\\Darner"];
    pub const LARP_MORE_BETTER_INSTALL_FOLDERS: &[&str] = &[
        "larp-more-better",
        "LarpMoreBetter",
        "Games\\LarpMoreBetter",
        "Games\\larp-more-better",
        "Program Files\\larp-more-better",
    ];
    pub const LARP_CITY_INSTALL_FOLDERS: &[&str] = &[
        "LARPCity",
        "Larp",
        "Games\\LARPCity",
        "Games\\Larp",
        "Program Files\\LARPCity",
        "Program Files\\Larp",
    ];
    /// The `%LOCALAPPDATA%` folder names the two larp layers' installers use
    /// (their bundled launchers live there on a normal install); VODKA's
    /// launcher is unpacked wherever the person put it.
    pub const LOCALAPPDATA_LARP_MORE_BETTER_DIR: &str = "larp-more-better";
    pub const LOCALAPPDATA_LARP_CITY_DIR: &str = "CNF-Larp-Community";
}

/// A layer's stable identity: the descriptor id ("vodka",
/// "larpmorebetter", "larpcity", or a future layer's own id), as a
/// `'static` string rather than a closed enum variant — so a layer can be
/// registered (added to [`LAYERS`]) without this type changing at all.
///
/// Wraps `&'static str` rather than an owned `String` so the three built-in
/// identities stay `const`-constructible (see [`LayerId::VODKA`] etc.) and
/// `Copy`, matching how the closed enum this replaces used to behave
/// everywhere it was passed around. [`descriptor`](LayerId::descriptor) is
/// the one lookup that replaces the old enum match: a registry scan instead
/// of a closed set of arms.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct LayerId(&'static str);

impl std::fmt::Debug for LayerId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl Serialize for LayerId {
    /// Serializes as its bare id string — the same wire token the old
    /// `#[serde(rename_all = "lowercase")]` enum produced ("vodka" etc.),
    /// pinned by [`tests::descriptor_ids_match_the_serde_wire_tokens`].
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for LayerId {
    /// Accepts only a string matching a registered id — a built-in [`LAYERS`]
    /// id or a runtime-registered one (see [`crate::runtime_registry`]) — so a
    /// persisted config can name any layer this process knows about. An
    /// unknown id is a deserialize error (an on-disk config can't name a
    /// layer this build doesn't know), not a silently-unrecognized value.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        if let Some(desc) = LAYERS.iter().find(|desc| desc.id == s) {
            return Ok(LayerId(desc.id));
        }
        if let Some(desc) = crate::runtime_registry::find_runtime(&s) {
            return Ok(LayerId(desc.id));
        }
        Err(serde::de::Error::custom(format!("unknown layer id {s:?}")))
    }
}

/// Reads a layer that may be one this VIceBench doesn't know, from another
/// `layers.json` or a newer version, as none. For files that hold much more
/// than the layer: they shouldn't become unreadable over it.
pub(crate) fn known_layer<'de, D: serde::Deserializer<'de>>(
    from: D,
) -> Result<Option<LayerId>, D::Error> {
    let id = Option::<String>::deserialize(from)?;
    Ok(id.and_then(|id| serde_json::from_value(serde_json::Value::String(id)).ok()))
}

impl LayerId {
    /// VODKA — the layer ViceBench was built for.
    pub const VODKA: LayerId = LayerId("vodka");
    /// larp-more-better — the general-purpose in-process runtime, with
    /// the widest picture-settings surface (HDR grading, ray
    /// reconstruction, and more).
    pub const LARP_MORE_BETTER: LayerId = LayerId("larpmorebetter");
    /// LARPCity — the third layer, mapped in-process.
    pub const LARP_CITY: LayerId = LayerId("larpcity");
    /// Darner — one program that's told which game to run.
    pub const DARNER: LayerId = LayerId("darner");

    /// The static descriptor for this layer — a registry lookup (Phase 1b),
    /// replacing Phase 1a's one remaining enum match. Every data accessor
    /// below delegates to it, so "what a layer is" lives in one place. The
    /// built-in [`LAYERS`] table is scanned first (the fast path, lock-free,
    /// so the three built-ins behave exactly as before); a runtime-registered
    /// layer (see [`crate::runtime_registry`]) is scanned second. Panics only
    /// if `self` names an id absent from both, which can't happen for a
    /// `LayerId` built through [`LayerId::ALL`]/[`LayerId::all`] or
    /// deserialized (deserialize already rejects an unregistered id).
    pub fn descriptor(self) -> &'static LayerDescriptor {
        if let Some(desc) = LAYERS.iter().find(|d| d.id == self.0) {
            return desc;
        }
        crate::runtime_registry::find_runtime(self.0)
            .unwrap_or_else(|| panic!("no registered layer descriptor for id {:?}", self.0))
    }

    /// All built-in layers, in the order auto-detection checks them: VODKA
    /// first, so an existing VODKA setup keeps working untouched when
    /// another layer is installed alongside it. larp-more-better is
    /// checked before LARPCity because the two share `bin\larp.exe` as a
    /// root marker; larp-more-better's marker is the stricter of the two
    /// (it also requires `bin\settings-template.ini`, which LARPCity
    /// never ships), so checking it first means an larp-more-better
    /// folder is never mistaken for LARPCity's.
    pub const ALL: [LayerId; 4] = [
        Self::VODKA,
        Self::LARP_MORE_BETTER,
        Self::LARP_CITY,
        Self::DARNER,
    ];

    /// Every registered layer, in the order auto-detection checks them: the
    /// built-ins (in [`LayerId::ALL`] order) first, then any
    /// runtime-registered layers (see [`crate::runtime_registry`]) in their
    /// `layers.json` order. This is what production code iterates — the
    /// runner picker, the config's layer-root re-guess, the game scan, the
    /// snapshot's `runner_options` — so a runtime layer is picked up
    /// everywhere without a code change. The const [`LayerId::ALL`] stays the
    /// built-ins only, which the contract-pinning tests iterate (they
    /// must stay byte-identical and immune to a runtime registry).
    pub fn all() -> Vec<LayerId> {
        let mut ids: Vec<LayerId> = Self::ALL.to_vec();
        for id in crate::runtime_registry::runtime_ids() {
            ids.push(LayerId(id));
        }
        ids
    }
}

/// The per-layer strategy [`LayerId::resolve_settings_ini`] dispatches on —
/// a closed, small set of genuinely different algorithms (not layer
/// identity: a future layer reuses whichever of these its install actually
/// follows, rather than earning a new arm). See that method's doc comment
/// for what each strategy does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingsLayout {
    LauncherConfigJson,
    TitleIdScan,
    BundledOrLocalAppdata,
    /// Darner's, in its own folder under `%LOCALAPPDATA%` wherever it's
    /// installed. It says itself which settings there are: see
    /// [`crate::described_settings`].
    #[serde(skip)]
    DescribesItself,
    /// A layer whose install shape ViceBench doesn't know: `settings.ini` is
    /// resolved to the install root (`<root>\settings.ini`), so saving creates
    /// it there. The default for a runtime-registered layer (see
    /// [`crate::runtime_registry`]) that doesn't name one of the three known
    /// shapes — its layout is whatever its `layers.json` entry says, else this.
    #[default]
    Generic,
}

/// Everything that *describes* a layer — the data a layer differs by.
/// The built-ins are the `const` descriptors below, composing
/// [`LAYERS`]; [`LayerId`]'s data accessors delegate to them, so "what a
/// layer is" lives in one place. Phase 1a (behavior-preserving) extracted
/// this shape with the old closed `Runner` enum's `descriptor` method as its
/// one remaining enum match; Phase 1b (`docs/port-agnostic-plan.md`)
/// replaces both the match and the enum with [`LayerId::descriptor`], a
/// lookup, so a new layer is a new entry in [`LAYERS`], not a new enum
/// variant.
pub struct LayerDescriptor {
    /// Stable slug — the serde wire token [`LayerId`] serializes as. Used by
    /// the run-record CSV and the persisted override map. Pinned against
    /// serde by [`tests::descriptor_ids_match_the_serde_wire_tokens`].
    pub id: &'static str,
    pub display_name: &'static str,
    pub blurb: &'static str,
    /// The process ViceBench watches by default.
    pub target_exe: &'static str,
    /// The stats suffix the layer appends to its window caption.
    pub caption_marker: &'static str,
    /// Conventional install-folder names probed on each drive.
    pub install_folders: &'static [&'static str],
    /// `%LOCALAPPDATA%` folder names the layer's installer uses (empty = none).
    pub local_appdata_folders: &'static [&'static str],
    /// The install-folder marker, as data.
    pub marker: MarkerSpec,
    /// How a run starts the layer, as data.
    pub launch: LaunchSpec,
    /// Upstream registry source (see `registry_update::source_for`).
    pub registry_repo: &'static str,
    pub registry_ref: &'static str,
    /// Gitea/Forgejo host for non-GitHub repos; `None` = GitHub raw.
    pub registry_host: Option<&'static str>,
    /// The vendored, offline-baseline copy of this layer's upstream
    /// `crates/larp-game/src/settings.rs` — parsed at runtime by
    /// [`crate::registry_update::parse_settings`] into the same
    /// [`crate::registry_update::ParsedRegistry`] shape a fetched override
    /// parses into, so [`crate::settings_ini`] consumes every layer, vendored
    /// or overridden, through one path (Phase 1b §3c).
    pub settings_source: &'static str,
    /// The registry snapshot fixture's key for this layer (the vendored
    /// module's own name shape, e.g. "larp_more_better" — not the wire id
    /// "larpmorebetter"), so the demo-parity snapshot's key names stay
    /// stable across this phase.
    pub snapshot_key: &'static str,
    /// Which `settings.ini`-finding algorithm this layer's install follows
    /// (see [`LayerId::resolve_settings_ini`]).
    pub settings_layout: SettingsLayout,
    /// Whether this layer treats its `Target::OutputSize` setting
    /// (Resolution) as an ordinary file setting, editable in
    /// [`crate::settings_ini::ini_settings`], rather than a launch-only one
    /// shown in [`crate::settings_ini::launch_only_settings`]. `false` for
    /// VODKA (Resolution is passed via `LARP_RESOLUTION` at launch, not
    /// written into `settings.ini`); `true` for larp-more-better and
    /// LARPCity, whose own docs have people edit `resolution` in
    /// `settings.ini` directly. The parser's generic `at_launch` derivation
    /// (any `OutputSize` target) is the same for all three layers — this
    /// flag is what actually varies per layer, not a parser quirk.
    pub output_size_is_file_setting: bool,
    /// The folder this layer loads native mods from by itself, wherever it's
    /// installed. `%LOCALAPPDATA%` at the start is filled in. `None` when they
    /// load from beside its program, with Kerosene's loader.
    pub mods_folder: Option<&'static str>,
    /// A settings file and the `KEY=value` line in it that this layer needs
    /// before it loads any mods.
    pub mods_switch: Option<(&'static str, &'static str)>,
}

/// Fills in `%LOCALAPPDATA%` at the start of a path in a layer's description.
pub(crate) fn filled_in(path: &str) -> Option<PathBuf> {
    match path.strip_prefix("%LOCALAPPDATA%") {
        Some(rest) => Some(
            rest.split(['\\', '/'])
                .filter(|part| !part.is_empty())
                .fold(local_appdata_dir()?, |dir, part| dir.join(part)),
        ),
        None => Some(PathBuf::from(path)),
    }
}

/// The install-folder marker as data. Each path is a segment list relative
/// to the folder root, spelled from the pinned [`contracts`] constants.
/// [`LayerId::has_root_marker`] evaluates this generically: every `required`
/// path must exist, at least one `any_of` path must exist (when non-empty),
/// and no `forbidden` path may exist.
pub struct MarkerSpec {
    /// Every listed path must be a file.
    pub required: &'static [&'static [&'static str]],
    /// At least one listed path must be a file (empty = no requirement).
    pub any_of: &'static [&'static [&'static str]],
    /// None of the listed paths may be a file.
    pub forbidden: &'static [&'static [&'static str]],
}

/// How a run starts the layer (see [`crate::launch::launch_command`]).
pub struct LaunchSpec {
    /// The layer's own launcher executable, relative to the install folder.
    /// `None` when the layer runs through a script instead (both larp layers).
    pub launcher: Option<&'static str>,
    /// The launch script, relative to the install folder. `None` when the
    /// layer runs through its own launcher executable instead (VODKA).
    pub script: Option<&'static [&'static str]>,
    /// Fixed arguments the launcher executable always gets (VODKA's `--play`).
    /// [`contracts::GAME_ARG`] in them stands for the game's own program.
    pub launcher_args: &'static [&'static str],
    /// Whether the layer's launch script accepts `-DataRoot <folder>`
    /// (larp-more-better only).
    pub data_root: bool,
}

const VODKA: LayerDescriptor = LayerDescriptor {
    id: "vodka",
    display_name: "VODKA Continued",
    blurb: "Carries on VODKA, which was shut down. A folder with the last VODKA in it works too.",
    target_exe: contracts::VODKA_EXE,
    caption_marker: contracts::LARP_CAPTION_MARKER,
    install_folders: contracts::VODKA_INSTALL_FOLDERS,
    local_appdata_folders: &[],
    marker: MarkerSpec {
        required: &[],
        any_of: &[
            &[contracts::VODKA_EXE],
            &[contracts::VODKA_LAUNCHER_EXE],
            &[contracts::VODKA_OLD_EXE],
            &[contracts::VODKA_OLD_LAUNCHER_EXES[0]],
        ],
        forbidden: &[],
    },
    launch: LaunchSpec {
        launcher: Some(contracts::VODKA_LAUNCHER_EXE),
        script: None,
        launcher_args: &[contracts::VODKA_LAUNCH_ARG],
        data_root: false,
    },
    registry_repo: "mr.undead/vodka-continued",
    registry_ref: "main",
    registry_host: Some("git.gtahub.st"),
    settings_source: include_str!("vendor/settings_registry.rs"),
    snapshot_key: "vodka",
    settings_layout: SettingsLayout::LauncherConfigJson,
    output_size_is_file_setting: false,
    mods_folder: None,
    mods_switch: None,
};

const LARP_MORE_BETTER: LayerDescriptor = LayerDescriptor {
    id: "larpmorebetter",
    display_name: "larp-more-better",
    blurb: "Maps the title in-process into larp.exe; the general-purpose runtime with the widest settings surface.",
    target_exe: contracts::LARP_EXE,
    caption_marker: contracts::LARP_CAPTION_MARKER,
    install_folders: contracts::LARP_MORE_BETTER_INSTALL_FOLDERS,
    local_appdata_folders: &[contracts::LOCALAPPDATA_LARP_MORE_BETTER_DIR],
    marker: MarkerSpec {
        required: &[&[contracts::BIN_DIR, contracts::LARP_EXE]],
        any_of: &[
            &[contracts::BIN_DIR, contracts::SETTINGS_TEMPLATE_INI],
            &[crate::lmb_toml::FILE],
            &[contracts::LMB_LAUNCHER_EXE],
        ],
        forbidden: &[&[contracts::LAUNCHER_CONFIG_JSON]],
    },
    launch: LaunchSpec {
        launcher: None,
        script: Some(&[contracts::BIN_DIR, contracts::LAUNCH_SCRIPT]),
        launcher_args: &[],
        data_root: true,
    },
    registry_repo: "larp-more-better/larp-more-better",
    registry_ref: "main",
    registry_host: None,
    settings_source: include_str!("vendor/larp_more_better_settings_registry.rs"),
    snapshot_key: "larp_more_better",
    settings_layout: SettingsLayout::TitleIdScan,
    output_size_is_file_setting: true,
    mods_folder: None,
    mods_switch: None,
};

const LARP_CITY: LayerDescriptor = LayerDescriptor {
    id: "larpcity",
    display_name: "LARPCity",
    blurb: "Maps the title in-process into larp.exe; VIceBench watches larp.exe.",
    target_exe: contracts::LARP_EXE,
    caption_marker: contracts::LARPCITY_CAPTION_MARKER,
    install_folders: contracts::LARP_CITY_INSTALL_FOLDERS,
    local_appdata_folders: &[contracts::LOCALAPPDATA_LARP_CITY_DIR],
    marker: MarkerSpec {
        required: &[&[contracts::BIN_DIR, contracts::LARP_EXE]],
        any_of: &[],
        forbidden: &[
            &[contracts::BIN_DIR, contracts::SETTINGS_TEMPLATE_INI],
            &[crate::lmb_toml::FILE],
            &[contracts::LMB_LAUNCHER_EXE],
        ],
    },
    launch: LaunchSpec {
        launcher: None,
        script: Some(&[contracts::BIN_DIR, contracts::LAUNCH_SCRIPT]),
        launcher_args: &[],
        data_root: false,
    },
    registry_repo: "larpcity/larp",
    registry_ref: "main",
    registry_host: Some("git.larpcity.xyz"),
    settings_source: include_str!("vendor/larp_settings_registry.rs"),
    snapshot_key: "larp_city",
    settings_layout: SettingsLayout::BundledOrLocalAppdata,
    output_size_is_file_setting: true,
    mods_folder: None,
    mods_switch: None,
};

const DARNER: LayerDescriptor = LayerDescriptor {
    id: "darner",
    display_name: "Darner",
    blurb: "Runs the title in darner.exe. Start it yourself once, and VIceBench remembers how.",
    target_exe: contracts::DARNER_EXE,
    // Nothing is known to be in its window's title: frame times are PresentMon's.
    caption_marker: "",
    install_folders: contracts::DARNER_INSTALL_FOLDERS,
    local_appdata_folders: &[],
    marker: MarkerSpec {
        required: &[&[contracts::DARNER_EXE]],
        any_of: &[],
        forbidden: &[],
    },
    launch: LaunchSpec {
        launcher: Some(contracts::DARNER_EXE),
        script: None,
        launcher_args: contracts::DARNER_LAUNCH_ARGS,
        data_root: false,
    },
    // Its own settings file is the list.
    registry_repo: "",
    registry_ref: "",
    registry_host: None,
    settings_source: "",
    snapshot_key: "darner",
    settings_layout: SettingsLayout::DescribesItself,
    output_size_is_file_setting: true,
    mods_folder: Some("%LOCALAPPDATA%\\darner\\mods"),
    // It loads mods without being told to.
    mods_switch: None,
};

/// Every registered layer, in [`LayerId::ALL`] order. The single table
/// [`LayerId::descriptor`] scans — adding a layer means adding an entry
/// here (and to [`LayerId`]'s built-in constants, for a built-in layer),
/// not a new enum variant.
pub static LAYERS: [LayerDescriptor; 4] = [VODKA, LARP_MORE_BETTER, LARP_CITY, DARNER];

/// Joins path segments onto `dir`, one at a time ([`Path::join`] only takes
/// one component).
fn join_segments(dir: &Path, segments: &[&str]) -> PathBuf {
    segments
        .iter()
        .fold(dir.to_path_buf(), |mut path, segment| {
            path.push(segment);
            path
        })
}

impl LayerId {
    pub fn display_name(self) -> &'static str {
        self.descriptor().display_name
    }

    /// One line on what this layer is, for the runner picker's help
    /// text — enough to make the choice without reading the docs.
    /// Whether the install at `root` is a larp-more-better from 0.7 on. It has
    /// a launcher of its own, which keeps every setting in one file in the
    /// install folder. An older one next to it keeps working as it did, until
    /// that launcher has been opened and taken the settings over.
    pub fn keeps_lmb_toml(self, root: &Path) -> bool {
        self.descriptor().settings_layout == SettingsLayout::TitleIdScan
            && (root.join(crate::lmb_toml::FILE).is_file()
                || (root.join(contracts::LMB_LAUNCHER_EXE).is_file()
                    && !join_segments(root, &[contracts::BIN_DIR, contracts::LAUNCH_SCRIPT])
                        .is_file()))
    }

    pub fn blurb(self) -> &'static str {
        self.descriptor().blurb
    }

    /// Whether `dir` looks like this layer's install folder. VODKA's is
    /// wherever its program or its launcher is, by either name. larp-more-better
    /// and LARPCity both run `bin\larp.exe`, so that alone can't tell them
    /// apart: larp-more-better's launcher also ships `bin\settings-template.ini`
    /// (the F10 options template), which LARPCity never carries. Requiring
    /// that file for larp-more-better and excluding it for LARPCity keeps
    /// the two markers mutually exclusive, so neither is ever mistaken for
    /// the other no matter the detection order. Evaluated generically off
    /// the descriptor's [`MarkerSpec`]: every `required` path must exist, at
    /// least one `any_of` path must exist when the list is non-empty, and no
    /// `forbidden` path may exist.
    ///
    /// In a native build the program is in the folder itself and not in its `bin`
    /// (see [`Self::is_native`]), which counts as well.
    pub fn has_root_marker(self, dir: &Path) -> bool {
        let marker = &self.descriptor().marker;
        let in_bin = [contracts::BIN_DIR, self.default_target_exe()];
        marker.required.iter().all(|path| {
            join_segments(dir, path).is_file() || (**path == in_bin && self.is_native(dir))
        }) && (marker.any_of.is_empty()
            || marker
                .any_of
                .iter()
                .any(|path| join_segments(dir, path).is_file()))
            && marker
                .forbidden
                .iter()
                .all(|path| !join_segments(dir, path).is_file())
    }

    /// Whether the install at `root` is a native build: the game itself converted
    /// into the layer's program, in the install folder. Before that, the program
    /// was the layer alone, in `bin`, and loaded the game from its own folder.
    /// Any layer can move to it, and an install that did can still have the old
    /// program in `bin`, which nothing starts anymore.
    pub fn is_native(self, root: &Path) -> bool {
        root.join(self.default_target_exe()).is_file()
            && contracts::NATIVE_BUILD_SIGNS
                .iter()
                .any(|sign| root.join(sign).is_file())
    }

    /// The folder this layer's own program runs from, in the install at `root`.
    pub fn program_dir(self, root: &Path) -> Option<PathBuf> {
        if self.is_native(root) {
            return Some(root.to_path_buf());
        }
        [root.join(contracts::BIN_DIR), root.to_path_buf()]
            .into_iter()
            .find(|dir| dir.join(self.default_target_exe()).is_file())
    }

    /// Where this layer's launcher keeps its config: in the install folder, or
    /// for VODKA in its launcher's own folder under `%APPDATA%`.
    pub fn launcher_config_path(self, root: &Path) -> PathBuf {
        let beside = root.join(contracts::LAUNCHER_CONFIG_JSON);
        if self == Self::VODKA
            && !beside.is_file()
            && let Some(own) = vodka_config_path()
        {
            return own;
        }
        beside
    }

    /// The program that starts this layer, for one that isn't started by a
    /// script. A VODKA folder can have one from before it was renamed.
    pub fn launcher_in(self, root: &Path) -> Option<PathBuf> {
        let current = root.join(self.descriptor().launch.launcher?);
        if self == Self::VODKA && !current.is_file() {
            let old = contracts::VODKA_OLD_LAUNCHER_EXES
                .iter()
                .map(|name| root.join(name))
                .find(|old| old.is_file());
            return Some(old.unwrap_or(current));
        }
        Some(current)
    }

    /// Whether this layer has to be told where the game is with every start.
    pub fn is_told_the_game(self) -> bool {
        let args = self.descriptor().launch.launcher_args;
        args.contains(&contracts::GAME_ARG)
    }

    /// Whether its settings file is also the list of its settings.
    pub fn describes_its_settings(self) -> bool {
        self.descriptor().settings_layout == SettingsLayout::DescribesItself
    }

    /// Whether VIceBench is made for this layer, and not only told about it by a
    /// `layers.json`.
    pub fn is_integrated(self) -> bool {
        Self::ALL.contains(&self)
    }

    /// The process ViceBench watches by default: the title's own
    /// executable under VODKA, the layer's own under LARPCity (which
    /// maps the title in-process, so there is no separate title
    /// process to watch).
    pub fn default_target_exe(self) -> &'static str {
        self.descriptor().target_exe
    }

    /// The marker this layer appends to its window caption's live-stats
    /// suffix, searched for with `rfind` (see
    /// [`crate::window_util::parse_caption_stats`]). VODKA and
    /// larp-more-better both write `" | larp 87 fps …"` (the same
    /// `Meter::frame` format); LARPCity writes `" | LarpCity <build> 87
    /// fps …"`, with a build token between the marker and the numbers.
    pub fn caption_marker(self) -> &'static str {
        self.descriptor().caption_marker
    }

    /// Looks in a handful of places each layer is commonly dropped or
    /// installed, before asking the person to browse for it. Only ever
    /// called while the layer's root is still unset, so a deliberate
    /// "none of the above" always wins.
    pub fn autodetect_root(self) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        // vicebench is very often dropped straight into (or just beside)
        // the layer's folder itself.
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            candidates.push(dir.to_path_buf());
            if let Some(parent) = dir.parent() {
                candidates.push(parent.to_path_buf());
            }
        }
        // A few conventional install spots.
        for drive in contracts::AUTODETECT_DRIVES {
            for name in self.install_folder_names() {
                candidates.push(PathBuf::from(format!("{drive}\\{name}")));
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            candidates.push(
                PathBuf::from(profile)
                    .join(contracts::DESKTOP_DIR)
                    .join(self.display_name()),
            );
        }
        // The `%LOCALAPPDATA%` folder the two larp installers unpack into.
        if let Some(local) = crate::runner::local_appdata_dir() {
            for name in self.local_appdata_folder_names() {
                candidates.push(local.join(name));
            }
        }

        candidates.into_iter().find(|c| self.has_root_marker(c))
    }

    fn local_appdata_folder_names(self) -> &'static [&'static str] {
        self.descriptor().local_appdata_folders
    }

    fn install_folder_names(self) -> &'static [&'static str] {
        self.descriptor().install_folders
    }

    /// Resolves `settings.ini`'s path under this layer's install folder:
    ///
    /// - **VODKA**: via its `launcher-config.json`'s own `dataDir` — the
    ///   launcher owns that file, so this is exactly where it will look.
    ///   `None` when the config can't be read (the person can set the
    ///   override manually).
    /// - **larp-more-better**: under `data\<title-id>\settings.ini`, where
    ///   the title id is an 8-hex-named subdirectory of `data\` (dynamic,
    ///   not fixed like LARPCity's). The directory that already holds a
    ///   settings.ini wins; with none yet, the placeholder `00000000`, so
    ///   saving creates the file.
    /// - **LARPCity**: the bundled launchers set `LARP_DATA_DIR` to
    ///   `<root>\data`, so saves and `settings.ini` live under
    ///   `<root>\data\7952987A\`; with no `LARP_DATA_DIR` set, the
    ///   Windows default is `%LOCALAPPDATA%\larp\data`. Whichever of the
    ///   two actually has a `settings.ini` wins; with neither yet, the
    ///   root-relative one is the default (saving creates it).
    ///
    ///   Since 0.7 it's `lmb.toml` in the install folder instead: see
    ///   [`Self::keeps_lmb_toml`].
    pub fn resolve_settings_ini(self, root: &Path) -> Option<PathBuf> {
        match self.descriptor().settings_layout {
            SettingsLayout::LauncherConfigJson => {
                let launcher_config = self.launcher_config_path(root);
                let data_dir = config_snapshot::read(&launcher_config)?.data_dir?;
                Some(config_snapshot::settings_ini_path(&data_dir))
            }
            SettingsLayout::TitleIdScan if self.keeps_lmb_toml(root) => {
                Some(root.join(crate::lmb_toml::FILE))
            }
            SettingsLayout::TitleIdScan => {
                // The game writes settings.ini under `data\<title-id>\`,
                // where the title id is an 8-hex-named subdirectory of
                // `data\` (the game manifest's <TitleId>, else the
                // smallest such directory — see larp-more-better's own
                // launcher). Find the directory that already holds a
                // settings.ini; failing that the smallest 8-hex one; with
                // none yet, the placeholder id, so saving creates the file.
                let data = root.join(contracts::DATA_DIR);
                Some(settings_by_title(&data, contracts::PLACEHOLDER_TITLE_ID))
            }
            SettingsLayout::BundledOrLocalAppdata => {
                let bundled = root
                    .join(contracts::DATA_DIR)
                    .join(config_snapshot::SETTINGS_SUBDIR)
                    .join(contracts::SETTINGS_INI);
                if bundled.is_file() {
                    return Some(bundled);
                }
                let local = local_appdata_dir().map(|p| {
                    p.join(contracts::LOCALAPPDATA_LARP_DIR)
                        .join(contracts::DATA_DIR)
                        .join(config_snapshot::SETTINGS_SUBDIR)
                        .join(contracts::SETTINGS_INI)
                });
                if local.as_ref().is_some_and(|p| p.is_file()) {
                    return local;
                }
                Some(bundled)
            }
            SettingsLayout::DescribesItself => Some(settings_by_title(
                &filled_in(contracts::DARNER_DATA)?,
                config_snapshot::SETTINGS_SUBDIR,
            )),
            SettingsLayout::Generic => {
                // A runtime-registered layer whose install shape ViceBench
                // doesn't know (see `crate::runtime_registry`): resolve
                // `settings.ini` to the install root, so saving creates it
                // there. A layer that follows one of the three known shapes
                // names it in its `layers.json` entry instead of landing here.
                Some(root.join(contracts::SETTINGS_INI))
            }
        }
    }
}

/// `data\<title-id>\settings.ini`: the one that's there, or else the one that
/// would be, in the title's folder or in `otherwise`.
fn settings_by_title(data: &Path, otherwise: &str) -> PathBuf {
    let mut title_dirs: Vec<PathBuf> = std::fs::read_dir(data)
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                        n.len() == contracts::TITLE_ID_HEX_LEN
                            && n.bytes().all(|b| b.is_ascii_hexdigit())
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    title_dirs.sort();
    let title_dir = title_dirs
        .iter()
        .find(|p| p.join(contracts::SETTINGS_INI).is_file())
        .cloned()
        .or_else(|| title_dirs.first().cloned())
        .unwrap_or_else(|| data.join(otherwise));
    title_dir.join(contracts::SETTINGS_INI)
}

/// The Darner a person starts, for the second one it runs the game in
/// (`native\darner.exe`). Any other program is itself.
pub(crate) fn darners_own(exe: &Path) -> PathBuf {
    let own = || {
        let name = exe.file_name()?;
        let dir = exe.parent()?;
        let own = dir.parent()?.join(name);
        (name.eq_ignore_ascii_case(contracts::DARNER_EXE)
            && dir
                .file_name()?
                .eq_ignore_ascii_case(contracts::DARNER_NATIVE_DIR)
            && own.is_file())
        .then_some(own)
    };
    own().unwrap_or_else(|| exe.to_path_buf())
}

/// The config of VODKA's launcher under `%APPDATA%`, if it's there.
pub(crate) fn vodka_config_path() -> Option<PathBuf> {
    // A test has its own folder or none, never this machine's.
    #[cfg(test)]
    let appdata = tests::TEST_LOCALAPPDATA.with(|d| d.borrow().clone());
    #[cfg(not(test))]
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    let path = appdata?
        .join(contracts::VODKA_CONFIG_DIR)
        .join(contracts::LAUNCHER_CONFIG_JSON);
    path.is_file().then_some(path)
}

/// `%LOCALAPPDATA%` as the two larp layers see it. Production reads the real
/// environment variable; tests can point this thread at a temp folder without
/// mutating the process-wide environment (which Rust marks unsafe because
/// concurrent reads race it).
pub(crate) fn local_appdata_dir() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(dir) = tests::TEST_LOCALAPPDATA.with(|d| d.borrow().clone()) {
        return Some(dir);
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

/// Test-only: points this thread's `%LOCALAPPDATA%` at `dir` (see
/// [`local_appdata_dir`]). Tests that resolve a LARPCity path use this so the
/// machine's real copy can neither win nor be written to — a regression must
/// never touch a real settings file.
#[cfg(test)]
pub(crate) fn set_localappdata_for_test(dir: &Path) {
    tests::TEST_LOCALAPPDATA.with(|slot| *slot.borrow_mut() = Some(dir.to_path_buf()));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::LayerId;
    use super::contracts;
    use crate::config_snapshot;

    /// A fresh, uniquely-named directory under the system temp dir, removed
    /// on drop so a passing — or panicking — test never leaves litter behind.
    /// The counter plus the process id keeps concurrent tests (and other
    /// test binaries) from colliding on the same name.
    struct TempRoot(PathBuf);

    impl TempRoot {
        fn new(tag: &str) -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "vicebench-runner-test-{}-{}-{}",
                std::process::id(),
                tag,
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&dir).expect("could not create the temp dir");
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Creates `dir\bin\larp.exe` (the marker the two larp layers share).
    fn write_larp_exe(root: &Path) {
        std::fs::create_dir_all(root.join(contracts::BIN_DIR)).unwrap();
        std::fs::write(root.join(contracts::BIN_DIR).join(contracts::LARP_EXE), b"").unwrap();
    }

    /// Creates `dir\bin\settings-template.ini` (larp-more-better's marker).
    fn write_settings_template(root: &Path) {
        std::fs::create_dir_all(root.join(contracts::BIN_DIR)).unwrap();
        std::fs::write(
            root.join(contracts::BIN_DIR)
                .join(contracts::SETTINGS_TEMPLATE_INI),
            b"",
        )
        .unwrap();
    }

    #[test]
    fn display_names_are_the_layers_own_names() {
        assert_eq!(LayerId::VODKA.display_name(), "VODKA Continued");
        assert_eq!(LayerId::DARNER.display_name(), "Darner");
        assert_eq!(LayerId::LARP_MORE_BETTER.display_name(), "larp-more-better");
        assert_eq!(LayerId::LARP_CITY.display_name(), "LARPCity");
    }

    /// Each blurb is a real one-liner and the three never share one.
    #[test]
    fn blurbs_are_present_and_distinct() {
        let blurbs = [
            LayerId::VODKA.blurb(),
            LayerId::LARP_MORE_BETTER.blurb(),
            LayerId::LARP_CITY.blurb(),
        ];
        for blurb in blurbs {
            assert!(!blurb.trim().is_empty(), "blurb must not be empty");
        }
        assert_ne!(blurbs[0], blurbs[1]);
        assert_ne!(blurbs[0], blurbs[2]);
        assert_ne!(blurbs[1], blurbs[2]);
    }

    /// Every layer loads the title into its own process.
    #[test]
    fn default_target_exe_points_at_the_watched_process() {
        assert_eq!(LayerId::VODKA.default_target_exe(), "vodka-continued.exe");
        assert_eq!(LayerId::DARNER.default_target_exe(), "darner.exe");
        assert_eq!(LayerId::LARP_MORE_BETTER.default_target_exe(), "larp.exe");
        assert_eq!(LayerId::LARP_CITY.default_target_exe(), "larp.exe");
    }

    /// VODKA and larp-more-better share the same `Meter::frame` suffix
    /// marker; LARPCity's carries a build token between marker and numbers.
    #[test]
    fn caption_markers_match_the_layers_stats_suffix() {
        assert_eq!(LayerId::VODKA.caption_marker(), "| larp ");
        assert_eq!(LayerId::LARP_MORE_BETTER.caption_marker(), "| larp ");
        assert_eq!(LayerId::LARP_CITY.caption_marker(), "| LarpCity ");
    }

    // -- External-contract pins -------------------------------------------------
    //
    // The `contracts` module is the single source of the names ViceBench
    // expects from the layers. The tests below lock every value and shape,
    // so an accidental edit fails loudly instead of shipping silently.

    /// The pinned values themselves: an accidental edit to any contract
    /// constant fails here. These literals are the record of what each
    /// upstream layer actually ships today.
    #[test]
    fn contract_values_are_pinned() {
        assert_eq!(contracts::TITLE_EXE, "game_scarlett_master.exe");
        assert_eq!(contracts::LARP_EXE, "larp.exe");
        assert_eq!(contracts::LARP_CAPTION_MARKER, "| larp ");
        assert_eq!(contracts::LARPCITY_CAPTION_MARKER, "| LarpCity ");
        assert_eq!(contracts::VODKA_EXE, "vodka-continued.exe");
        assert_eq!(
            contracts::VODKA_LAUNCHER_EXE,
            "vodka-continued-launcher.exe"
        );
        assert_eq!(contracts::VODKA_LAUNCH_ARG, "--play");
        assert_eq!(contracts::LAUNCH_SCRIPT, "launch.ps1");
        assert_eq!(contracts::POWERSHELL_EXE, "powershell.exe");
        assert_eq!(contracts::DATA_ROOT_ARG, "-DataRoot");
        assert_eq!(
            contracts::LOCALAPPDATA_LARP_MORE_BETTER_DIR,
            "larp-more-better"
        );
        assert_eq!(contracts::LOCALAPPDATA_LARP_CITY_DIR, "CNF-Larp-Community");
        assert_eq!(contracts::BIN_DIR, "bin");
        assert_eq!(contracts::SETTINGS_TEMPLATE_INI, "settings-template.ini");
        assert_eq!(contracts::LAUNCHER_CONFIG_JSON, "launcher-config.json");
        assert_eq!(contracts::DATA_DIR, "data");
        assert_eq!(contracts::SETTINGS_INI, "settings.ini");
        assert_eq!(contracts::PLACEHOLDER_TITLE_ID, "00000000");
        assert_eq!(contracts::TITLE_ID_HEX_LEN, 8);
        assert_eq!(contracts::LOCALAPPDATA_LARP_DIR, "larp");
        assert_eq!(contracts::AUTODETECT_DRIVES, ["C:", "D:", "E:"]);
        assert_eq!(contracts::DESKTOP_DIR, "Desktop");
        assert_eq!(
            contracts::VODKA_INSTALL_FOLDERS,
            [
                "VODKA",
                "VODKA Continued",
                "vodka-continued",
                "vodka-continued-win64",
                "Games\\VODKA",
                "Games\\VODKA Continued",
                "Games\\vodka-continued",
                "Program Files\\VODKA",
            ]
        );
        assert_eq!(
            contracts::DARNER_INSTALL_FOLDERS,
            ["Darner", "Games\\Darner"]
        );
        assert_eq!(
            contracts::LARP_MORE_BETTER_INSTALL_FOLDERS,
            [
                "larp-more-better",
                "LarpMoreBetter",
                "Games\\LarpMoreBetter",
                "Games\\larp-more-better",
                "Program Files\\larp-more-better"
            ]
        );
        assert_eq!(
            contracts::LARP_CITY_INSTALL_FOLDERS,
            [
                "LARPCity",
                "Larp",
                "Games\\LARPCity",
                "Games\\Larp",
                "Program Files\\LARPCity",
                "Program Files\\Larp",
            ]
        );
        assert_eq!(contracts::PRESENTMON_REPO, "GameTechDev/PresentMon");
        assert_eq!(contracts::PRESENTMON_TAG, "v2.6.0");
        assert_eq!(contracts::PRESENTMON_ASSET, "PresentMon-2.6.0-x64.exe");
        assert_eq!(
            contracts::PRESENTMON_PINNED_SHA256,
            "b2a706bc6ad475749e3b7e3409263aa1e6906d45bdcf993f6dbc0f660188f1af"
        );
        assert_eq!(contracts::PRESENTMON_EXE_NAME, "PresentMon.exe");
    }

    /// The PresentMon checksum pin must stay well-formed lowercase hex, or
    /// every install would fail verification with a confusing message —
    /// the same typo guard [`crate::presentmon_install`] keeps on its own
    /// re-export of this constant.
    #[test]
    fn presentmon_pinned_sha256_is_well_formed() {
        assert_eq!(
            contracts::PRESENTMON_PINNED_SHA256.len(),
            64,
            "the pin must be 64 hex chars"
        );
        assert!(
            contracts::PRESENTMON_PINNED_SHA256
                .chars()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "the pin must be lowercase hex"
        );
    }

    /// The accessors must serve exactly the pinned contract values, so an
    /// edit to either side fails here rather than diverging silently.
    #[test]
    fn accessors_serve_the_pinned_contracts() {
        assert_eq!(LayerId::VODKA.default_target_exe(), contracts::VODKA_EXE);
        assert_eq!(
            LayerId::LARP_MORE_BETTER.default_target_exe(),
            contracts::LARP_EXE
        );
        assert_eq!(LayerId::LARP_CITY.default_target_exe(), contracts::LARP_EXE);
        assert_eq!(
            LayerId::VODKA.caption_marker(),
            contracts::LARP_CAPTION_MARKER
        );
        assert_eq!(
            LayerId::LARP_MORE_BETTER.caption_marker(),
            contracts::LARP_CAPTION_MARKER
        );
        assert_eq!(
            LayerId::LARP_CITY.caption_marker(),
            contracts::LARPCITY_CAPTION_MARKER
        );
    }

    /// The descriptor's slug is what the run-record CSV and the persisted
    /// override map key off (via `registry_update::source_for` and
    /// friends) — it must never drift from what serde actually emits for
    /// `LayerId`, or a persisted key written under one would be unreadable
    /// under the other.
    #[test]
    fn descriptor_ids_match_the_serde_wire_tokens() {
        for runner in LayerId::ALL {
            // serde_json::to_string of a bare string yields a quoted JSON
            // string (`"vodka"`); round-trip it back into a `String` to get
            // the bare wire token to compare against the descriptor id.
            let json = serde_json::to_string(&runner).unwrap();
            let token: String = serde_json::from_str(&json).unwrap();
            assert_eq!(token, runner.descriptor().id);
        }
    }

    /// Every watched process name is a well-formed Windows executable name:
    /// non-empty, lowercase, `.exe`-suffixed (matching is case-insensitive,
    /// but the pinned values must stay well-formed).
    #[test]
    fn target_exes_are_well_formed_windows_executable_names() {
        for exe in [
            contracts::VODKA_EXE,
            contracts::VODKA_OLD_EXE,
            contracts::LARP_EXE,
            contracts::DARNER_EXE,
        ] {
            assert!(!exe.trim().is_empty(), "process name must not be empty");
            assert!(
                exe.ends_with(".exe"),
                "process name must end in .exe: {exe}"
            );
            assert_eq!(
                exe,
                exe.to_ascii_lowercase(),
                "process name must be lowercase: {exe}"
            );
        }
    }

    /// Each caption marker is a non-empty `|`-prefixed, space-suffixed
    /// fragment — the shape `parse_caption_stats` relies on when it `rfind`s
    /// the marker and reads the numbers that follow it.
    #[test]
    fn caption_markers_have_the_shape_the_parser_relies_on() {
        for marker in [
            contracts::LARP_CAPTION_MARKER,
            contracts::LARPCITY_CAPTION_MARKER,
        ] {
            assert!(!marker.trim().is_empty(), "marker must not be empty");
            assert!(
                marker.starts_with('|'),
                "marker must start with '|': {marker}"
            );
            assert!(
                marker.ends_with(' '),
                "marker must end with a space: {marker}"
            );
            assert!(
                !marker.contains("fps"),
                "marker must not swallow the numbers it precedes: {marker}"
            );
        }
    }

    /// The install-marker files are the exact names each layer's folder is
    /// identified by: non-empty and correctly suffixed, and the shared larp
    /// marker IS the watched process — renaming one without the other would
    /// break detection or the watch.
    #[test]
    fn install_markers_are_well_formed_file_names() {
        for file in [
            contracts::VODKA_EXE,
            contracts::VODKA_LAUNCHER_EXE,
            contracts::LARP_EXE,
        ] {
            assert!(!file.trim().is_empty(), "marker file must not be empty");
            assert!(
                file.ends_with(".exe"),
                "marker executable must end in .exe: {file}"
            );
        }
        assert!(
            contracts::SETTINGS_TEMPLATE_INI.ends_with(".ini"),
            "the template marker must end in .ini"
        );
        assert!(
            contracts::LAUNCH_SCRIPT.ends_with(".ps1"),
            "the launch script must end in .ps1"
        );
        assert!(
            contracts::POWERSHELL_EXE.ends_with(".exe"),
            "the PowerShell host must be an executable"
        );
        assert!(
            contracts::VODKA_LAUNCH_ARG.starts_with("--"),
            "VODKA's launcher takes a long flag"
        );
        assert!(
            contracts::DATA_ROOT_ARG.starts_with('-'),
            "larp-more-better's data-root flag takes a folder"
        );
        assert!(
            contracts::LOCALAPPDATA_LARP_MORE_BETTER_DIR
                .bytes()
                .all(|b| !b.is_ascii_whitespace() && b != b'\\' && b != b'/'),
            "the install folder name is a single path segment"
        );
        assert!(
            contracts::LOCALAPPDATA_LARP_CITY_DIR
                .bytes()
                .all(|b| !b.is_ascii_whitespace() && b != b'\\' && b != b'/'),
            "the install folder name is a single path segment"
        );
        assert_eq!(contracts::BIN_DIR, "bin");
        assert_eq!(contracts::LARP_EXE, "larp.exe");
    }

    /// The settings-layout names are the exact shapes the resolver builds
    /// paths from, and the placeholder id satisfies the 8-hex title-id rule.
    #[test]
    fn settings_layout_names_are_well_formed() {
        assert!(contracts::LAUNCHER_CONFIG_JSON.ends_with(".json"));
        assert!(contracts::SETTINGS_INI.ends_with(".ini"));
        assert_eq!(contracts::DATA_DIR, "data");
        assert_eq!(contracts::LOCALAPPDATA_LARP_DIR, "larp");
        assert_eq!(
            contracts::PLACEHOLDER_TITLE_ID.len(),
            contracts::TITLE_ID_HEX_LEN
        );
        assert!(
            contracts::PLACEHOLDER_TITLE_ID
                .bytes()
                .all(|b| b.is_ascii_hexdigit()),
            "the placeholder title id must satisfy the 8-hex rule"
        );
    }

    /// Auto-detection probes real drive letters and the desktop folder:
    /// each drive is a single alphabetic letter plus `:`.
    #[test]
    fn autodetect_locations_are_well_formed() {
        assert!(!contracts::AUTODETECT_DRIVES.is_empty());
        for drive in contracts::AUTODETECT_DRIVES {
            assert_eq!(drive.len(), 2, "drive must be a single letter plus ':'");
            assert!(drive.ends_with(':'), "drive must end in ':'");
            assert!(
                drive.as_bytes()[0].is_ascii_alphabetic(),
                "drive letter must be alphabetic"
            );
        }
        assert_eq!(contracts::DESKTOP_DIR, "Desktop");
    }

    /// Every layer's conventional install-folder list is non-empty with
    /// non-empty names, and no two layers share a list.
    #[test]
    fn install_folder_lists_are_non_empty_and_distinct() {
        let lists = [
            contracts::VODKA_INSTALL_FOLDERS,
            contracts::LARP_MORE_BETTER_INSTALL_FOLDERS,
            contracts::LARP_CITY_INSTALL_FOLDERS,
        ];
        for list in lists {
            assert!(!list.is_empty(), "install-folder list must not be empty");
            for name in list {
                assert!(
                    !name.trim().is_empty(),
                    "install-folder name must not be empty"
                );
            }
        }
        assert_ne!(lists[0], lists[1]);
        assert_ne!(lists[0], lists[2]);
        assert_ne!(lists[1], lists[2]);
    }

    /// A native build has its program in the install folder. It's found without a
    /// `bin`, and with an old one that's still there.
    #[test]
    fn a_native_build_is_found_by_its_own_program() {
        for old_program_too in [false, true] {
            let root = TempRoot::new("native");
            let dir = root.path();
            std::fs::write(dir.join(contracts::LARP_EXE), b"").unwrap();
            // Any program called that, in Downloads for one.
            assert!(!LayerId::LARP_CITY.has_root_marker(dir));
            std::fs::write(dir.join("larp-manifest.json"), b"").unwrap();
            if old_program_too {
                write_larp_exe(dir);
            }
            assert!(LayerId::LARP_CITY.has_root_marker(dir));
            assert!(!LayerId::LARP_MORE_BETTER.has_root_marker(dir));
            std::fs::write(dir.join(contracts::LMB_LAUNCHER_EXE), b"").unwrap();
            assert!(!LayerId::LARP_CITY.has_root_marker(dir));
            assert!(LayerId::LARP_MORE_BETTER.has_root_marker(dir));
            assert!(LayerId::LARP_MORE_BETTER.is_native(dir));
            assert_eq!(
                LayerId::LARP_MORE_BETTER.program_dir(dir),
                Some(dir.to_path_buf())
            );
            // Its bin isn't a layer by itself.
            let bin = dir.join(contracts::BIN_DIR);
            for layer in LayerId::ALL {
                assert!(!layer.has_root_marker(&bin));
            }
        }
        let older = TempRoot::new("older");
        write_larp_exe(older.path());
        assert!(!LayerId::LARP_CITY.is_native(older.path()));
        assert_eq!(
            LayerId::LARP_CITY.program_dir(older.path()),
            Some(older.path().join(contracts::BIN_DIR))
        );
    }

    /// VODKA's folder is the one with its program or its launcher. Neither name
    /// is anything else's, and the launcher's config isn't in it anymore.
    #[test]
    fn vodka_matches_on_its_own_programs() {
        for exe in [
            "vodka-continued.exe",
            "vodka-continued-launcher.exe",
            "vodka.exe",
            "vodka-launcher.exe",
        ] {
            let root = TempRoot::new("vodka");
            assert!(!LayerId::VODKA.has_root_marker(root.path()));
            std::fs::write(root.path().join(exe), b"").unwrap();
            assert!(LayerId::VODKA.has_root_marker(root.path()), "{exe}");
            assert!(!LayerId::LARP_MORE_BETTER.has_root_marker(root.path()));
            assert!(!LayerId::LARP_CITY.has_root_marker(root.path()));
        }
        let larp = TempRoot::new("larp-launcher");
        std::fs::write(larp.path().join(contracts::LMB_LAUNCHER_EXE), b"").unwrap();
        assert!(!LayerId::VODKA.has_root_marker(larp.path()));
    }

    /// The config of a current VODKA is under `%APPDATA%`; one beside an older
    /// launcher still counts, and first.
    #[test]
    fn vodkas_config_is_found_where_its_launcher_keeps_it() {
        let (home, root) = (TempRoot::new("appdata"), TempRoot::new("vodka-install"));
        super::set_localappdata_for_test(home.path());
        let write = |file: &Path, data: &str| {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let json = serde_json::json!({ "paths": { "dataDir": root.path().join(data) } });
            std::fs::write(file, json.to_string()).unwrap();
        };
        let ini = |data: &str| config_snapshot::settings_ini_path(&root.path().join(data));
        write(
            &home
                .path()
                .join(contracts::VODKA_CONFIG_DIR)
                .join(contracts::LAUNCHER_CONFIG_JSON),
            "current",
        );
        assert_eq!(
            LayerId::VODKA.resolve_settings_ini(root.path()),
            Some(ini("current"))
        );
        write(&root.path().join(contracts::LAUNCHER_CONFIG_JSON), "older");
        assert_eq!(
            LayerId::VODKA.resolve_settings_ini(root.path()),
            Some(ini("older"))
        );
    }

    /// Darner's settings and mods are in its own folder under `%LOCALAPPDATA%`,
    /// wherever its program is.
    #[test]
    fn darner_keeps_its_settings_in_its_own_folder() {
        let (home, root) = (TempRoot::new("darner-home"), TempRoot::new("darner"));
        super::set_localappdata_for_test(home.path());
        assert!(!LayerId::DARNER.has_root_marker(root.path()));
        std::fs::write(root.path().join("darner.exe"), b"").unwrap();
        assert!(LayerId::DARNER.has_root_marker(root.path()));
        assert!(!LayerId::VODKA.has_root_marker(root.path()));
        assert_eq!(
            LayerId::DARNER.resolve_settings_ini(root.path()),
            Some(home.path().join("darner/data/7952987A/settings.ini"))
        );
        assert!(LayerId::DARNER.is_told_the_game());
        assert!(!LayerId::VODKA.is_told_the_game());
    }

    /// The two larp layers share `bin\larp.exe`, so the template file is
    /// what separates them: larp-more-better needs it, LARPCity excludes
    /// it. A folder with both markers is one layer only, and never the
    /// other, no matter the detection order.
    #[test]
    fn the_two_larp_markers_are_mutually_exclusive() {
        // larp.exe + template → larp-more-better, NOT LARPCity.
        let lmb = TempRoot::new("lmb-marker");
        write_larp_exe(lmb.path());
        write_settings_template(lmb.path());
        assert!(
            LayerId::LARP_MORE_BETTER.has_root_marker(lmb.path()),
            "larp.exe + template marks larp-more-better"
        );
        assert!(
            !LayerId::LARP_CITY.has_root_marker(lmb.path()),
            "the template excludes LARPCity"
        );

        // larp.exe alone → LARPCity, NOT larp-more-better.
        let lc = TempRoot::new("lc-marker");
        write_larp_exe(lc.path());
        assert!(
            LayerId::LARP_CITY.has_root_marker(lc.path()),
            "larp.exe alone marks LARPCity"
        );
        assert!(
            !LayerId::LARP_MORE_BETTER.has_root_marker(lc.path()),
            "without the template it is not larp-more-better"
        );

        // The template alone (no larp.exe) marks neither.
        let bare = TempRoot::new("template-only");
        write_settings_template(bare.path());
        assert!(!LayerId::LARP_MORE_BETTER.has_root_marker(bare.path()));
        assert!(!LayerId::LARP_CITY.has_root_marker(bare.path()));
    }

    /// VODKA's settings path comes from its `launcher-config.json`'s own
    /// `dataDir` (the launcher owns that file), under the title-id subdir.
    #[test]
    fn vodka_settings_ini_follows_the_launchers_data_dir() {
        let root = TempRoot::new("vodka-settings");
        let data_dir = root.path().join("game").join("data");
        let config = serde_json::json!({ "paths": { "dataDir": data_dir.to_str().unwrap() } });
        std::fs::write(
            root.path().join(contracts::LAUNCHER_CONFIG_JSON),
            serde_json::to_string(&config).unwrap(),
        )
        .unwrap();

        let resolved = LayerId::VODKA
            .resolve_settings_ini(root.path())
            .expect("a readable config must resolve");
        assert_eq!(resolved, config_snapshot::settings_ini_path(&data_dir));
        assert_eq!(
            resolved,
            data_dir
                .join(config_snapshot::SETTINGS_SUBDIR)
                .join(contracts::SETTINGS_INI)
        );
    }

    /// No config (or one without a `dataDir`) resolves to `None` — the
    /// person sets the override manually in that case.
    #[test]
    fn vodka_settings_ini_is_none_without_a_usable_config() {
        let root = TempRoot::new("vodka-no-config");
        assert!(
            LayerId::VODKA.resolve_settings_ini(root.path()).is_none(),
            "no config at all"
        );

        std::fs::write(
            root.path().join(contracts::LAUNCHER_CONFIG_JSON),
            r#"{"paths": {}}"#,
        )
        .unwrap();
        assert!(
            LayerId::VODKA.resolve_settings_ini(root.path()).is_none(),
            "config without a dataDir"
        );
    }

    /// The 8-hex title dir that already holds a settings.ini wins, even
    /// when a smaller-sorting one exists without it.
    #[test]
    fn larp_more_better_prefers_the_title_dir_holding_settings() {
        let root = TempRoot::new("lmb-settings-wins");
        let data = root.path().join(contracts::DATA_DIR);
        std::fs::create_dir_all(data.join(contracts::PLACEHOLDER_TITLE_ID)).unwrap();
        std::fs::create_dir_all(data.join("1A2B3C4D")).unwrap();
        std::fs::write(data.join("1A2B3C4D").join(contracts::SETTINGS_INI), b"").unwrap();

        let resolved = LayerId::LARP_MORE_BETTER
            .resolve_settings_ini(root.path())
            .unwrap();
        assert_eq!(
            resolved,
            data.join("1A2B3C4D").join(contracts::SETTINGS_INI)
        );
    }

    /// With no settings.ini anywhere, the smallest 8-hex dir wins — and
    /// anything that isn't an 8-hex-named DIRECTORY is ignored entirely.
    #[test]
    fn larp_more_better_falls_back_to_the_smallest_8_hex_dir() {
        let root = TempRoot::new("lmb-smallest");
        let data = root.path().join(contracts::DATA_DIR);
        std::fs::create_dir_all(data.join("1A2B3C4D")).unwrap();
        std::fs::create_dir_all(data.join("2B3C4D5E")).unwrap();
        // An 8-hex FILE must not count as a title dir.
        std::fs::write(data.join("0F1E2D3C"), b"").unwrap();
        // Wrong-length names must not count either.
        std::fs::create_dir_all(data.join("deadbee")).unwrap();
        std::fs::create_dir_all(data.join("deadbeefg")).unwrap();

        let resolved = LayerId::LARP_MORE_BETTER
            .resolve_settings_ini(root.path())
            .unwrap();
        assert_eq!(
            resolved,
            data.join("1A2B3C4D").join(contracts::SETTINGS_INI)
        );
    }

    /// No title dirs yet (not even a `data` folder): the placeholder id,
    /// so saving creates the file.
    #[test]
    fn larp_more_better_uses_the_placeholder_when_no_title_dir_exists() {
        let root = TempRoot::new("lmb-placeholder");
        let resolved = LayerId::LARP_MORE_BETTER
            .resolve_settings_ini(root.path())
            .unwrap();
        assert_eq!(
            resolved,
            root.path()
                .join(contracts::DATA_DIR)
                .join(contracts::PLACEHOLDER_TITLE_ID)
                .join(contracts::SETTINGS_INI)
        );
    }

    /// The bundled `data\<SETTINGS_SUBDIR>\settings.ini` wins whenever it
    /// exists, whatever `%LOCALAPPDATA%` holds.
    #[test]
    fn larp_city_prefers_the_bundled_settings() {
        let root = TempRoot::new("lc-bundled");
        let bundled = root
            .path()
            .join(contracts::DATA_DIR)
            .join(config_snapshot::SETTINGS_SUBDIR)
            .join(contracts::SETTINGS_INI);
        std::fs::create_dir_all(bundled.parent().unwrap()).unwrap();
        std::fs::write(&bundled, b"").unwrap();

        let resolved = LayerId::LARP_CITY
            .resolve_settings_ini(root.path())
            .unwrap();
        assert_eq!(resolved, bundled);
    }

    // Test-only `%LOCALAPPDATA%` override (thread-local, so concurrently
    // running tests never see each other's temp folder and the real process
    // environment is never mutated).
    thread_local! {
        pub(super) static TEST_LOCALAPPDATA: std::cell::RefCell<Option<PathBuf>> =
            const { std::cell::RefCell::new(None) };
    }

    fn set_localappdata(dir: &Path) {
        TEST_LOCALAPPDATA.with(|slot| *slot.borrow_mut() = Some(dir.to_path_buf()));
    }

    /// No bundled file: the `%LOCALAPPDATA%\larp\data\...` copy wins when
    /// it exists.
    #[test]
    fn larp_city_falls_back_to_the_local_appdata_copy() {
        let local = TempRoot::new("lc-local");
        let local_settings = local
            .path()
            .join(contracts::LOCALAPPDATA_LARP_DIR)
            .join(contracts::DATA_DIR)
            .join(config_snapshot::SETTINGS_SUBDIR)
            .join(contracts::SETTINGS_INI);
        std::fs::create_dir_all(local_settings.parent().unwrap()).unwrap();
        std::fs::write(&local_settings, b"").unwrap();
        set_localappdata(local.path());

        let root = TempRoot::new("lc-no-bundled");
        let resolved = LayerId::LARP_CITY
            .resolve_settings_ini(root.path())
            .unwrap();
        assert_eq!(resolved, local_settings);
    }

    /// Neither copy exists yet: the root-relative bundled path is the
    /// default, so saving creates it.
    #[test]
    fn larp_city_defaults_to_the_bundled_path_when_neither_copy_exists() {
        // Point LOCALAPPDATA at an empty dir so no stray copy can win.
        let empty = TempRoot::new("lc-empty-local");
        set_localappdata(empty.path());

        let root = TempRoot::new("lc-default");
        let resolved = LayerId::LARP_CITY
            .resolve_settings_ini(root.path())
            .unwrap();
        assert_eq!(
            resolved,
            root.path()
                .join(contracts::DATA_DIR)
                .join(config_snapshot::SETTINGS_SUBDIR)
                .join(contracts::SETTINGS_INI)
        );
    }

    /// The `%LOCALAPPDATA%` probe uses the installers' real folder names for
    /// the two larp layers; VODKA has none (it's unpacked wherever placed).
    #[test]
    fn local_appdata_probe_folders_are_the_installers_folders() {
        assert_eq!(
            LayerId::LARP_MORE_BETTER.local_appdata_folder_names(),
            &[contracts::LOCALAPPDATA_LARP_MORE_BETTER_DIR]
        );
        assert_eq!(
            LayerId::LARP_CITY.local_appdata_folder_names(),
            &[contracts::LOCALAPPDATA_LARP_CITY_DIR]
        );
        assert!(LayerId::VODKA.local_appdata_folder_names().is_empty());
    }
}
