//! Finds the game's layers by itself, so nobody has to browse for a folder.
//!
//! [`LayerId::autodetect_root`] only guesses a few fixed spots. People unzip a
//! layer into Downloads and run it from there, so a background thread looks
//! further, in the order it's likely to be right:
//!
//! 1. the layer that's running, checked every few seconds: starting the game
//!    once is always enough;
//! 2. programs Windows has its own graphics card or Game Mode settings for, which
//!    is any layer it noticed, or whose launcher asked for them, and the one in
//!    VODKA's launcher config;
//! 3. the person's own folders and each drive, a few levels deep and for a
//!    limited time.
//!
//! Only ever reads. A folder that's set and still there is only replaced by the
//! copy of the layer that's being played (see [`follow_copy`]).

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use tauri::{AppHandle, Emitter};

use crate::{
    app::{App, MessageKind},
    app_config::AppConfig,
    commands::SharedApp,
    process_util::is_exe,
    runner::LayerId,
};

/// How often to look at what's running.
const LOOK: Duration = Duration::from_secs(3);
/// How long until the disk is searched again, when there was nothing.
const SEARCH_AGAIN: Duration = Duration::from_secs(120);
/// The longest one search of the disk takes.
const SEARCH_FOR: Duration = Duration::from_secs(15);

/// A layer's install folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub layer: LayerId,
    pub root: PathBuf,
}

/// Whether a layer says which files are in its folder. One from layers.json may
/// not, and would be found in every folder there is.
fn can_tell(layer: LayerId) -> bool {
    let marker = &layer.descriptor().marker;
    !marker.required.is_empty() || !marker.any_of.is_empty()
}

/// The programs in a layer's folder that say it's that layer, its launcher
/// among them.
fn programs(layer: LayerId) -> impl Iterator<Item = &'static str> {
    let layer = layer.descriptor();
    layer
        .marker
        .required
        .iter()
        .chain(layer.marker.any_of)
        .filter_map(|path| path.last().copied())
        .chain(layer.launch.launcher)
        .filter(|name| name.to_ascii_lowercase().ends_with(".exe"))
}

/// Whether this is the game running, and not just a launcher.
fn is_game(exe: &Path) -> bool {
    exe.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            LayerId::all()
                .into_iter()
                .any(|layer| is_exe(name, layer.default_target_exe()))
        })
}

/// The layer whose install folder `dir` is.
pub(crate) fn layer_at(dir: &Path) -> Option<Found> {
    let darner = dir.join(crate::runner::contracts::DARNER_EXE);
    let own = crate::runner::darners_own(&darner);
    let dir = own.parent()?;
    LayerId::all()
        .into_iter()
        .filter(|layer| can_tell(*layer))
        .find(|layer| layer.has_root_marker(dir))
        .map(|layer| Found {
            layer,
            root: dir.to_path_buf(),
        })
}

/// The layer a program belongs to: its folder, or one a little above it. The
/// title's own program is the other way round, for a layer that runs it as it
/// is: that layer is in a folder inside or beside the game's.
fn layer_of(exe: &Path) -> Option<Found> {
    if let Some(found) = exe.ancestors().skip(1).take(3).find_map(layer_at) {
        return Some(found);
    }
    let name = exe.file_name()?.to_str()?;
    LayerId::all()
        .into_iter()
        .filter(|layer| is_exe(name, layer.default_target_exe()) && can_tell(*layer))
        .find_map(|layer| {
            let root = crate::game_scan::scan_layer_root(layer, exe.parent()?)?;
            Some(Found { layer, root })
        })
}

/// Whether a running program could be a layer or its launcher.
fn worth_a_look(name: &str) -> bool {
    LayerId::all().into_iter().any(|layer| {
        is_exe(name, layer.default_target_exe())
            || programs(layer).any(|exe| name.eq_ignore_ascii_case(exe))
    })
}

/// The layer that's running, the game itself before a launcher, and whether the
/// game is: a launcher can stay open without it.
fn running() -> (Option<Found>, bool) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    let mut exes: Vec<&Path> = sys
        .processes()
        .values()
        .filter_map(|process| process.exe())
        .filter(|exe| {
            exe.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(worth_a_look)
        })
        .collect();
    exes.sort_by_key(|exe| (!is_game(exe), *exe));
    let game = exes.first().is_some_and(|exe| is_game(exe));
    (exes.into_iter().find_map(layer_of), game)
}

