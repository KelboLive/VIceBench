//! "Check my setup": goes through everything a benchmark needs, from the layer's
//! folder to the frames arriving, and says in plain words what's wrong and what
//! fixes it.
//!
//! Each link is really tried where that's possible: a file is written where
//! results go, PresentMon runs for a second, and the plugin in the game is asked
//! something. What needs the game is left open until it runs.
//!
//! [`look`] finds out, and [`judge`] turns that into rows, so what's said about
//! a situation can be tested without being in it.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::{
    commands::{SharedApp, lock_app},
    contract_check,
    frame_access::{self, FrameAccess},
    plugin_install::{self, CONTROL_ASSET, NATIVES_ASSET},
    plugin_need::PluginTrouble,
    presentmon::{self, Trial},
    vicehook_plugin::{self, Answers},
};

/// Less than this, and a long session of benchmarks can fill the disk.
const LOW_DISK_MB: u64 = 1024;
const NVIDIA: u32 = 0x10de;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum CheckId {
    Layer,
    Settings,
    Saving,
    Plugins,
    FrameTimes,
    Graphics,
    Game,
    InGame,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum CheckState {
    Good,
    /// It works, but not all of it.
    Warn,
    Bad,
    /// Can't be told yet.
    Waiting,
}

/// What a click can do about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum CheckFix {
    PickLayer,
    SetFolder,
    InstallPlugins,
    InstallPresentMon,
    AllowFrameTimes,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct CheckRow {
    pub id: CheckId,
    pub state: CheckState,
    pub says: String,
    pub fix: Option<CheckFix>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SetupCheck {
    pub rows: Vec<CheckRow>,
}

/// The layer's settings file.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Settings {
    Unknown,
    NotYet,
    Fine,
    ReadOnly(PathBuf),
    Refused(PathBuf, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Timing {
    /// From the window's title, because that's what was picked.
    TitleOnly,
    NotInstalled,
    Tried(FrameAccess, Trial),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Game {
    as_administrator: bool,
    /// What it has loaded of VIceBench's plugins, when Windows says.
    loaded: Option<(bool, bool)>,
    answers: Answers,
    /// See [`crate::metrics::Monitor::presentmon_has_frames`].
    frames: Option<bool>,
    presentmon_gave_up: bool,
}

/// What was found out.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Facts {
    layer: Option<String>,
    folder: Option<String>,
    /// Whether it's the native build of that layer.
    native: bool,
    missing: Vec<String>,
    settings: Settings,
    data: PathBuf,
    /// The folders that can't be saved in, and why.
    unsaved: Vec<(PathBuf, String)>,
    free_mb: Option<u64>,
    /// Where the layer loads plugins from.
    mods: Option<PathBuf>,
    has_plugins: bool,
    trouble: Option<PluginTrouble>,
    timing: Timing,
    card: String,
    card_vendor: Option<u32>,
    card_read: bool,
    we_are_administrator: bool,
    game: Option<Game>,
}

/// Checks everything. Takes a few seconds, off the lock.
pub fn check(app: &SharedApp) -> Result<SetupCheck, String> {
    Ok(SetupCheck {
        rows: judge(&look(app)?),
    })
}

fn look(app: &SharedApp) -> Result<Facts, String> {
    crate::plugin_need::refresh(app);
    let (config, card, card_read, mods, trouble, running) = {
        let app = lock_app(app);
        if app.active_run.is_some() || app.input.is_playing() || app.plugin_install_in_flight {
            return Err("VIceBench is busy. Check again when it's done.".to_string());
        }
        let monitor = &app.monitor;
        (
            app.config.clone(),
            app.hardware.gpu_name.clone(),
            monitor.reads_graphics_card(),
            plugin_install::native_mods_dir(&app).map(|(dir, _)| dir),
            app.plugin_need.as_ref().map(|need| need.trouble),
            monitor.pid().map(|pid| {
                (
                    pid,
                    monitor.presentmon_has_frames(),
                    monitor.presentmon_gave_up(),
                )
            }),
        )
    };
    let files = contract_check::check(&config);
    let settings = config
        .resolve_settings_ini_path()
        .map_or(Settings::Unknown, |file| settings_at(&file));
    let data = crate::data_home::dir().to_path_buf();
    let mut unsaved: Vec<(PathBuf, String)> = Vec::new();
    for dir in [
        data.clone(),
        config.output_dir_abs(),
        config.scenes_dir_abs(),
    ] {
        let saved = std::fs::create_dir_all(&dir).and_then(|()| crate::data_home::try_write(&dir));
        if let Err(e) = saved
            && !unsaved.iter().any(|(other, _)| *other == dir)
        {
            unsaved.push((dir, e.to_string()));
        }
    }
    let game = running.map(|(pid, frames, presentmon_gave_up)| {
        let files = crate::process_util::loaded_files(pid);
        let has = |name: &str| {
            files.iter().any(|file| {
                file.file_name()
                    .is_some_and(|file| file.eq_ignore_ascii_case(name))
            })
        };
        // The folder may have just been found out by the layer finder.
        let talks_in = lock_app(app).config.vicehook_plugin_dir.clone();
        Game {
            as_administrator: frame_access::runs_as_administrator(pid).unwrap_or(false),
            loaded: (!files.is_empty()).then(|| (has(NATIVES_ASSET), has(CONTROL_ASSET))),
            answers: talks_in
                .or_else(|| mods.clone())
                .map_or(Answers::No, |dir| vicehook_plugin::answers(&dir)),
            frames,
            presentmon_gave_up,
        }
    });
    Ok(Facts {
        layer: files.layer.map(|layer| layer.display_name().to_string()),
        missing: files.missing,
        folder: files.root,
        native: files.native,
        settings,
        free_mb: free_mb(&data),
        data,
        unsaved,
        has_plugins: mods.as_deref().is_some_and(plugin_install::has_plugins),
        mods,
        trouble,
        timing: timing(&config),
        card,
        card_vendor: crate::dxgi_vram::list_adapters().ok().and_then(|cards| {
            cards
                .iter()
                .find(|card| card.index == config.vram_adapter_index)
                .map(|card| card.vendor_id)
        }),
        card_read,
        we_are_administrator: frame_access::is_administrator(),
        game,
    })
}

fn settings_at(file: &Path) -> Settings {
    match std::fs::metadata(file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Settings::NotYet,
        Ok(about) if about.permissions().readonly() => Settings::ReadOnly(file.to_path_buf()),
        // Opened for writing, and left as it is.
        _ => match std::fs::OpenOptions::new().write(true).open(file) {
            Ok(_) => Settings::Fine,
            Err(e) => Settings::Refused(file.to_path_buf(), e.to_string()),
        },
    }
}

fn timing(config: &crate::app_config::AppConfig) -> Timing {
    if config.window_title_only {
        return Timing::TitleOnly;
    }
    let status = crate::presentmon_install::status(config.presentmon_exe.as_deref());
    match status.exe_path.filter(|_| status.installed) {
        None => Timing::NotInstalled,
        Some(exe) => Timing::Tried(frame_access::access(), presentmon::try_out(Path::new(&exe))),
    }
}

fn free_mb(dir: &Path) -> Option<u64> {
    let mut free = 0u64;
    // SAFETY: a live string and out-parameter.
    unsafe {
        windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            &windows::core::HSTRING::from(dir.as_os_str()),
            Some(&raw mut free),
            None,
            None,
        )
    }
    .ok()?;
    Some(free / (1024 * 1024))
}

fn judge(facts: &Facts) -> Vec<CheckRow> {
    use CheckState::{Bad, Good, Waiting, Warn};
    let layer = facts.layer.as_deref().unwrap_or("your layer");
    let row = |id, (state, says, fix): (CheckState, String, Option<CheckFix>)| CheckRow {
        id,
        state,
        says,
        fix,
    };
    vec![
        row(CheckId::Layer, layer_row(facts)),
        row(
            CheckId::Settings,
            match &facts.settings {
                Settings::Fine => (Good, "VIceBench can read and change them.".to_string(), None),
                Settings::NotYet => (
                    Waiting,
                    format!("Start the game once with {layer}, and it makes the file they're in."),
                    None,
                ),
                Settings::Unknown => (
                    if facts.layer.is_some() { Warn } else { Waiting },
                    format!("VIceBench doesn't know where {layer} keeps them."),
                    facts.layer.is_some().then_some(CheckFix::SetFolder),
                ),
                Settings::ReadOnly(file) => (
                    Bad,
                    format!("{} is set to read-only, so nothing can be changed. Turn that off in its properties.", file.display()),
                    None,
                ),
                Settings::Refused(file, why) => (
                    Bad,
                    format!("Windows doesn't let VIceBench change {}: {why}", file.display()),
                    None,
                ),
            },
        ),
        row(CheckId::Plugins, plugins_row(facts, layer)),
        row(
            CheckId::Saving,
            match (facts.unsaved.first(), facts.free_mb) {
                (Some((dir, why)), _) => (
                    Bad,
                    format!("Nothing can be saved in {}: {why} An antivirus can be the reason. Allow VIceBench there, or pick another folder.", dir.display()),
                    Some(CheckFix::SetFolder),
                ),
                (None, Some(free)) if free < LOW_DISK_MB => (
                    Warn,
                    format!("Only {free} MB are free where VIceBench saves. Make some room before a long run."),
                    None,
                ),
                _ => (
                    Good,
                    format!("Everything is kept in {}", facts.data.display()),
                    None,
                ),
            },
        ),
        row(CheckId::FrameTimes, frame_times_row(facts)),
        row(CheckId::Graphics, graphics_row(facts)),
        row(
            CheckId::Game,
            match &facts.game {
                None => (
                    Waiting,
                    "Not running. Start it and get into play, then check again for the rest.".to_string(),
                    None,
                ),
                Some(game) if game.as_administrator && !facts.we_are_administrator => (
                    Bad,
                    "It runs as administrator and VIceBench doesn't, so Windows keeps VIceBench's keys from reaching it. Start both the same way.".to_string(),
                    None,
                ),
                Some(_) => (Good, "Running.".to_string(), None),
            },
        ),
        row(CheckId::InGame, in_game_row(facts, layer)),
    ]
}

type Said = (CheckState, String, Option<CheckFix>);

fn layer_row(facts: &Facts) -> Said {
    use CheckState::{Bad, Good};
    match (&facts.layer, &facts.folder) {
        (None, _) => (
            Bad,
            "No layer picked, and none found. Pick the one you play with.".to_string(),
            Some(CheckFix::PickLayer),
        ),
        (Some(layer), None) => (
            Bad,
            format!("VIceBench doesn't know where {layer} is. Set its folder."),
            Some(CheckFix::SetFolder),
        ),
        (Some(layer), Some(folder)) if !facts.missing.is_empty() => (
            Bad,
            format!(
                "{layer} isn't complete in {folder}. Not there: {}. Set another folder, or install {layer} again.",
                facts.missing.join(", ")
            ),
            Some(CheckFix::SetFolder),
        ),
        (Some(layer), Some(folder)) if facts.native => (
            Good,
            format!("{layer}, the native build, in {folder}"),
            None,
        ),
        (Some(layer), Some(folder)) => (Good, format!("{layer}, in {folder}"), None),
    }
}

fn plugins_row(facts: &Facts, layer: &str) -> Said {
    use CheckState::{Bad, Good, Waiting, Warn};
    let install = Some(CheckFix::InstallPlugins);
    if facts.layer.is_none() {
        return (Waiting, "Needs a layer first.".to_string(), None);
    }
    match (facts.trouble, facts.has_plugins, &facts.mods) {
        (_, _, None) => (
            Warn,
            "VIceBench doesn't know where the game is. Start it once, and it's remembered."
                .to_string(),
            None,
        ),
        (Some(PluginTrouble::Twice), ..) => (
            Bad,
            format!("{layer} has two sets of them, and they get in each other's way."),
            install,
        ),
        (Some(PluginTrouble::CannotLoad), ..) => (
            Bad,
            format!(
                "They're there, but part of Kerosene is missing, so {layer} can't load them all."
            ),
            install,
        ),
        (Some(PluginTrouble::Outdated), ..) => (
            Bad,
            "They're from another version of VIceBench.".to_string(),
            install,
        ),
        (Some(PluginTrouble::NotLoaded), ..) => (
            Warn,
            "Installed, but the game was open already and still runs without the new ones. Restart it."
                .to_string(),
            None,
        ),
        (Some(PluginTrouble::Missing), ..) | (None, false, _) => (
            Warn,
            "Not installed. Benchmarks work, but scenes need them.".to_string(),
            install,
        ),
        (None, true, Some(_)) => (Good, "Installed and up to date.".to_string(), None),
    }
}

fn frame_times_row(facts: &Facts) -> Said {
    use CheckState::{Bad, Good, Warn};
    const FOR_NOW: &str = "Until then they come from the game's window title, which is less exact.";
    let refused = (
        Bad,
        format!(
            "Windows doesn't let this account record every frame yet. Allow it, and sign out of Windows and in again. {FOR_NOW}"
        ),
        Some(CheckFix::AllowFrameTimes),
    );
    match &facts.timing {
        Timing::TitleOnly => (
            Good,
            "From the game's window title, as you set it. PresentMon is more exact.".to_string(),
            None,
        ),
        Timing::NotInstalled => (
            Warn,
            format!("PresentMon isn't installed. {FOR_NOW}"),
            Some(CheckFix::InstallPresentMon),
        ),
        Timing::Tried(FrameAccess::AfterSigningIn, Trial::Refused) => (
            Warn,
            format!("Allowed. Sign out of Windows and in again, and it counts. {FOR_NOW}"),
            None,
        ),
        Timing::Tried(FrameAccess::Refused, Trial::Refused) => refused,
        // It's allowed, and refused all the same.
        Timing::Tried(FrameAccess::Allowed, Trial::Refused) => (
            Bad,
            format!("Windows doesn't let PresentMon record frames, although this account may. Restart the PC, and check again. {FOR_NOW}"),
            None,
        ),
        Timing::Tried(_, Trial::Failed(why)) => (
            Warn,
            format!("PresentMon doesn't work: {}. Install it again. {FOR_NOW}", why.trim_end_matches('.')),
            Some(CheckFix::InstallPresentMon),
        ),
        Timing::Tried(_, Trial::Works) => match &facts.game {
            Some(game) if game.presentmon_gave_up => (
                Warn,
                "PresentMon works, but got none of this game's frames. Restart the game, and check again.".to_string(),
                None,
            ),
            Some(Game { frames: Some(true), .. }) => {
                (Good, "Every frame of the game arrives.".to_string(), None)
            }
            _ => (Good, "PresentMon works, and Windows lets it.".to_string(), None),
        },
    }
}

fn graphics_row(facts: &Facts) -> Said {
    use CheckState::{Good, Warn};
    let card = &facts.card;
    match facts.card_vendor {
        None => (
            Warn,
            "Windows doesn't show the graphics card, so its memory isn't measured.".to_string(),
            None,
        ),
        _ if facts.card_read => (Good, format!("{card}, with everything it reports."), None),
        Some(NVIDIA) => (
            Warn,
            format!(
                "{card}. Its driver doesn't report load, power and temperature. Updating the driver usually fixes that."
            ),
            None,
        ),
        Some(_) => (
            Good,
            format!(
                "{card}. Its memory is measured. Load, power and temperature are only read from NVIDIA cards."
            ),
            None,
        ),
    }
}

fn in_game_row(facts: &Facts, layer: &str) -> Said {
    use CheckState::{Bad, Good, Waiting, Warn};
    let Some(game) = &facts.game else {
        return (Waiting, "Needs the game running.".to_string(), None);
    };
    match (game.answers, game.loaded) {
        (Answers::Yes, Some((_, false))) => (
            Warn,
            "The game answers, but scenes can't bring a vehicle: Kerosene or VIceBench Control isn't loaded.".to_string(),
            Some(CheckFix::InstallPlugins),
        ),
        (Answers::Yes, _) => (Good, "The game answers.".to_string(), None),
        (Answers::Later, _) => (
            Waiting,
            "The plugin is there, but the game isn't in play. Close its menu, then check again.".to_string(),
            None,
        ),
        (Answers::No, _) if !facts.has_plugins => {
            (Waiting, "Needs the plugins first.".to_string(), None)
        }
        (Answers::No, Some((true, _))) => (
            Bad,
            "The game has loaded the plugin, but it doesn't answer. Restart the game.".to_string(),
            None,
        ),
        (Answers::No, _) => (
            Bad,
            format!("The game runs without VIceBench's plugin. Close it, and start it again with {layer}."),
            None,
        ),
    }
}

/// The rows as text, for a problem report.
pub fn as_text(check: &SetupCheck) -> String {
    use std::fmt::Write as _;
    check.rows.iter().fold(String::new(), |mut out, row| {
        let _ = writeln!(
            out,
            "{:<8} {:?}: {}",
            format!("{:?}", row.state),
            row.id,
            row.says
        );
        out
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn all_good() -> Facts {
        Facts {
            layer: Some("Darner".into()),
            folder: Some("D:\\Darner".into()),
            native: false,
            missing: Vec::new(),
            settings: Settings::Fine,
            data: PathBuf::from("C:\\VIceBench"),
            unsaved: Vec::new(),
            free_mb: Some(50_000),
            mods: Some(PathBuf::from("D:\\Darner\\mods")),
            has_plugins: true,
            trouble: None,
            timing: Timing::Tried(FrameAccess::Allowed, Trial::Works),
            card: "NVIDIA GeForce RTX 4070 Ti SUPER".into(),
            card_vendor: Some(NVIDIA),
            card_read: true,
            we_are_administrator: false,
            game: Some(Game {
                as_administrator: false,
                loaded: Some((true, true)),
                answers: Answers::Yes,
                frames: Some(true),
                presentmon_gave_up: false,
            }),
        }
    }

    /// What's said about one thing when the facts are changed like this.
    fn said(id: CheckId, change: impl FnOnce(&mut Facts)) -> (CheckState, Option<CheckFix>) {
        let mut facts = all_good();
        change(&mut facts);
        let row = judge(&facts).into_iter().find(|row| row.id == id).unwrap();
        assert!(!row.says.is_empty());
        (row.state, row.fix)
    }

    use CheckState::{Bad, Good, Waiting, Warn};

    #[test]
    fn a_setup_that_works_has_nothing_to_fix() {
        for row in judge(&all_good()) {
            assert_eq!((row.state, row.fix), (Good, None), "{row:?}");
        }
        // AMD and Intel are fine too.
        assert_eq!(
            said(CheckId::Graphics, |f| {
                f.card_vendor = Some(0x1002);
                f.card_read = false;
            }),
            (Good, None)
        );
    }

    #[test]
    fn a_new_pc_is_told_where_to_begin() {
        let nothing = Facts {
            layer: None,
            folder: None,
            settings: Settings::Unknown,
            mods: None,
            has_plugins: false,
            timing: Timing::NotInstalled,
            game: None,
            ..all_good()
        };
        let rows: Vec<_> = judge(&nothing)
            .into_iter()
            .map(|row| (row.id, row.state, row.fix))
            .collect();
        assert_eq!(
            rows,
            [
                (CheckId::Layer, Bad, Some(CheckFix::PickLayer)),
                (CheckId::Settings, Waiting, None),
                (CheckId::Plugins, Waiting, None),
                (CheckId::Saving, Good, None),
                (CheckId::FrameTimes, Warn, Some(CheckFix::InstallPresentMon)),
                (CheckId::Graphics, Good, None),
                (CheckId::Game, Waiting, None),
                (CheckId::InGame, Waiting, None),
            ]
        );
    }

    #[test]
    fn a_normal_account_can_be_allowed_frame_times() {
        let access = |access, trial| {
            said(CheckId::FrameTimes, |f| {
                f.timing = Timing::Tried(access, trial);
            })
        };
        let allow = Some(CheckFix::AllowFrameTimes);
        assert_eq!(access(FrameAccess::Refused, Trial::Refused), (Bad, allow));
        // It was tried, and that says more than the rules.
        assert_eq!(access(FrameAccess::Refused, Trial::Works), (Good, None));
        assert_eq!(
            access(FrameAccess::AfterSigningIn, Trial::Refused),
            (Warn, None)
        );
        // Being allowed again wouldn't help.
        assert_eq!(access(FrameAccess::Allowed, Trial::Refused), (Bad, None));
        assert_eq!(
            access(FrameAccess::Allowed, Trial::Failed("broken".into())),
            (Warn, Some(CheckFix::InstallPresentMon))
        );
    }

    #[test]
    fn the_game_is_told_apart_from_its_plugins() {
        let game =
            |change: fn(&mut Game)| said(CheckId::InGame, |f| change(f.game.as_mut().unwrap()));
        assert_eq!(game(|g| g.answers = Answers::No), (Bad, None));
        assert_eq!(game(|g| g.answers = Answers::Later), (Waiting, None));
        assert_eq!(
            game(|g| g.loaded = Some((true, false))),
            (Warn, Some(CheckFix::InstallPlugins))
        );
        // Windows not saying what's loaded doesn't matter when it answers.
        assert_eq!(game(|g| g.loaded = None), (Good, None));
        let elevated = |we| {
            said(CheckId::Game, |f| {
                f.game.as_mut().unwrap().as_administrator = true;
                f.we_are_administrator = we;
            })
        };
        assert_eq!(elevated(false), (Bad, None));
        assert_eq!(elevated(true), (Good, None));
    }

    #[test]
    fn a_file_that_cant_be_changed_is_found() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.ini");
        assert_eq!(settings_at(&file), Settings::NotYet);
        std::fs::write(&file, "a=1").unwrap();
        assert_eq!(settings_at(&file), Settings::Fine);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "a=1");
        let mut rights = std::fs::metadata(&file).unwrap().permissions();
        rights.set_readonly(true);
        std::fs::set_permissions(&file, rights.clone()).unwrap();
        assert_eq!(settings_at(&file), Settings::ReadOnly(file.clone()));
        #[allow(clippy::permissions_set_readonly_false)]
        rights.set_readonly(false);
        std::fs::set_permissions(&file, rights).unwrap();
        assert!(free_mb(dir.path()).is_some());
    }

    /// The whole of it, on this machine, whatever it finds.
    #[test]
    fn it_looks_without_a_layer_or_a_game() {
        let app = SharedApp::new(std::sync::Mutex::new(crate::app::epoch_app()));
        let check = check(&app).unwrap();
        assert_eq!(check.rows.len(), 8);
        assert_eq!(as_text(&check).lines().count(), 8);
        lock_app(&app).plugin_install_in_flight = true;
        assert!(super::check(&app).is_err());
    }
}
