//! Which compatibility layer ViceBench is benchmarking: VODKA,
//! larp-more-better, or LARPCity. All run the game's story mode through
//! the same title, but they differ in where they install, where their
//! `settings.ini` lives, what their window caption's stats marker looks
//! like, and which process actually runs the title (VODKA runs it as its
//! own `game_scarlett_master.exe`; larp-more-better and LARPCity map it
//! in-process into `larp.exe`, so that's the process to watch). Everything
//! that differs per layer is one method on [`Runner`] here, so the rest
//! of the app never branches on the layer by name.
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
/// other process ViceBench spawns (see [`crate::presentmon`]).
///
/// Crate-visible (not just `runner`-private) because the settings-apply
/// machinery in [`crate::settings_apply`] builds the same file layouts
/// (`data\`, the placeholder title id) and must read them from this one
/// place, never re-spell them.
pub(crate) mod contracts {
    // -- Process names ---------------------------------------------------------
    //
    // The executable ViceBench watches for each layer
    // ([`crate::runner::Runner::default_target_exe`]), matched
    // case-insensitively against running processes by
    // [`crate::process_util::ProcessWatch`].

    /// VODKA runs the title as its own process.
    pub const VODKA_TARGET_EXE: &str = "game_scarlett_master.exe";
    /// Both larp layers map the title in-process into this executable, so it
    /// is both the process to watch and the `bin\` install marker
    /// ([`crate::runner::Runner::has_root_marker`]).
    pub const LARP_EXE: &str = "larp.exe";

    // -- Window caption markers ---------------------------------------------------
    //
    // The stats suffix each layer appends to its window caption every frame,
    // searched for with `rfind` by [`crate::window_util::parse_caption_stats`]
    // ([`crate::runner::Runner::caption_marker`]). The trailing space is part
    // of the contract: the numbers follow it directly.

    /// VODKA and larp-more-better both write `" | larp 87 fps …"`.
    pub const LARP_CAPTION_MARKER: &str = "| larp ";
    /// LARPCity writes `" | LarpCity <build> 87 fps …"`, with a build token
    /// between the marker and the numbers.
    pub const LARPCITY_CAPTION_MARKER: &str = "| LarpCity ";

    // -- Install-folder markers ----------------------------------------------------
    //
    // The files that identify each layer's install folder
    // ([`crate::runner::Runner::has_root_marker`]).

    /// VODKA's marker: its launcher executable beside its own
    /// `launcher-config.json`. Both are required — larp-more-better also
    /// ships a `larp-launcher.exe` at its root but never the config file, so
    /// the config is what makes a folder unambiguously VODKA's.
    pub const VODKA_EXE: &str = "vodka.exe";
    pub const VODKA_LAUNCHER_EXE: &str = "larp-launcher.exe";
    /// The `bin\` subfolder both larp layers run their executable from.
    pub const BIN_DIR: &str = "bin";
    /// larp-more-better's launcher ships this F10 options template; LARPCity
    /// never does, which is what separates the two layers that share
    /// [`LARP_EXE`].
    pub const SETTINGS_TEMPLATE_INI: &str = "settings-template.ini";

    // -- Launch arguments ------------------------------------------------------
    //
    // How ViceBench launches each layer for a run
    // ([`crate::launch::launch_command`]).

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
    // ([`crate::runner::Runner::resolve_settings_ini`]).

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

    // -- Auto-detect locations --------------------------------------------------------
    //
    // Where layers are commonly dropped or installed, probed before asking
    // the person to browse ([`crate::runner::Runner::autodetect_root`]).