/// Programs Windows was told about, the last one started first.
#[cfg(windows)]
fn registered() -> Vec<PathBuf> {
    use registry::{subkeys, text, value_names};
    const GAMES: &str = r"System\GameConfigStore\Children";
    const GRAPHICS: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
    let mut games = subkeys(GAMES);
    // larp-more-better's launcher rewrites its own entry with every start, so
    // that one is the copy in use.
    games.sort_by_key(|key| !key.starts_with("LmbLauncher"));
    games
        .iter()
        .filter_map(|key| text(&format!(r"{GAMES}\{key}"), "MatchedExeFullPath"))
        .chain(value_names(GRAPHICS))
        .map(PathBuf::from)
        .filter(|exe| {
            exe.is_absolute()
                && exe
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(worth_a_look)
        })
        .collect()
}
#[cfg(not(windows))]
fn registered() -> Vec<PathBuf> {
    Vec::new()
}

/// The program VODKA's launcher starts, as its config has it.
fn vodkas() -> Option<PathBuf> {
    crate::config_snapshot::read(&crate::runner::vodka_config_path()?)?.larp_exe
}

/// Reading the current user's part of the registry.
#[cfg(windows)]
mod registry {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW,
        RegEnumValueW, RegGetValueW, RegOpenKeyExW,
    };
    use windows::core::{HSTRING, PWSTR};

    /// A path can be long, and a value's name can be a path.
    const LONGEST: usize = 16_384;

    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: opened by `open`, closed once.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }

    fn open(path: &str) -> Option<Key> {
        let mut key = HKEY::default();
        // SAFETY: `key` outlives the call.
        unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                &HSTRING::from(path),
                None,
                KEY_READ,
                &raw mut key,
            )
        }
        .is_ok()
        .then_some(Key(key))
    }

    fn list(path: &str, next: impl Fn(&Key, u32, &mut [u16], &mut u32) -> bool) -> Vec<String> {
        let Some(key) = open(path) else {
            return Vec::new();
        };
        let mut name = vec![0u16; LONGEST];
        let mut out = Vec::new();
        for index in 0..4096 {
            let mut length = LONGEST as u32;
            if !next(&key, index, &mut name, &mut length) {
                break;
            }
            out.push(String::from_utf16_lossy(&name[..length as usize]));
        }
        out
    }

    pub fn subkeys(path: &str) -> Vec<String> {
        list(path, |key, index, name, length| {
            // SAFETY: `name` holds `length` characters.
            unsafe {
                RegEnumKeyExW(
                    key.0,
                    index,
                    Some(PWSTR(name.as_mut_ptr())),
                    length,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .is_ok()
        })
    }

    pub fn value_names(path: &str) -> Vec<String> {
        list(path, |key, index, name, length| {
            // SAFETY: `name` holds `length` characters.
            unsafe {
                RegEnumValueW(
                    key.0,
                    index,
                    Some(PWSTR(name.as_mut_ptr())),
                    length,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .is_ok()
        })
    }

    pub fn text(path: &str, value: &str) -> Option<String> {
        let mut out = vec![0u16; LONGEST];
        let mut bytes = (LONGEST * 2) as u32;
        // SAFETY: `out` holds `bytes` bytes.
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(path),
                &HSTRING::from(value),
                RRF_RT_REG_SZ,
                None,
                Some(out.as_mut_ptr().cast()),
                Some(&raw mut bytes),
            )
        }
        .ok()
        .ok()?;
        let end = out.iter().position(|c| *c == 0).unwrap_or(out.len());
        Some(String::from_utf16_lossy(&out[..end]))
    }
}

/// Where to search, and how many levels down. The person's own folders come
/// first: that's where a download ends up.
fn places() -> Vec<(PathBuf, usize)> {
    let mut out = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for (folder, deep) in [
            ("Downloads", 3),
            ("Desktop", 3),
            (r"OneDrive\Desktop", 3),
            ("Documents", 3),
            (r"OneDrive\Documents", 2),
            ("", 2),
        ] {
            out.push((home.join(folder), deep));
        }
    }
    out.extend(drives().into_iter().map(|drive| (drive, 4)));
    out
}

/// The machine's own drives. Not a network's, or a disc's: those can be slow.
#[cfg(windows)]
fn drives() -> Vec<PathBuf> {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    const FIXED: u32 = 3;
    ('A'..='Z')
        .map(|letter| format!("{letter}:\\"))
        // SAFETY: only reads the string it's given.
        .filter(|root| unsafe { GetDriveTypeW(&windows::core::HSTRING::from(root)) } == FIXED)
        .map(PathBuf::from)
        .collect()
}
#[cfg(not(windows))]
fn drives() -> Vec<PathBuf> {
    Vec::new()
}

