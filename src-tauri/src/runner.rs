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

impl Runner {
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
        match self {
            Runner::Vodka => "VODKA",
            Runner::LarpMoreBetter => "larp-more-better",
            Runner::LarpCity => "LARPCity",
        }
    }

    /// One line on what this layer is, for the runner picker's help
    /// text — enough to make the choice without reading the docs.
    pub fn blurb(self) -> &'static str {
        match self {
            Runner::Vodka => {
                "Runs the title as its own game process; VIceBench watches that process."
            }
            Runner::LarpMoreBetter => {
                "Maps the title in-process into larp.exe; the general-purpose runtime with the widest settings surface."
            }
            Runner::LarpCity => {
                "Maps the title in-process into larp.exe; VIceBench watches larp.exe."
            }
        }
    }

    /// Whether `dir` looks like this layer's install folder. VODKA's is
    /// wherever `vodka.exe` / `vodka-launcher.exe` live. larp-more-better
    /// and LARPCity both run `bin\larp.exe`, so that alone can't tell them
    /// apart: larp-more-better's launcher also ships `bin\settings-template.ini`
    /// (the F10 options template), which LARPCity never carries. Requiring
    /// that file for larp-more-better and excluding it for LARPCity keeps
    /// the two markers mutually exclusive, so neither is ever mistaken for
    /// the other no matter the detection order.
    pub fn has_root_marker(self, dir: &Path) -> bool {
        let larp_exe = dir.join("bin").join("larp.exe").is_file();
        let settings_template = dir.join("bin").join("settings-template.ini").is_file();
        match self {
            Runner::Vodka => {
                dir.join("vodka.exe").is_file() || dir.join("vodka-launcher.exe").is_file()
            }
            Runner::LarpMoreBetter => larp_exe && settings_template,
            Runner::LarpCity => larp_exe && !settings_template,
        }
    }

    /// The process ViceBench watches by default: the title's own
    /// executable under VODKA, the layer's own under LARPCity (which
    /// maps the title in-process, so there is no separate title
    /// process to watch).
    pub fn default_target_exe(self) -> &'static str {
        match self {
            Runner::Vodka => "game_scarlett_master.exe",
            Runner::LarpMoreBetter => "larp.exe",
            Runner::LarpCity => "larp.exe",
        }
    }

    /// The marker this layer appends to its window caption's live-stats
    /// suffix, searched for with `rfind` (see
    /// [`crate::window_util::parse_caption_stats`]). VODKA and
    /// larp-more-better both write `" | larp 87 fps …"` (the same
    /// `Meter::frame` format); LARPCity writes `" | LarpCity <build> 87
    /// fps …"`, with a build token between the marker and the numbers.
    pub fn caption_marker(self) -> &'static str {
        match self {
            Runner::Vodka => "| larp ",
            Runner::LarpMoreBetter => "| larp ",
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
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            candidates.push(dir.to_path_buf());
            if let Some(parent) = dir.parent() {
                candidates.push(parent.to_path_buf());
            }
        }
        // A few conventional install spots.
        for drive in ["C:", "D:", "E:"] {
            for name in self.install_folder_names() {
                candidates.push(PathBuf::from(format!("{drive}\\{name}")));
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            candidates.push(
                PathBuf::from(profile)
                    .join("Desktop")
                    .join(self.display_name()),
            );
        }

        candidates.into_iter().find(|c| self.has_root_marker(c))
    }

    fn install_folder_names(self) -> &'static [&'static str] {
        match self {
            Runner::Vodka => &["VODKA", "Games\\VODKA", "Program Files\\VODKA"],
            Runner::LarpMoreBetter => &[
                "larp-more-better",
                "Games\\larp-more-better",
                "Program Files\\larp-more-better",
            ],
            Runner::LarpCity => &[
                "LARPCity",
                "Larp",
                "Games\\LARPCity",
                "Games\\Larp",
                "Program Files\\LARPCity",
                "Program Files\\Larp",
            ],
        }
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
                let launcher_config = root.join("launcher-config.json");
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
                let data = root.join("data");
                let mut title_dirs: Vec<PathBuf> = std::fs::read_dir(&data)
                    .map(|entries| {
                        entries
                            .flatten()
                            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                            .map(|e| e.path())
                            .filter(|p| {
                                p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                                    n.len() == 8 && n.bytes().all(|b| b.is_ascii_hexdigit())
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                title_dirs.sort();
                let title_dir = title_dirs
                    .iter()
                    .find(|p| p.join("settings.ini").is_file())
                    .cloned()
                    .or_else(|| title_dirs.first().cloned())
                    .unwrap_or_else(|| data.join("00000000"));
                Some(title_dir.join("settings.ini"))
            }
            Runner::LarpCity => {
                let bundled = root
                    .join("data")
                    .join(config_snapshot::SETTINGS_SUBDIR)
                    .join("settings.ini");
                if bundled.is_file() {
                    return Some(bundled);
                }
                let local = std::env::var_os("LOCALAPPDATA").map(|p| {
                    PathBuf::from(p)
                        .join("larp")
                        .join("data")
                        .join(config_snapshot::SETTINGS_SUBDIR)
                        .join("settings.ini")
                });
                if local.as_ref().is_some_and(|p| p.is_file()) {
                    return local;
                }
                Some(bundled)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::Runner;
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
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("bin").join("larp.exe"), b"").unwrap();
    }

    /// Creates `dir\bin\settings-template.ini` (larp-more-better's marker).
    fn write_settings_template(root: &Path) {
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("bin").join("settings-template.ini"), b"").unwrap();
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

    /// VODKA's marker is either of its executables; nothing else matches.
    #[test]
    fn vodka_matches_on_either_executable() {
        let root = TempRoot::new("vodka");
        assert!(
            !Runner::Vodka.has_root_marker(root.path()),
            "an empty folder is not VODKA"
        );
        std::fs::write(root.path().join("vodka.exe"), b"").unwrap();
        assert!(
            Runner::Vodka.has_root_marker(root.path()),
            "vodka.exe alone marks VODKA"
        );

        let launcher = TempRoot::new("vodka-launcher");
        std::fs::write(launcher.path().join("vodka-launcher.exe"), b"").unwrap();
        assert!(
            Runner::Vodka.has_root_marker(launcher.path()),
            "vodka-launcher.exe alone also marks VODKA"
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
            root.path().join("launcher-config.json"),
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
                .join("settings.ini")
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

        std::fs::write(root.path().join("launcher-config.json"), r#"{"paths": {}}"#).unwrap();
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
        let data = root.path().join("data");
        std::fs::create_dir_all(data.join("00000000")).unwrap();
        std::fs::create_dir_all(data.join("1A2B3C4D")).unwrap();
        std::fs::write(data.join("1A2B3C4D").join("settings.ini"), b"").unwrap();

        let resolved = Runner::LarpMoreBetter
            .resolve_settings_ini(root.path())
            .unwrap();
        assert_eq!(resolved, data.join("1A2B3C4D").join("settings.ini"));
    }

    /// With no settings.ini anywhere, the smallest 8-hex dir wins — and
    /// anything that isn't an 8-hex-named DIRECTORY is ignored entirely.
    #[test]
    fn larp_more_better_falls_back_to_the_smallest_8_hex_dir() {
        let root = TempRoot::new("lmb-smallest");
        let data = root.path().join("data");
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
        assert_eq!(resolved, data.join("1A2B3C4D").join("settings.ini"));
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
                .join("data")
                .join("00000000")
                .join("settings.ini")
        );
    }

    /// The bundled `data\<SETTINGS_SUBDIR>\settings.ini` wins whenever it
    /// exists, whatever `%LOCALAPPDATA%` holds.
    #[test]
    fn larp_city_prefers_the_bundled_settings() {
        let root = TempRoot::new("lc-bundled");
        let bundled = root
            .path()
            .join("data")
            .join(config_snapshot::SETTINGS_SUBDIR)
            .join("settings.ini");
        std::fs::create_dir_all(bundled.parent().unwrap()).unwrap();
        std::fs::write(&bundled, b"").unwrap();

        let resolved = Runner::LarpCity.resolve_settings_ini(root.path()).unwrap();
        assert_eq!(resolved, bundled);
    }

    /// The two tests below both read `LOCALAPPDATA`, which is process-wide:
    /// the mutex keeps them from racing each other (nothing else in the
    /// crate reads it, so no other test needs this lock).
    static LOCALAPPDATA_LOCK: Mutex<()> = Mutex::new(());

    fn set_localappdata(dir: &Path) {
        // SAFETY: Edition 2024 marks the env setters `unsafe` because mutating
        // the process environment can race a concurrent environment access on
        // another thread. `LOCALAPPDATA_LOCK` (above) serializes the only two
        // tests that read or write `LOCALAPPDATA` — the sole reader being
        // `resolve_settings_ini` via `std::env::var_os` — so those two never
        // overlap. This helper is test-only: no production code path calls it,
        // so the shipped app never mutates the environment.
        unsafe { std::env::set_var("LOCALAPPDATA", dir) };
    }

    /// No bundled file: the `%LOCALAPPDATA%\larp\data\...` copy wins when
    /// it exists.
    #[test]
    fn larp_city_falls_back_to_the_local_appdata_copy() {
        let _guard = LOCALAPPDATA_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let local = TempRoot::new("lc-local");
        let local_settings = local
            .path()
            .join("larp")
            .join("data")
            .join(config_snapshot::SETTINGS_SUBDIR)
            .join("settings.ini");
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
        let _guard = LOCALAPPDATA_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Point LOCALAPPDATA at an empty dir so no stray copy can win.
        let empty = TempRoot::new("lc-empty-local");
        set_localappdata(empty.path());

        let root = TempRoot::new("lc-default");
        let resolved = Runner::LarpCity.resolve_settings_ini(root.path()).unwrap();
        assert_eq!(
            resolved,
            root.path()
                .join("data")
                .join(config_snapshot::SETTINGS_SUBDIR)
                .join("settings.ini")
        );
    }
}
