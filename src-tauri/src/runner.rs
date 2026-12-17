//! Which compatibility layer ViceBench is benchmarking: VODKA or
//! LARPCity. Both run GTA VI's story mode through the same title, but
//! they differ in where they install, where their `settings.ini` lives,
//! what their window caption's stats marker looks like, and which
//! process actually runs the title (VODKA runs it as its own
//! `game_scarlett_master.exe`; LARPCity maps it in-process into
//! `larp.exe`, so that's the process to watch). Everything that differs
//! per layer is one method on [`Runner`] here, so the rest of the app
//! never branches on the layer by name.
//!
//! The layer in effect is picked once at launch: a manual pick in App
//! settings always wins and is remembered; with no pick, whichever
//! layer's install folder is found first is used (VODKA checked first,
//! so a machine with both keeps benchmarking VODKA until the person
//! switches).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config_snapshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Runner {
    /// VODKA — the layer ViceBench was built for.
    Vodka,
    /// LARPCity — the second layer, mapped in-process.
    LarpCity,
}

impl Runner {
    /// Both layers, in the order auto-detection checks them: VODKA
    /// first, so an existing VODKA setup keeps working untouched when
    /// LARPCity is installed alongside it.
    pub const ALL: [Runner; 2] = [Runner::Vodka, Runner::LarpCity];

    pub fn display_name(self) -> &'static str {
        match self {
            Runner::Vodka => "VODKA",
            Runner::LarpCity => "LARPCity",
        }
    }

    /// One line on what this layer is, for the runner picker's help
    /// text — enough to make the choice without reading the docs.
    pub fn blurb(self) -> &'static str {
        match self {
            Runner::Vodka => "Runs the title as its own game process; ViceBench watches that process.",
            Runner::LarpCity => "Maps the title in-process into larp.exe; ViceBench watches larp.exe.",
        }
    }

    /// Whether `dir` looks like this layer's install folder. VODKA's is
    /// wherever `vodka.exe` / `vodka-launcher.exe` live; LARPCity's is
    /// the `Larp` folder whose `bin\larp.exe` is the runtime.
    pub fn has_root_marker(self, dir: &Path) -> bool {
        match self {
            Runner::Vodka => dir.join("vodka.exe").is_file() || dir.join("vodka-launcher.exe").is_file(),
            Runner::LarpCity => dir.join("bin").join("larp.exe").is_file(),
        }
    }

    /// The process ViceBench watches by default: the title's own
    /// executable under VODKA, the layer's own under LARPCity (which
    /// maps the title in-process, so there is no separate title
    /// process to watch).
    pub fn default_target_exe(self) -> &'static str {
        match self {
            Runner::Vodka => "game_scarlett_master.exe",
            Runner::LarpCity => "larp.exe",
        }
    }

    /// The marker this layer appends to its window caption's live-stats
    /// suffix, searched for with `rfind` (see
    /// [`crate::window_util::parse_caption_stats`]). VODKA writes
    /// `" | larp 87 fps …"`; LARPCity writes `" | LarpCity <build> 87
    /// fps …"`, with a build token between the marker and the numbers.
    pub fn caption_marker(self) -> &'static str {
        match self {
            Runner::Vodka => "| larp ",
            Runner::LarpCity => "| LarpCity ",
        }
    }

    /// Looks in a handful of places each layer is commonly dropped or
    /// installed, before asking the person to browse for it. Only ever
    /// called while the layer's root is still unset, so a deliberate
    /// "none of the above" always wins.
    pub fn autodetect_root(self) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        // vicebench is very often dropped straight into (or just beside)
        // the layer's folder itself.
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.to_path_buf());
                if let Some(parent) = dir.parent() {
                    candidates.push(parent.to_path_buf());
                }
            }
        }
        // A few conventional install spots.
        for drive in ["C:", "D:", "E:"] {
            for name in self.install_folder_names() {
                candidates.push(PathBuf::from(format!("{drive}\\{name}")));
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            candidates.push(PathBuf::from(profile).join("Desktop").join(self.display_name()));
        }

        candidates.into_iter().find(|c| self.has_root_marker(c))
    }

    fn install_folder_names(self) -> &'static [&'static str] {
        match self {
            Runner::Vodka => &["VODKA", "Games\\VODKA", "Program Files\\VODKA"],
            Runner::LarpCity => &["LARPCity", "Larp", "Games\\LARPCity", "Games\\Larp", "Program Files\\LARPCity", "Program Files\\Larp"],
        }
    }

    /// Resolves `settings.ini`'s path under this layer's install folder:
    ///
    /// - **VODKA**: via its `launcher-config.json`'s own `dataDir` — the
    ///   launcher owns that file, so this is exactly where it will look.
    ///   `None` when the config can't be read (the person can set the
    ///   override manually).
    /// - **LARPCity**: the bundled launchers set `LARP_DATA_DIR` to
    ///   `<root>\data`, so saves and `settings.ini` live under
    ///   `<root>\data\7952987A\`; with no `LARP_DATA_DIR` set, the
    ///   Windows default is `%LOCALAPPDATA%\larp\data`. Whichever of the
    ///   two actually has a `settings.ini` wins; with neither yet, the
    ///   root-relative one is the default (saving creates it).
    pub fn resolve_settings_ini(self, root: &Path) -> Option<PathBuf> {
        match self {
            Runner::Vodka => {
                let launcher_config = root.join("launcher-config.json");
                let data_dir = config_snapshot::read(&launcher_config)?.data_dir?;
                Some(config_snapshot::settings_ini_path(&data_dir))
            }
            Runner::LarpCity => {
                let bundled = root.join("data").join(config_snapshot::SETTINGS_SUBDIR).join("settings.ini");
                if bundled.is_file() {
                    return Some(bundled);
                }
                let local = std::env::var_os("LOCALAPPDATA").map(|p| {
                    PathBuf::from(p).join("larp").join("data").join(config_snapshot::SETTINGS_SUBDIR).join("settings.ini")
                });
                if local.as_ref().is_some_and(|p| p.is_file()) {
                    return local;
                }
                Some(bundled)
            }
        }
    }
}