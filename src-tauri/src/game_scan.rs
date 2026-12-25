//! A bounded, read-only search for the game executable on disk, so the
//! onboarding "game found" step can confirm the title is set up without the
//! person browsing for it.
//!
//! The search is deliberately narrow — the spots a layer's own launcher
//! config and the configured layer roots point near, plus the folders beside
//! VIceBench itself. No full-drive walk: a miss just leaves the onboarding
//! step open, and manual browsing stays the last resort. Everything here is
//! `is_file`/`read_dir` probing only — nothing is written, moved, or executed.

use std::path::{Path, PathBuf};

use crate::app_config::AppConfig;
use crate::runner::{LayerId, contracts};

/// The source label for a hit that IS the layer root: the two larp layers map
/// the title in-process into `larp.exe`, whose `bin\` copy is the layer's own
/// root marker, so for them the game is found exactly when the layer root is.
const SOURCE_LAYER_ROOT: &str = "layer root";

/// What a scan found: the game executable and the probe that located it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameHit {
    /// The game executable's full path.
    pub exe_path: PathBuf,
    /// The folder the game lives in — the exe's parent for VODKA, the layer
    /// root for the two larp layers. The broader layer scan probes this
    /// folder's neighbourhood for layer roots that are still unset.
    pub game_dir: PathBuf,
    /// Which probe found it, for display: `"launcher config"`,
    /// `"layer folder"`, `"beside VIceBench"`, or `"layer root"`.
    pub source: &'static str,
}

/// Searches for the game executable of the layer in effect, bounded to the
/// spots most likely to hold it:
///
/// 1. **VODKA** — its `launcher-config.json` `paths.gameDir` (the launcher's
///    own record of where the title lives), then the configured layer roots
///    and their immediate neighbourhood (the title sits at the game-folder
///    root with the layer nested one level inside it, so the exe can be the
///    root itself, one level up, or one level down), then the folders beside
///    VIceBench itself (the common "dropped it next to the benchmark" case).
/// 2. **The two larp layers** — the title runs in-process into `larp.exe`,
///    whose `bin\` copy IS the layer's root marker, so the game is found
///    exactly when the layer root is found; no separate search is needed.
///
/// `None` when nothing is found — the onboarding step stays open and manual
/// browsing is the last resort.
pub fn scan(config: &AppConfig) -> Option<GameHit> {
    let runner = config.active_runner()?;
    let descriptor = runner.descriptor();
    // A layer that launches through its own script maps the title in-process
    // into its own `bin\` executable — the root marker IS the game, so no
    // separate search is needed. A layer that launches through its own
    // launcher executable (no script) runs the title as a distinct process
    // the launcher's own config points at, which needs the deeper scan below.
    if descriptor.launch.script.is_some() {
        let root = config.root_for(runner)?;
        let exe = root.join(contracts::BIN_DIR).join(descriptor.target_exe);
        if exe.is_file() {
            return Some(GameHit {
                exe_path: exe,
                game_dir: root.to_path_buf(),
                source: SOURCE_LAYER_ROOT,
            });
        }
        None
    } else {
        find_title(config, runner)
    }
}

/// The broader layer scan: probe near the game folder for `runner`'s root
/// marker — for layers whose root is still unset. Probes the game folder
/// itself, its parent, and its immediate subfolders (the layer is often
/// nested one level inside the game folder). Bounded to those three spots —
/// no full-drive walk.
pub(crate) fn scan_layer_root(runner: LayerId, game_dir: &Path) -> Option<PathBuf> {
    let mut candidates = vec![game_dir.to_path_buf()];
    if let Some(parent) = game_dir.parent() {
        candidates.push(parent.to_path_buf());
    }
    if let Ok(entries) = std::fs::read_dir(game_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                candidates.push(path);
            }
        }
    }
    candidates.into_iter().find(|c| runner.has_root_marker(c))
}

/// Startup scan: find the game exe, and for any layer whose root is still
/// unset, probe near the found game folder for that layer's root marker
/// (writing the finding into `config`, like `AppConfig::load`'s own
/// autodetect). Returns the game hit for the onboarding step.
///
/// Only called once at startup and on user actions that change the layer or
/// its roots — never on the telemetry tick, so the bounded probing here never
/// lands on the 20 Hz path.
pub fn startup_scan(config: &mut AppConfig) -> Option<GameHit> {
    let hit = scan(config)?;
    // The broader layer scan only applies to a real game-folder hit (VODKA):
    // for the two larp layers the hit IS the layer root (the title runs
    // in-process into `larp.exe`), so there's no separate game folder to
    // probe near for unset roots.
    if hit.source == SOURCE_LAYER_ROOT {
        return Some(hit);
    }
    for runner in LayerId::all() {
        if config.root_for(runner).is_none()
            && let Some(root) = scan_layer_root(runner, &hit.game_dir)
        {
            config.set_root(runner, root);
        }
    }
    Some(hit)
}