    /// The drives probed, in order.
    pub const AUTODETECT_DRIVES: &[&str] = &["C:", "D:", "E:"];
    /// The desktop folder under `USERPROFILE` probed for each layer.
    pub const DESKTOP_DIR: &str = "Desktop";
    /// Conventional install folder names per layer, probed on each drive.
    pub const VODKA_INSTALL_FOLDERS: &[&str] = &["VODKA", "Games\\VODKA", "Program Files\\VODKA"];
    pub const LARP_MORE_BETTER_INSTALL_FOLDERS: &[&str] = &[
        "larp-more-better",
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Runner {
    /// VODKA — the layer ViceBench was built for.
    Vodka,
    /// larp-more-better — the general-purpose in-process runtime, with
    /// the widest picture-settings surface (HDR grading, ray
    /// reconstruction, and more).
    LarpMoreBetter,
    /// LARPCity — the third layer, mapped in-process.
    LarpCity,
}

/// Everything that *describes* a layer — the data a layer differs by.
/// The three built-ins are the three `static` descriptors below; `Runner`'s
/// data accessors delegate to them, so "what a layer is" lives in one place.
/// This is a behavior-preserving extraction (Phase 1a of
/// `docs/port-agnostic-plan.md`): the three statics compose their values
/// from the pinned [`contracts`] constants, never re-spelling a literal, so
/// the existing contract-pin tests transitively pin these too.
pub struct LayerDescriptor {
    /// Stable slug — the serde wire token (`Runner` is `#[serde(rename_all =
    /// "lowercase")]`). Used by the run-record CSV and the persisted
    /// override map. Pinned against serde by
    /// [`tests::descriptor_ids_match_the_serde_wire_tokens`].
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
    /// Upstream registry source (see [`crate::registry_update::source_for`]).
    pub registry_repo: &'static str,
    pub registry_ref: &'static str,
    /// Gitea/Forgejo host for non-GitHub repos; `None` = GitHub raw.
    pub registry_host: Option<&'static str>,
}

/// The install-folder marker as data. Each path is a segment list relative
/// to the folder root, spelled from the pinned [`contracts`] constants.
/// [`Runner::has_root_marker`] evaluates this generically: every `required`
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
    pub launcher_args: &'static [&'static str],
    /// Whether the layer's launch script accepts `-DataRoot <folder>`
    /// (larp-more-better only).
    pub data_root: bool,
}

static VODKA: LayerDescriptor = LayerDescriptor {
    id: "vodka",
    display_name: "VODKA",
    blurb: "Runs the title as its own game process; VIceBench watches that process.",
    target_exe: contracts::VODKA_TARGET_EXE,
    caption_marker: contracts::LARP_CAPTION_MARKER,
    install_folders: contracts::VODKA_INSTALL_FOLDERS,
    local_appdata_folders: &[],
    marker: MarkerSpec {
        required: &[&[contracts::LAUNCHER_CONFIG_JSON]],
        any_of: &[&[contracts::VODKA_EXE], &[contracts::VODKA_LAUNCHER_EXE]],
        forbidden: &[],
    },
    launch: LaunchSpec {
        launcher: Some(contracts::VODKA_LAUNCHER_EXE),
        script: None,
        launcher_args: &[contracts::VODKA_LAUNCH_ARG],
        data_root: false,
    },
    registry_repo: "skuza-oss/vodka",
    registry_ref: "main",
    registry_host: None,
};