/// Folders no layer is in, and that take long to go through.
fn skipped(name: &str) -> bool {
    const SKIP: &[&str] = &[
        "Windows",
        "ProgramData",
        "AppData",
        "Recovery",
        "System Volume Information",
        "WindowsApps",
        "node_modules",
    ];
    name.starts_with(['$', '.']) || SKIP.iter().any(|skip| name.eq_ignore_ascii_case(skip))
}

/// Whether this is only a program that was downloaded, without the game it needs
/// in its folder. It can run from there, but a copy beside the game is the one
/// that's played.
fn is_loose(found: &Found) -> bool {
    found.layer.is_told_the_game()
        && !found
            .root
            .join(crate::runner::contracts::TITLE_EXE)
            .is_file()
}

/// Goes through `places`, the nearest folders first, for `time` at most, or until
/// `wanted` is found (any layer, for `None`).
fn search(places: Vec<(PathBuf, usize)>, time: Duration, wanted: Option<LayerId>) -> Vec<Found> {
    let until = Instant::now() + time;
    let mut out: Vec<Found> = Vec::new();
    // One place after another, so a big drive doesn't hold up Downloads.
    for (place, deep) in places {
        let mut queue = VecDeque::from([(place, deep)]);
        while let Some((dir, deep)) = queue.pop_front() {
            if Instant::now() >= until {
                return best_first(out, wanted);
            }
            if let Some(found) = layer_at(&dir) {
                let loose = is_loose(&found);
                if !out.contains(&found) {
                    out.push(found);
                }
                // A download's folder can have other layers in it.
                if !loose {
                    continue;
                }
            }
            if deep == 0 {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            // Not through links: they can lead round in a circle.
            queue.extend(
                entries
                    .flatten()
                    .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
                    .filter(|entry| !entry.file_name().to_str().is_some_and(skipped))
                    .map(|entry| (entry.path(), deep - 1)),
            );
        }
        // Its own folders had it: no need to go through every drive.
        let is_it =
            |found: &Found| wanted.is_none_or(|layer| found.layer == layer) && !is_loose(found);
        if out.iter().any(is_it) {
            break;
        }
    }
    best_first(out, wanted)
}

/// Of several versions, the newest, and one beside the game before any other. One
/// that isn't only counts for somebody who picked that layer.
fn best_first(mut found: Vec<Found>, wanted: Option<LayerId>) -> Vec<Found> {
    found.retain(|found| wanted == Some(found.layer) || !is_loose(found));
    found.sort_by_key(|found| (is_loose(found), std::cmp::Reverse(age(found))));
    found
}

fn age(found: &Found) -> Option<SystemTime> {
    let marker = &found.layer.descriptor().marker;
    // The program before a settings file, which changes whenever it's played.
    let mut files: Vec<_> = marker.required.iter().chain(marker.any_of).collect();
    files.sort_by_key(|path| !path.last().is_some_and(|name| name.ends_with(".exe")));
    files
        .into_iter()
        .map(|path| found.root.join(path.iter().collect::<PathBuf>()))
        .find_map(|file| std::fs::metadata(file).and_then(|m| m.modified()).ok())
}

/// Whether a layer's folder is unknown, or isn't there anymore: moved, or
/// deleted after an update.
fn missing(config: &AppConfig, layer: LayerId) -> bool {
    config.root_for(layer).is_none_or(|root| !root.is_dir())
}

/// Takes over what was found. Says what's new, if anything is.
fn adopt(app: &mut App, found: &[Found], running: Option<&Found>) -> Option<String> {
    // A run reads the layer it started with all the way through.
    if app.active_run.is_some() || app.input.is_playing() || app.settings_borrowed() {
        return None;
    }
    let mut news = Vec::new();
    for Found { layer, root } in running.into_iter().chain(found) {
        if missing(&app.config, *layer) {
            app.config.set_root(*layer, root.clone());
            news.push(format!("{} in {}", layer.display_name(), root.display()));
        }
    }
    let was = app.config.active_runner();
    if let Some(found) = running {
        app.config.last_layer = Some(found.layer);
    }
    if news.is_empty() && app.config.active_runner() == was {
        return None;
    }
    app.follow_layer();
    Some(if news.is_empty() {
        String::new()
    } else {
        format!("Found {}.", news.join(" and "))
    })
}

/// Two copies of a layer, an old one and the one that's being played: goes with
/// the second, or the plugins end up in a folder the game never looks in. Once
/// for each start, in `followed`, so a folder picked by hand while the game is
/// open stays picked.
fn follow_copy(app: &mut App, exe: &Path, followed: &mut Option<PathBuf>) -> Option<String> {
    if followed.as_deref() == Some(exe)
        || app.active_run.is_some()
        || app.input.is_playing()
        || app.settings_borrowed()
        || app.plugin_install_in_flight
    {
        return None;
    }
    *followed = Some(exe.to_path_buf());
    let Found { layer, root } = layer_of(exe)?;
    // The title's own program only leads to a layer somewhere near it, which
    // needn't be the copy that started it.
    if !exe.starts_with(&root) {
        return None;
    }
    let was = app.config.root_for(layer)?.to_path_buf();
    if same_folder(&was, &root) {
        // The right folder, but maybe still with the plugins of the last one.
        if !crate::plugin_install::leave_other_copies(app) {
            return None;
        }
    } else {
        app.config.set_root(layer, root.clone());
        app.follow_layer();
    }
    let ready = app.config.vicehook_plugin_dir.is_some();
    let news = format!(
        "You're playing {} from {}, so VIceBench uses that copy now.",
        layer.display_name(),
        root.display()
    );
    Some(if ready {
        news
    } else {
        format!(
            "{news} {}",
            crate::plugin_install::needs_plugin("It", crate::plugin_install::VICEBENCH_PLUGIN)
        )
    })
}

/// Remembers how a layer that's told where the game is was started, so a run can
/// start it the same way. Returns whether that's news.
fn remember_start(app: &mut App, layer: LayerId, args: Vec<String>) -> bool {
    let id = layer.descriptor().id;
    if app.config.started_with.get(id) == Some(&args) {
        return false;
    }
    app.config.started_with.insert(id.to_string(), args);
    app.refresh_game_scan();
    true
}

/// Goes with the plugins the game has loaded. `None` when it's to be asked again.
fn connect(app: &mut App, loaded: &[PathBuf]) -> Option<Option<String>> {
    if loaded.is_empty()
        || app.active_run.is_some()
        || app.input.is_playing()
        || app.plugin_install_in_flight
    {
        return None;
    }
    let changed = crate::plugin_install::talk_to_loaded(app, loaded)?;
    Some(changed.then(|| "Connected to VIceBench's plugin in the game.".to_string()))
}

pub(crate) fn same_folder(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Looks for layers for as long as VIceBench is open, and finishes an install
/// that's waiting for the game to close.
pub fn spawn(handle: AppHandle, app: SharedApp) {
    let look = move || {
        let mut searched: Option<Instant> = None;
        // The layer that was picked then: another one is searched for at once.
        let mut picked: Option<LayerId> = None;
        let mut followed: Option<PathBuf> = None;
        // The game whose loaded plugins VIceBench talks to already.
        let mut met: Option<u32> = None;
        // The game whose arguments were read.
        let mut read: Option<u32> = None;
        loop {
            let (config, playing, pid, waiting, measuring) = {
                let guard = crate::commands::lock_app(&app);
                (
                    guard.config.clone(),
                    guard.monitor.exe_path(),
                    guard.monitor.pid(),
                    guard.setup_waiting,
                    guard.active_run.is_some(),
                )
            };
            // Attached already: that's the program, without going through them all.
            let (current, game_open) = match &playing {
                Some(exe) => (layer_of(exe), true),
                None => running(),
            };
            if config.runner != picked {
                picked = config.runner;
                searched = None;
            }
            let lost = config
                .active_runner()
                .is_none_or(|layer| missing(&config, layer));
            let mut found = Vec::new();
            if searched.is_none() || lost {
                found = vodkas()
                    .into_iter()
                    .chain(registered())
                    .filter_map(|exe| layer_of(&exe))
                    .collect();
            }
            let known = |layer: LayerId| {
                !missing(&config, layer) || found.iter().any(|f: &Found| f.layer == layer)
            };
            let still_lost = match config.runner {
                Some(picked) => !known(picked),
                None => !LayerId::all().into_iter().any(known),
            };
            if current.is_none()
                && still_lost
                && searched.is_none_or(|at| at.elapsed() >= SEARCH_AGAIN)
            {
                found.extend(search(places(), SEARCH_FOR, config.runner));
                searched = Some(Instant::now());
            } else if searched.is_none() && !still_lost {
                searched = Some(Instant::now());
            }

            // ViceHook made new copies of the plugins, with the game still open.
            if met.is_some()
                && crate::plugin_install::copy_is_gone(&crate::commands::lock_app(&app))
            {
                met = None;
            }
            // The game loads its plugins a while after it starts, so this asks
            // until they're there. Not while it's being measured: `connect` has to
            // wait for the end of that, too.
            let loaded = match pid {
                Some(pid) if met != Some(pid) && !measuring => {
                    crate::process_util::loaded_files(pid)
                }
                _ => Vec::new(),
            };
            let started = match (&current, pid) {
                (Some(found), Some(pid)) if read != Some(pid) => {
                    read = Some(pid);
                    let layer = found.layer;
                    layer
                        .is_told_the_game()
                        .then(|| crate::process_util::started_with(pid))
                        .flatten()
                        .and_then(|(args, cwd)| {
                            crate::launch::worth_remembering(layer, args, cwd.as_deref())
                        })
                        .map(|args| (layer, args))
                }
                _ => None,
            };
            let mut just_met = false;
            let news = {
                let mut guard = crate::commands::lock_app(&app);
                let moved = match &playing {
                    Some(exe) => follow_copy(&mut guard, exe, &mut followed),
                    None => {
                        followed = None;
                        None
                    }
                };
                // Both can have something to save; the move has more to say.
                let news = adopt(&mut guard, &found, current.as_ref());
                let connected = connect(&mut guard, &loaded);
                if connected.is_some() {
                    met = pid;
                    just_met = true;
                }
                let left = !game_open
                    && guard.active_run.is_none()
                    && crate::plugin_install::leave_vicehooks_copy(&mut guard);
                let learned = started
                    .is_some_and(|(layer, args)| remember_start(&mut guard, layer, args))
                    .then(String::new);
                moved
                    .or(news)
                    .or(connected.flatten())
                    .or(learned)
                    .or(left.then(String::new))
            };
            if let Some(news) = news {
                // Off the lock, like every other write.
                let saved = crate::commands::save_config(&app);
                let mut guard = crate::commands::lock_app(&app);
                match saved {
                    Err(e) => guard.notify(format!("{news} {e}"), MessageKind::Warn),
                    Ok(()) if !news.is_empty() => guard.notify(news, MessageKind::Info),
                    Ok(()) => {}
                }
                drop(guard);
                let _ = handle.emit("app-state-changed", ());
            }

            // It may be an old one, in a folder that's never been updated.
            if just_met {
                crate::plugin_install::warn_if_outdated(&app);
                let _ = handle.emit("app-state-changed", ());
            }

            // Files can come and go without VIceBench.
            if crate::plugin_need::refresh(&app) {
                let _ = handle.emit("app-state-changed", ());
            }

            if waiting && !game_open {
                if let Err(e) = crate::commands::install_everything(&app) {
                    crate::commands::lock_app(&app).notify(e, MessageKind::Error);
                }
                let _ = handle.emit("app-state-changed", ());
            }
            std::thread::sleep(LOOK);
        }
    };
    if let Err(e) = std::thread::Builder::new()
        .name("vicebench-layer-finder".into())
        .spawn(look)
    {
        crate::error_log::record(
            crate::error_log::LogLevel::Error,
            "layer_finder",
            format!("the thread that looks for the game failed to start ({e})"),
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::runner::contracts;

    fn file(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }

    /// larp-more-better the way its zip unpacks.
    fn larp(root: &Path) {
        file(&root.join("bin").join("larp.exe"));
        file(&root.join("bin").join("larp-znver5.exe"));
        file(&root.join("larp-launcher.exe"));
        file(&root.join("lmb.toml"));
    }

    #[test]
    fn finds_a_zip_unpacked_in_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir
            .path()
            .join("Downloads")
            .join("LarpMoreBetter-0.8.1")
            .join("LarpMoreBetter-0.8.1");
        larp(&root);
        let found = search(
            vec![(dir.path().join("Downloads"), 3)],
            Duration::from_secs(30),
            None,
        );
        assert_eq!(
            found,
            [Found {
                layer: LayerId::LARP_MORE_BETTER,
                root
            }]
        );
    }

    /// The download that was left in Downloads isn't the Darner that's played, and
    /// doesn't hide the layers in the folders beside it.
    #[test]
    fn a_program_beside_the_game_comes_before_a_download() {
        let dir = tempfile::tempdir().unwrap();
        let downloads = dir.path().join("Downloads");
        file(&downloads.join("darner.exe"));
        larp(&downloads.join("larp"));
        let game = dir.path().join("drive").join("Game");
        let places = || vec![(downloads.clone(), 3), (dir.path().join("drive"), 3)];
        let look = |wanted| search(places(), Duration::from_secs(30), wanted);
        let roots = |found: Vec<Found>, layer| -> Vec<PathBuf> {
            let of_it = found.into_iter().filter(|found| found.layer == layer);
            of_it.map(|found| found.root).collect()
        };
        // Better than nothing, for somebody who picked it.
        assert_eq!(
            roots(look(Some(LayerId::DARNER)), LayerId::DARNER),
            std::slice::from_ref(&downloads)
        );
        file(&game.join("darner.exe"));
        file(&game.join(crate::runner::contracts::TITLE_EXE));
        assert_eq!(
            roots(look(Some(LayerId::DARNER)), LayerId::DARNER),
            [game.clone(), downloads.clone()]
        );
        let any = look(None);
        assert_eq!(
            roots(any.clone(), LayerId::LARP_MORE_BETTER),
            [downloads.join("larp")]
        );
        assert!(roots(any, LayerId::DARNER).is_empty());
    }

    #[test]
    fn doesnt_go_deeper_or_longer_than_it_should() {
        let dir = tempfile::tempdir().unwrap();
        larp(&dir.path().join("a").join("b").join("c"));
        larp(&dir.path().join("node_modules").join("x"));
        let place = |deep| vec![(dir.path().to_path_buf(), deep)];
        assert!(search(place(2), Duration::from_secs(30), None).is_empty());
        assert_eq!(search(place(3), Duration::from_secs(30), None).len(), 1);
        assert!(search(place(3), Duration::ZERO, None).is_empty());
    }

    #[test]
    fn a_program_leads_to_its_layer() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("larp");
        larp(&root);
        for exe in ["bin/larp-znver5.exe", "larp-launcher.exe"] {
            let found = layer_of(&root.join(exe)).unwrap();
            assert_eq!(
                (found.layer, found.root),
                (LayerId::LARP_MORE_BETTER, root.clone())
            );
        }
        assert_eq!(layer_of(&dir.path().join("other").join("larp.exe")), None);
        assert!(worth_a_look("LARP-znver5.exe") && worth_a_look("larp-launcher.exe"));
        assert!(!worth_a_look("explorer.exe"));
    }

    #[test]
    fn the_title_leads_to_vodka_inside_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let vodka = dir.path().join("VODKA");
        file(&vodka.join("vodka.exe"));
        file(&vodka.join("launcher-config.json"));
        let found = layer_of(&dir.path().join(contracts::TITLE_EXE)).unwrap();
        assert_eq!((found.layer, found.root), (LayerId::VODKA, vodka));
    }

    #[test]
    fn whats_found_is_used_right_away() {
        let dir = tempfile::tempdir().unwrap();
        larp(dir.path());
        let mut app = crate::app::epoch_app();
        app.config.layer_roots.clear();
        let found = layer_at(dir.path()).unwrap();
        let news = adopt(&mut app, std::slice::from_ref(&found), Some(&found)).unwrap();
        assert!(news.starts_with("Found larp-more-better in "));
        assert_eq!(app.config.active_runner(), Some(LayerId::LARP_MORE_BETTER));
        // The program to watch follows the layer: VODKA's was the default.
        assert_eq!(app.config.target_exe, "larp.exe");
        assert_eq!(app.settings_path, Some(dir.path().join("lmb.toml")));
        assert_eq!(
            adopt(&mut app, std::slice::from_ref(&found), Some(&found)),
            None
        );
    }

    #[test]
    fn a_folder_thats_set_stays_unless_its_gone() {
        let (mine, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        larp(other.path());
        let found = layer_at(other.path()).unwrap();
        let mut app = crate::app::epoch_app();
        app.config
            .set_root(LayerId::LARP_MORE_BETTER, mine.path().to_path_buf());
        adopt(&mut app, std::slice::from_ref(&found), None);
        assert_eq!(
            app.config.root_for(LayerId::LARP_MORE_BETTER),
            Some(mine.path())
        );
        app.config
            .set_root(LayerId::LARP_MORE_BETTER, mine.path().join("gone"));
        adopt(&mut app, std::slice::from_ref(&found), None);
        assert_eq!(
            app.config.root_for(LayerId::LARP_MORE_BETTER),
            Some(other.path())
        );
    }

    /// An old copy in one folder, and a new one in Downloads that's being played.
    #[test]
    fn the_copy_thats_played_is_the_one_thats_used() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        larp(&old);
        larp(&new);
        let exe = new.join("bin").join("larp-znver5.exe");
        let mods = |root: &Path| root.join("bin").join("mods");
        let layer = LayerId::LARP_MORE_BETTER;
        let mut app = crate::app::epoch_app();
        app.config.runner = Some(layer);
        app.config.set_root(layer, old.clone());
        app.config.vicehook_plugin_dir = Some(mods(&old));

        // Without the plugin in it, that's what is missing.
        let mut followed = None;
        let news = follow_copy(&mut app, &exe, &mut followed).unwrap();
        assert!(
            news.contains("needs the VIceBench plugin. Install it in"),
            "{news}"
        );
        assert_eq!(app.config.root_for(layer), Some(new.as_path()));
        assert_eq!(app.config.vicehook_plugin_dir, None);
        assert_eq!(app.settings_path, Some(new.join("lmb.toml")));
        assert_eq!(
            crate::plugin_install::native_mods_dir(&app).unwrap().0,
            mods(&new)
        );

        // A folder picked while it's open stays.
        app.config.set_root(layer, old.clone());
        assert_eq!(follow_copy(&mut app, &exe, &mut followed), None);
        assert_eq!(app.config.root_for(layer), Some(old.as_path()));

        // With the plugin there already, it's used right away. One set by hand
        // somewhere else is left alone.
        file(&mods(&new).join("ViceBenchNatives.asi"));
        app.config.vicehook_plugin_dir = Some(mods(&old));
        let news = follow_copy(&mut app, &exe, &mut None).unwrap();
        assert!(!news.contains("Install"), "{news}");
        assert_eq!(app.config.vicehook_plugin_dir, Some(mods(&new)));
        app.config.set_root(layer, old);
        app.config.vicehook_plugin_dir = Some(dir.path().join("mine"));
        follow_copy(&mut app, &exe, &mut None).unwrap();
        assert_eq!(
            app.config.vicehook_plugin_dir,
            Some(dir.path().join("mine"))
        );
        // The folder was right already, but not the plugins'.
        app.config.vicehook_plugin_dir = Some(mods(&dir.path().join("old")));
        follow_copy(&mut app, &exe, &mut None).unwrap();
        assert_eq!(app.config.vicehook_plugin_dir, Some(mods(&new)));
        // And the one in use isn't news.
        assert_eq!(follow_copy(&mut app, &exe, &mut None), None);
    }

    #[test]
    fn talks_to_the_plugins_the_game_has_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        let natives = mods.join("ViceBenchNatives.asi");
        file(&natives);
        let mut app = crate::app::epoch_app();
        app.config.vicehook_plugin_dir = Some(dir.path().to_path_buf());
        // Not loaded yet: ask again later.
        assert_eq!(connect(&mut app, &[dir.path().join("larp.exe")]), None);
        assert_eq!(app.config.vicehook_plugin_dir.as_deref(), Some(dir.path()));
        let loaded = [natives, mods.join("vicebenchcontrol.ASI")];
        assert!(connect(&mut app, &loaded).unwrap().is_some());
        assert_eq!(app.config.vicehook_plugin_dir, Some(mods.clone()));
        assert!(
            app.config
                .kerosene_addon_dir
                .clone()
                .unwrap()
                .starts_with(&mods)
        );
        assert_eq!(connect(&mut app, &loaded), Some(None));
    }

    /// Each integrated layer as it unpacks, and everything that follows from
    /// finding it.
    #[test]
    fn the_integrated_layers_are_ready_once_found() {
        let home = tempfile::tempdir().unwrap();
        crate::runner::set_localappdata_for_test(home.path());
        let dir = tempfile::tempdir().unwrap();
        let (vodka, lmb, city) = (
            dir.path().join("vodka-win64"),
            dir.path().join("LarpMoreBetter-0.8.1"),
            dir.path().join("LarpCity"),
        );
        file(&vodka.join("vodka.exe"));
        file(&vodka.join("vodka-launcher.exe"));
        let config = home
            .path()
            .join("app.skuza.vodka")
            .join("launcher-config.json");
        file(&config);
        let data = dir.path().join("vodka-data");
        std::fs::write(
            &config,
            serde_json::json!({ "paths": {
                "larpExe": vodka.join("vodka.exe"), "dataDir": data,
            } })
            .to_string(),
        )
        .unwrap();
        larp(&lmb);
        file(&city.join("bin").join("larp.exe"));
        file(&city.join("bin").join("launch.ps1"));

        assert_eq!(vodkas(), Some(vodka.join("vodka.exe")));
        for (layer, program, watched, ini, mods, starts) in [
            (
                LayerId::VODKA,
                vodka.join("vodka.exe"),
                "vodka-continued.exe",
                data.join("7952987A").join("settings.ini"),
                vodka.join("mods"),
                vodka.join("vodka-launcher.exe"),
            ),
            (
                LayerId::LARP_MORE_BETTER,
                lmb.join("bin").join("larp-znver5.exe"),
                "larp.exe",
                lmb.join("lmb.toml"),
                lmb.join("bin").join("mods"),
                lmb.join("larp-launcher.exe"),
            ),
            (
                LayerId::LARP_CITY,
                city.join("bin").join("larp.exe"),
                "larp.exe",
                city.join("data").join("7952987A").join("settings.ini"),
                city.join("bin").join("mods"),
                PathBuf::from("powershell.exe"),
            ),
        ] {
            let name = layer.display_name();
            let found = layer_of(&program).unwrap();
            assert_eq!(found.layer, layer, "{name}");
            let mut app = crate::app::epoch_app();
            app.config.layer_roots.clear();
            adopt(&mut app, &[], Some(&found)).unwrap();
            assert_eq!(app.config.active_runner(), Some(layer), "{name}");
            assert_eq!(app.config.target_exe, watched, "{name}");
            assert!(is_exe(
                program.file_name().unwrap().to_str().unwrap(),
                watched
            ));
            assert_eq!(app.settings_path, Some(ini), "{name}");
            assert_eq!(
                crate::plugin_install::native_mods_dir(&app).unwrap().0,
                mods,
                "{name}"
            );
            let command = crate::launch::launch_command(layer, &found.root, None, None).unwrap();
            assert_eq!(command.program, starts, "{name}");
        }
    }

    /// VODKA Continued over a VODKA folder is still one layer, and Darner's start
    /// is remembered once.
    #[test]
    fn the_new_names_and_darners_start_are_taken_over() {
        let dir = tempfile::tempdir().unwrap();
        let vodka = dir.path().join("VODKA");
        file(&vodka.join("vodka.exe"));
        file(&vodka.join("vodka-continued.exe"));
        let found = layer_of(&vodka.join("vodka-continued.exe")).unwrap();
        assert_eq!((found.layer, found.root), (LayerId::VODKA, vodka));

        let darner = dir.path().join("Darner");
        file(&darner.join("darner.exe"));
        let found = layer_of(&darner.join("darner.exe")).unwrap();
        assert_eq!(found.layer, LayerId::DARNER);
        // The second one it runs the game in is no folder of its own.
        file(&darner.join("native").join("darner.exe"));
        let running = layer_of(&darner.join("native").join("darner.exe"));
        assert_eq!(running.as_ref(), Some(&found));
        assert_eq!(layer_at(&darner.join("native")).as_ref(), Some(&found));
        let mut app = crate::app::epoch_app();
        app.config.layer_roots.clear();
        adopt(&mut app, &[], Some(&found)).unwrap();
        assert_eq!(app.config.target_exe, "darner.exe");
        let args = vec!["run".to_string(), "game.exe".to_string()];
        assert!(remember_start(&mut app, LayerId::DARNER, args.clone()));
        assert!(!remember_start(&mut app, LayerId::DARNER, args));
    }

    #[test]
    fn an_additional_layer_waits_to_be_picked() {
        crate::runtime_registry::inject_standard_test_layers();
        let extra = LayerId::all()
            .into_iter()
            .find(|layer| !layer.is_integrated())
            .unwrap();
        let (city, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut app = crate::app::epoch_app();
        app.config.layer_roots.clear();
        app.config.set_root(extra, other.path().to_path_buf());
        app.config.last_layer = Some(extra);
        assert_eq!(app.config.active_runner(), Some(extra));
        app.config
            .set_root(LayerId::LARP_CITY, city.path().to_path_buf());
        assert_eq!(app.config.active_runner(), Some(LayerId::LARP_CITY));
        app.config.runner = Some(extra);
        assert_eq!(app.config.active_runner(), Some(extra));
    }

    #[test]
    fn auto_detect_goes_with_the_layer_that_runs() {
        let (larp_dir, vodka) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        larp(larp_dir.path());
        let found = layer_at(larp_dir.path()).unwrap();
        let mut app = crate::app::epoch_app();
        app.config
            .set_root(LayerId::VODKA, vodka.path().to_path_buf());
        app.config
            .set_root(LayerId::LARP_MORE_BETTER, larp_dir.path().to_path_buf());
        assert_eq!(app.config.active_runner(), Some(LayerId::VODKA));
        assert_eq!(adopt(&mut app, &[], Some(&found)).as_deref(), Some(""));
        assert_eq!(app.config.active_runner(), Some(LayerId::LARP_MORE_BETTER));
        // A pick by hand still wins.
        app.config.runner = Some(LayerId::VODKA);
        assert_eq!(adopt(&mut app, &[], Some(&found)), None);
        assert_eq!(app.config.active_runner(), Some(LayerId::VODKA));
    }
}