/// The deeper scan for a layer that launches through its own launcher
/// executable (no launch script): the title runs as a distinct process the
/// launcher points at. Keyed on the descriptor, not layer identity — the exe
/// probed is the title's own, and the launcher-config step only
/// runs for a layer whose settings come from a `launcher-config.json`, so a
/// new launcher-based layer is scanned correctly without a new arm.
pub(crate) fn find_title(config: &AppConfig, runner: LayerId) -> Option<GameHit> {
    let exe_name = contracts::TITLE_EXE;
    // 1. The launcher's own record of where the title lives — only a
    //    launcher-config layer keeps that record.
    if runner.descriptor().settings_layout == crate::runner::SettingsLayout::LauncherConfigJson
        && let Some(root) = config.root_for(runner)
    {
        let launcher_config = runner.launcher_config_path(root);
        if let Some(cfg) = crate::config_snapshot::read(&launcher_config)
            && let Some(game_dir) = cfg.game_dir
        {
            let exe = game_dir.join(exe_name);
            if exe.is_file() {
                return Some(GameHit {
                    exe_path: exe,
                    game_dir,
                    source: "launcher config",
                });
            }
        }
    }
    // The game a layer was last started with by hand.
    if let Some(args) = config.started_with.get(runner.descriptor().id)
        && let Some(exe) = crate::launch::game_in(runner, args)
        && exe.is_file()
        && let Some(dir) = exe.parent()
    {
        return Some(GameHit {
            exe_path: exe.to_path_buf(),
            game_dir: dir.to_path_buf(),
            source: "last start",
        });
    }
    // 2. The configured layer roots and their immediate neighbourhood.
    for root in configured_roots(config) {
        if let Some(hit) = probe_neighbourhood(root, exe_name, "layer folder") {
            return Some(hit);
        }
    }
    // The one VODKA's launcher starts: it's the same game under every layer.
    if let Some(game_dir) = crate::runner::vodka_config_path()
        .and_then(|path| crate::config_snapshot::read(&path))
        .and_then(|config| config.game_dir)
    {
        let exe = game_dir.join(exe_name);
        if exe.is_file() {
            return Some(GameHit {
                exe_path: exe,
                game_dir,
                source: "launcher config",
            });
        }
    }
    // 3. Beside VIceBench itself — its own folder and the parent, the common
    //    "dropped it next to the benchmark" case.
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let mut candidates = vec![dir.to_path_buf()];
        if let Some(parent) = dir.parent() {
            candidates.push(parent.to_path_buf());
        }
        for dir in candidates {
            let exe = dir.join(exe_name);
            if exe.is_file() {
                return Some(GameHit {
                    exe_path: exe.clone(),
                    game_dir: dir,
                    source: "beside VIceBench",
                });
            }
        }
    }
    None
}

/// Every layer root the config points at, in probe order (VODKA first, so a
/// machine with more than one resolves the same way [`AppConfig::active_runner`]
/// does).
fn configured_roots(config: &AppConfig) -> impl Iterator<Item = &'_ Path> {
    LayerId::all()
        .into_iter()
        .filter_map(move |runner| config.root_for(runner))
}