static LARP_MORE_BETTER: LayerDescriptor = LayerDescriptor {
    id: "larpmorebetter",
    display_name: "larp-more-better",
    blurb: "Maps the title in-process into larp.exe; the general-purpose runtime with the widest settings surface.",
    target_exe: contracts::LARP_EXE,
    caption_marker: contracts::LARP_CAPTION_MARKER,
    install_folders: contracts::LARP_MORE_BETTER_INSTALL_FOLDERS,
    local_appdata_folders: &[contracts::LOCALAPPDATA_LARP_MORE_BETTER_DIR],
    marker: MarkerSpec {
        required: &[
            &[contracts::BIN_DIR, contracts::LARP_EXE],
            &[contracts::BIN_DIR, contracts::SETTINGS_TEMPLATE_INI],
        ],
        any_of: &[],
        forbidden: &[],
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
};

static LARP_CITY: LayerDescriptor = LayerDescriptor {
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
        forbidden: &[&[contracts::BIN_DIR, contracts::SETTINGS_TEMPLATE_INI]],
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
};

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

impl Runner {
    /// The static descriptor for this layer — the one remaining match
    /// (enum variant → data). Every data accessor below delegates to it, so
    /// "what a layer is" lives in one place; Phase 1b replaces this match
    /// with a registry lookup so a layer can be added without touching the
    /// `Runner` enum.
    pub fn descriptor(self) -> &'static LayerDescriptor {
        match self {
            Runner::Vodka => &VODKA,
            Runner::LarpMoreBetter => &LARP_MORE_BETTER,
            Runner::LarpCity => &LARP_CITY,
        }
    }

    /// All three layers, in the order auto-detection checks them: VODKA
    /// first, so an existing VODKA setup keeps working untouched when
    /// another layer is installed alongside it. larp-more-better is
    /// checked before LARPCity because the two share `bin\larp.exe` as a
    /// root marker; larp-more-better's marker is the stricter of the two
    /// (it also requires `bin\settings-template.ini`, which LARPCity
    /// never ships), so checking it first means an larp-more-better
    /// folder is never mistaken for LARPCity's.
    pub const ALL: [Runner; 3] = [Runner::Vodka, Runner::LarpMoreBetter, Runner::LarpCity];

    pub fn display_name(self) -> &'static str {
        self.descriptor().display_name
    }

    /// One line on what this layer is, for the runner picker's help
    /// text — enough to make the choice without reading the docs.
    pub fn blurb(self) -> &'static str {
        self.descriptor().blurb
    }

    /// Whether `dir` looks like this layer's install folder. VODKA's is
    /// wherever `vodka.exe` / `vodka-launcher.exe` live. larp-more-better
    /// and LARPCity both run `bin\larp.exe`, so that alone can't tell them
    /// apart: larp-more-better's launcher also ships `bin\settings-template.ini`
    /// (the F10 options template), which LARPCity never carries. Requiring
    /// that file for larp-more-better and excluding it for LARPCity keeps
    /// the two markers mutually exclusive, so neither is ever mistaken for
    /// the other no matter the detection order. Evaluated generically off
    /// the descriptor's [`MarkerSpec`]: every `required` path must exist, at
    /// least one `any_of` path must exist when the list is non-empty, and no
    /// `forbidden` path may exist.
    pub fn has_root_marker(self, dir: &Path) -> bool {
        let marker = &self.descriptor().marker;
        marker
            .required
            .iter()
            .all(|path| join_segments(dir, path).is_file())
            && (marker.any_of.is_empty()
                || marker
                    .any_of
                    .iter()
                    .any(|path| join_segments(dir, path).is_file()))
            && marker
                .forbidden
                .iter()
                .all(|path| !join_segments(dir, path).is_file())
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
    pub fn resolve_settings_ini(self, root: &Path) -> Option<PathBuf> {
        match self {
            Runner::Vodka => {
                let launcher_config = root.join(contracts::LAUNCHER_CONFIG_JSON);
                let data_dir = config_snapshot::read(&launcher_config)?.data_dir?;
                Some(config_snapshot::settings_ini_path(&data_dir))
            }
            Runner::LarpMoreBetter => {
                // The game writes settings.ini under `data\<title-id>\`,
                // where the title id is an 8-hex-named subdirectory of
                // `data\` (the game manifest's <TitleId>, else the
                // smallest such directory — see larp-more-better's own
                // launcher). Find the directory that already holds a
                // settings.ini; failing that the smallest 8-hex one; with
                // none yet, the placeholder id, so saving creates the file.
                let data = root.join(contracts::DATA_DIR);
                let mut title_dirs: Vec<PathBuf> = std::fs::read_dir(&data)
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
                    .unwrap_or_else(|| data.join(contracts::PLACEHOLDER_TITLE_ID));
                Some(title_dir.join(contracts::SETTINGS_INI))
            }
            Runner::LarpCity => {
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
        }
    }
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

    use super::Runner;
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
        assert_eq!(Runner::Vodka.display_name(), "VODKA");
        assert_eq!(Runner::LarpMoreBetter.display_name(), "larp-more-better");
        assert_eq!(Runner::LarpCity.display_name(), "LARPCity");
    }

    /// Each blurb is a real one-liner and the three never share one.
    #[test]
    fn blurbs_are_present_and_distinct() {
        let blurbs = [
            Runner::Vodka.blurb(),
            Runner::LarpMoreBetter.blurb(),
            Runner::LarpCity.blurb(),
        ];
        for blurb in blurbs {
            assert!(!blurb.trim().is_empty(), "blurb must not be empty");
        }
        assert_ne!(blurbs[0], blurbs[1]);
        assert_ne!(blurbs[0], blurbs[2]);
        assert_ne!(blurbs[1], blurbs[2]);
    }

    /// VODKA runs the title as its own process; both larp layers map it
    /// in-process into `larp.exe`, so that's the process to watch.
    #[test]
    fn default_target_exe_points_at_the_watched_process() {
        assert_eq!(
            Runner::Vodka.default_target_exe(),
            "game_scarlett_master.exe"
        );
        assert_eq!(Runner::LarpMoreBetter.default_target_exe(), "larp.exe");
        assert_eq!(Runner::LarpCity.default_target_exe(), "larp.exe");
    }

    /// VODKA and larp-more-better share the same `Meter::frame` suffix
    /// marker; LARPCity's carries a build token between marker and numbers.
    #[test]
    fn caption_markers_match_the_layers_stats_suffix() {
        assert_eq!(Runner::Vodka.caption_marker(), "| larp ");
        assert_eq!(Runner::LarpMoreBetter.caption_marker(), "| larp ");
        assert_eq!(Runner::LarpCity.caption_marker(), "| LarpCity ");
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
        assert_eq!(contracts::VODKA_TARGET_EXE, "game_scarlett_master.exe");
        assert_eq!(contracts::LARP_EXE, "larp.exe");
        assert_eq!(contracts::LARP_CAPTION_MARKER, "| larp ");
        assert_eq!(contracts::LARPCITY_CAPTION_MARKER, "| LarpCity ");
        assert_eq!(contracts::VODKA_EXE, "vodka.exe");
        assert_eq!(contracts::VODKA_LAUNCHER_EXE, "larp-launcher.exe");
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
            ["VODKA", "Games\\VODKA", "Program Files\\VODKA"]
        );
        assert_eq!(
            contracts::LARP_MORE_BETTER_INSTALL_FOLDERS,
            [
                "larp-more-better",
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
    }

    /// The accessors must serve exactly the pinned contract values, so an
    /// edit to either side fails here rather than diverging silently.
    #[test]
    fn accessors_serve_the_pinned_contracts() {
        assert_eq!(
            Runner::Vodka.default_target_exe(),
            contracts::VODKA_TARGET_EXE
        );
        assert_eq!(
            Runner::LarpMoreBetter.default_target_exe(),
            contracts::LARP_EXE
        );
        assert_eq!(Runner::LarpCity.default_target_exe(), contracts::LARP_EXE);
        assert_eq!(
            Runner::Vodka.caption_marker(),
            contracts::LARP_CAPTION_MARKER
        );
        assert_eq!(
            Runner::LarpMoreBetter.caption_marker(),
            contracts::LARP_CAPTION_MARKER
        );
        assert_eq!(
            Runner::LarpCity.caption_marker(),
            contracts::LARPCITY_CAPTION_MARKER
        );
    }

    /// The descriptor's slug is what the run-record CSV and the persisted
    /// override map key off (via [`crate::registry_update::source_for`] and
    /// friends) — it must never drift from what serde actually emits for
    /// `Runner`, or a persisted key written under one would be unreadable
    /// under the other.
    #[test]
    fn descriptor_ids_match_the_serde_wire_tokens() {
        for runner in Runner::ALL {
            // serde_json::to_string of a unit-variant enum yields a quoted
            // JSON string (`"vodka"`); round-trip it back into a `String` to
            // get the bare wire token to compare against the descriptor id.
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
        for exe in [contracts::VODKA_TARGET_EXE, contracts::LARP_EXE] {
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

    /// VODKA's folder is its launcher executable beside its own
    /// `launcher-config.json`; the config file is what separates it from
    /// larp-more-better, which also carries a `larp-launcher.exe` at its root.
    #[test]
    fn vodka_matches_on_its_launcher_beside_its_config() {
        let root = TempRoot::new("vodka");
        assert!(
            !Runner::Vodka.has_root_marker(root.path()),
            "an empty folder is not VODKA"
        );

        let empty_config = TempRoot::new("vodka-config-only");
        std::fs::write(
            empty_config.path().join(contracts::LAUNCHER_CONFIG_JSON),
            b"{}",
        )
        .unwrap();
        assert!(
            !Runner::Vodka.has_root_marker(empty_config.path()),
            "the config alone (no launcher executable) is not VODKA"
        );

        let launcher_only = TempRoot::new("vodka-launcher-only");
        std::fs::write(
            launcher_only.path().join(contracts::VODKA_LAUNCHER_EXE),
            b"",
        )
        .unwrap();
        assert!(
            !Runner::Vodka.has_root_marker(launcher_only.path()),
            "larp-launcher.exe alone is larp-more-better's shape, not VODKA's"
        );

        let vodka_exe_only = TempRoot::new("vodka-exe-only");
        std::fs::write(vodka_exe_only.path().join(contracts::VODKA_EXE), b"").unwrap();
        assert!(
            !Runner::Vodka.has_root_marker(vodka_exe_only.path()),
            "vodka.exe without the launcher config is not the VODKA install root"
        );

        std::fs::write(root.path().join(contracts::VODKA_LAUNCHER_EXE), b"").unwrap();
        std::fs::write(root.path().join(contracts::LAUNCHER_CONFIG_JSON), b"{}").unwrap();
        assert!(
            Runner::Vodka.has_root_marker(root.path()),
            "the launcher beside its config marks VODKA"
        );

        let with_vodka_exe = TempRoot::new("vodka-exe");
        std::fs::write(with_vodka_exe.path().join(contracts::VODKA_EXE), b"").unwrap();
        std::fs::write(
            with_vodka_exe.path().join(contracts::LAUNCHER_CONFIG_JSON),
            b"{}",
        )
        .unwrap();
        assert!(
            Runner::Vodka.has_root_marker(with_vodka_exe.path()),
            "vodka.exe beside the config also marks VODKA"
        );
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
            Runner::LarpMoreBetter.has_root_marker(lmb.path()),
            "larp.exe + template marks larp-more-better"
        );
        assert!(
            !Runner::LarpCity.has_root_marker(lmb.path()),
            "the template excludes LARPCity"
        );

        // larp.exe alone → LARPCity, NOT larp-more-better.
        let lc = TempRoot::new("lc-marker");
        write_larp_exe(lc.path());
        assert!(
            Runner::LarpCity.has_root_marker(lc.path()),
            "larp.exe alone marks LARPCity"
        );
        assert!(
            !Runner::LarpMoreBetter.has_root_marker(lc.path()),
            "without the template it is not larp-more-better"
        );

        // The template alone (no larp.exe) marks neither.
        let bare = TempRoot::new("template-only");
        write_settings_template(bare.path());
        assert!(!Runner::LarpMoreBetter.has_root_marker(bare.path()));
        assert!(!Runner::LarpCity.has_root_marker(bare.path()));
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

        let resolved = Runner::Vodka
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
            Runner::Vodka.resolve_settings_ini(root.path()).is_none(),
            "no config at all"
        );

        std::fs::write(
            root.path().join(contracts::LAUNCHER_CONFIG_JSON),
            r#"{"paths": {}}"#,
        )
        .unwrap();
        assert!(
            Runner::Vodka.resolve_settings_ini(root.path()).is_none(),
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

        let resolved = Runner::LarpMoreBetter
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

        let resolved = Runner::LarpMoreBetter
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
        let resolved = Runner::LarpMoreBetter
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

        let resolved = Runner::LarpCity.resolve_settings_ini(root.path()).unwrap();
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
        let resolved = Runner::LarpCity.resolve_settings_ini(root.path()).unwrap();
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
        let resolved = Runner::LarpCity.resolve_settings_ini(root.path()).unwrap();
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
            Runner::LarpMoreBetter.local_appdata_folder_names(),
            &[contracts::LOCALAPPDATA_LARP_MORE_BETTER_DIR]
        );
        assert_eq!(
            Runner::LarpCity.local_appdata_folder_names(),
            &[contracts::LOCALAPPDATA_LARP_CITY_DIR]
        );
        assert!(Runner::Vodka.local_appdata_folder_names().is_empty());
    }
}