/// Probes `dir` itself, its parent (one level up), and its immediate
/// subfolders (one level down) for `exe_name`. The title sits at the
/// game-folder root with the layer nested one level inside it, so the exe can
/// be any of the three. Bounded to those spots — no recursive walk.
fn probe_neighbourhood(dir: &Path, exe_name: &str, source: &'static str) -> Option<GameHit> {
    // The folder itself.
    let exe = dir.join(exe_name);
    if exe.is_file() {
        return Some(GameHit {
            exe_path: exe,
            game_dir: dir.to_path_buf(),
            source,
        });
    }
    // One level up: the layer is often nested inside the game folder.
    if let Some(parent) = dir.parent() {
        let exe = parent.join(exe_name);
        if exe.is_file() {
            return Some(GameHit {
                exe_path: exe,
                game_dir: parent.to_path_buf(),
                source,
            });
        }
    }
    // One level down: the immediate subfolders (bounded — one level).
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                let exe = path.join(exe_name);
                if exe.is_file() {
                    return Some(GameHit {
                        exe_path: exe,
                        game_dir: path,
                        source,
                    });
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use std::path::PathBuf;

    /// A tempdir that removes itself on drop, so each test gets a clean slate.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "vicebench-game-scan-{}-{}-{}",
                tag,
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write(path: &Path, contents: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    /// The shipped layout: the title exe sits at the game-folder root with the
    /// VODKA layer nested one level inside it.
    #[test]
    fn scan_finds_the_game_exe_one_level_above_a_nested_layer() {
        let dir = TempDir::new("nested");
        let game = dir.path().join("Larp Game Files");
        write(&game.join("game_scarlett_master.exe"), "");
        write(&game.join("VODKA").join("vodka.exe"), "");
        write(&game.join("VODKA").join("launcher-config.json"), "{}");

        let config = AppConfig::default().with_root(LayerId::VODKA, game.join("VODKA"));

        let hit = scan(&config).unwrap();
        assert_eq!(hit.exe_path, game.join("game_scarlett_master.exe"));
        assert_eq!(hit.game_dir, game);
        assert_eq!(hit.source, "layer folder");
    }

    /// The launcher's own `gameDir` record wins over the neighbourhood probe.
    #[test]
    fn scan_prefers_the_launcher_config_game_dir() {
        let dir = TempDir::new("gameDir");
        let game = dir.path().join("game");
        let layer = dir.path().join("layer");
        write(&game.join("game_scarlett_master.exe"), "");
        write(&layer.join("vodka.exe"), "");
        write(
            &layer.join("launcher-config.json"),
            &format!(
                "{{\"paths\":{{\"gameDir\":\"{}\"}}}}",
                game.display().to_string().replace('\\', "\\\\")
            ),
        );

        let config = AppConfig::default().with_root(LayerId::VODKA, layer);

        let hit = scan(&config).unwrap();
        assert_eq!(hit.exe_path, game.join("game_scarlett_master.exe"));
        assert_eq!(hit.source, "launcher config");
    }

    /// The exe sitting directly in the configured root is found too.
    #[test]
    fn scan_finds_the_game_exe_in_the_root_itself() {
        let dir = TempDir::new("in-root");
        write(&dir.path().join("game_scarlett_master.exe"), "");
        write(&dir.path().join("vodka.exe"), "");
        write(&dir.path().join("launcher-config.json"), "{}");

        let config = AppConfig::default().with_root(LayerId::VODKA, dir.path().to_path_buf());

        let hit = scan(&config).unwrap();
        assert_eq!(hit.exe_path, dir.path().join("game_scarlett_master.exe"));
        assert_eq!(hit.source, "layer folder");
    }

    /// For the larp layers the game exe IS the layer's `bin\larp.exe`, so the
    /// game is found exactly when the layer root is.
    #[test]
    fn scan_finds_the_larp_exe_under_the_layer_root() {
        let dir = TempDir::new("larp");
        write(&dir.path().join("bin").join("larp.exe"), "");

        let config = AppConfig::default().with_root(LayerId::LARP_CITY, dir.path().to_path_buf());

        let hit = scan(&config).unwrap();
        assert_eq!(hit.exe_path, dir.path().join("bin").join("larp.exe"));
        assert_eq!(hit.game_dir, dir.path());
        assert_eq!(hit.source, "layer root");
    }

    /// A miss returns `None` — the onboarding step stays open.
    #[test]
    fn scan_returns_none_when_nothing_is_found() {
        let dir = TempDir::new("miss");
        write(&dir.path().join("vodka.exe"), "");
        write(&dir.path().join("launcher-config.json"), "{}");

        let config = AppConfig::default().with_root(LayerId::VODKA, dir.path().to_path_buf());

        assert!(scan(&config).is_none());
    }

    /// The broader layer scan finds a layer nested one level inside the game
    /// folder — the shipped layout.
    #[test]
    fn scan_layer_root_finds_a_nested_layer() {
        let dir = TempDir::new("layer-scan");
        let game = dir.path().join("game");
        write(&game.join("game_scarlett_master.exe"), "");
        write(&game.join("VODKA").join("vodka.exe"), "");
        write(&game.join("VODKA").join("launcher-config.json"), "{}");

        let found = scan_layer_root(LayerId::VODKA, &game).unwrap();
        assert_eq!(found, game.join("VODKA"));
    }

    /// `startup_scan` writes a found root for an unset layer into the config,
    /// so the find sticks instead of being re-probed.
    #[test]
    fn startup_scan_sets_an_unset_root_near_the_game() {
        let dir = TempDir::new("startup");
        let game = dir.path().join("game");
        write(&game.join("game_scarlett_master.exe"), "");
        write(&game.join("VODKA").join("vodka.exe"), "");
        write(&game.join("VODKA").join("launcher-config.json"), "{}");

        // VODKA's root is set (so the game exe is found via the neighbourhood
        // probe), but larp-more-better's is not — the broader scan must find
        // nothing for it here (no larp layer in the neighbourhood) and leave
        // it unset.
        let mut config = AppConfig::default().with_root(LayerId::VODKA, game.join("VODKA"));

        let hit = startup_scan(&mut config).unwrap();
        assert_eq!(hit.source, "layer folder");
        assert!(config.root_for(LayerId::LARP_MORE_BETTER).is_none());
        assert!(config.root_for(LayerId::LARP_CITY).is_none());
    }

    /// A larp hit is the layer root itself — the broader scan must not run on
    /// it (there's no separate game folder to probe near).
    #[test]
    fn startup_scan_skips_the_broader_scan_for_a_larp_hit() {
        let dir = TempDir::new("larp-startup");
        write(&dir.path().join("bin").join("larp.exe"), "");

        let mut config =
            AppConfig::default().with_root(LayerId::LARP_CITY, dir.path().to_path_buf());

        let hit = startup_scan(&mut config).unwrap();
        assert_eq!(hit.source, "layer root");
        // Nothing was written into the config beyond the root already set.
        assert!(config.root_for(LayerId::VODKA).is_none());
    }
}
