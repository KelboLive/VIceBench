//! Launches the compatibility layer's own launcher for a run.
//!
//! ViceBench normally only observes the game the layer runs, but reproducing
//! a creator's settings 1:1 needs ViceBench to start the layer itself: the
//! settings swap/copy ([`crate::settings_apply`]) is only in effect for the
//! process ViceBench launches, and the runner's own settings must come back
//! the moment that process exits. Each layer is started the way its own
//! launcher/scripts expect:
//!
//! - **VODKA Continued** — `vodka-continued-launcher.exe --play` (its saved
//!   launcher config), or `vodka-launcher.exe` in a folder that still has VODKA.
//! - **Darner** — `darner.exe`, the way it was last started by hand, or the way
//!   its README says when that was never seen (see [`start_args`]).
//! - **larp-more-better** — `powershell -File bin\launch.ps1 -DataRoot <copy>`
//!   so the game reads the throwaway copy's `data\` (settings + saves). From
//!   0.7 on, `larp-launcher.exe --play`, and the settings file is swapped the
//!   way VODKA's is.
//! - **LARPCity** — `powershell -File bin\launch.ps1` (its script reads the
//!   fixed `data\` path the swap wrote into).
//! - **A native build** of either, without that script — the `launch-larp.ps1` its
//!   conversion wrote.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, bail};

use crate::runner::{LayerId, contracts};

/// One detached launch invocation: the executable, its arguments, and the
/// working folder. Kept as plain data so tests pin exactly what each layer
/// gets launched with without spawning anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
}

/// Builds the command that starts `runner`'s game from its install folder
/// `root`. `data_root` is the throwaway copy folder for larp-more-better
/// (passed as `-DataRoot`); the other layers ignore it. A `None` `data_root`
/// for larp-more-better launches it the way its own launcher does — `launch.ps1`
/// without `-DataRoot` reads the install's own `data\` — which is what a
/// scene-dictated run with no settings picture uses. `started_with` is what
/// [`start_args`] has for a layer that's told where the game is.
pub fn launch_command(
    runner: LayerId,
    root: &Path,
    data_root: Option<&Path>,
    started_with: Option<&[String]>,
) -> Result<LaunchCommand> {
    if runner.keeps_lmb_toml(root) {
        return Ok(LaunchCommand {
            program: root.join(contracts::LMB_LAUNCHER_EXE),
            args: vec![contracts::VODKA_LAUNCH_ARG.to_string()],
            cwd: Some(root.to_path_buf()),
        });
    }
    let spec = &runner.descriptor().launch;
    match (spec.launcher, spec.script) {
        (Some(launcher), None) => Ok(LaunchCommand {
            program: runner
                .launcher_in(root)
                .unwrap_or_else(|| root.join(launcher)),
            args: match started_with {
                Some(args) if runner.is_told_the_game() => args.to_vec(),
                None if runner.is_told_the_game() => bail!(
                    "VIceBench doesn't know where your game is yet. Start {} yourself once, and it remembers how",
                    runner.display_name()
                ),
                _ => spec.launcher_args.iter().map(|a| a.to_string()).collect(),
            },
            cwd: Some(root.to_path_buf()),
        }),
        (None, Some(script))
            if runner.is_native(root)
                && !script
                    .iter()
                    .fold(root.to_path_buf(), |path, part| path.join(part))
                    .is_file() =>
        {
            Ok(powershell_launch(
                root,
                &[contracts::NATIVE_LAUNCH_SCRIPT],
                Vec::new(),
            ))
        }
        (None, Some(script)) => {
            let extra = match (spec.data_root, data_root) {
                (true, Some(data_root)) => vec![
                    contracts::DATA_ROOT_ARG.to_string(),
                    data_root.display().to_string(),
                ],
                _ => Vec::new(),
            };
            Ok(powershell_launch(root, script, extra))
        }
        _ => bail!(
            "{} has neither a launcher executable nor a launch script",
            runner.display_name()
        ),
    }
}

/// The arguments for a layer that's told where the game is: the ones it was last
/// started with by hand, while that game is still there. Otherwise none when the
/// game is in the layer's own folder, where it looks by itself, or else the
/// layer's own with `game` filled in. `None` for any other layer, and without a
/// game.
pub fn start_args(
    runner: LayerId,
    root: Option<&Path>,
    last: Option<&[String]>,
    game: Option<&Path>,
) -> Option<Vec<String>> {
    if !runner.is_told_the_game() {
        return None;
    }
    if let Some(last) = last
        && game_in(runner, last).is_some_and(|game| game.is_file())
    {
        return Some(last.to_vec());
    }
    if root.is_some_and(|root| root.join(contracts::TITLE_EXE).is_file()) {
        return Some(Vec::new());
    }
    let game = game?.to_str()?;
    let own = runner.descriptor().launch.launcher_args;
    Some(
        own.iter()
            .map(|arg| {
                if *arg == contracts::GAME_ARG {
                    game
                } else {
                    arg
                }
            })
            .map(str::to_string)
            .collect(),
    )
}

/// The game in arguments a layer was started with.
pub fn game_in(runner: LayerId, args: &[String]) -> Option<&Path> {
    let own = runner.descriptor().launch.launcher_args;
    let at = own.iter().position(|arg| *arg == contracts::GAME_ARG)?;
    // `darner run <game>`, and not `darner get-dlss`.
    let same = own[..at].iter().zip(args).all(|(own, arg)| own == arg);
    args.get(at).filter(|_| same).map(Path::new)
}

/// What to remember of how a layer was started: its arguments, with the game's
/// path in full, so they work from any folder. No arguments is a double-click.
/// `None` when they don't start a game that's there.
pub fn worth_remembering(
    runner: LayerId,
    mut args: Vec<String>,
    cwd: Option<&Path>,
) -> Option<Vec<String>> {
    if args.is_empty() && runner.is_told_the_game() {
        return Some(args);
    }
    let game = game_in(runner, &args)?;
    let game = match cwd {
        Some(cwd) if game.is_relative() => cwd.join(game),
        _ => game.to_path_buf(),
    };
    if !game.is_absolute() || !game.is_file() {
        return None;
    }
    let own = runner.descriptor().launch.launcher_args;
    let at = own.iter().position(|arg| *arg == contracts::GAME_ARG)?;
    args[at] = game.to_str()?.to_string();
    Some(args)
}

fn powershell_launch(root: &Path, script: &[&str], extra_args: Vec<String>) -> LaunchCommand {
    let script_path = script.iter().fold(root.to_path_buf(), |mut path, segment| {
        path.push(segment);
        path
    });
    let mut args = vec![
        "-NoProfile".to_string(),
        "-ExecutionPolicy".to_string(),
        "Bypass".to_string(),
        "-File".to_string(),
        script_path.display().to_string(),
    ];
    args.extend(extra_args);
    LaunchCommand {
        program: PathBuf::from(contracts::POWERSHELL_EXE),
        args,
        cwd: Some(root.to_path_buf()),
    }
}

/// Prefix every throwaway `-DataRoot` copy folder is named with (see
/// [`data_root_dest`]): `<prefix><pid>-<timestamp>-<counter>`. The startup
/// sweep ([`sweep_orphaned_data_roots`]) matches on this prefix and reads the
/// `<pid>` back out of the name.
const DATA_ROOT_PREFIX: &str = "vicebench-dataroot-";

/// A fresh throwaway folder for a larp-more-better `-DataRoot` copy, under the
/// system temp dir. Unique per process/launch so a leftover from a crashed
/// run can never be mistaken for the current copy.
pub fn data_root_dest() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    std::env::temp_dir().join(format!(
        "{DATA_ROOT_PREFIX}{}-{}-{}",
        std::process::id(),
        stamp,
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Startup sweep for `-DataRoot` throwaway copies a crashed, killed, or
/// power-cut ViceBench left behind. [`crate::app::App::restore_layer_run`]
/// removes the copy when a relaunch ends normally, and the immediate
/// apply-failure path cleans up its own partial copy — but neither runs if
/// the process dies mid-relaunch, leaving a full copy of the game's `data\`
/// (saves + settings) in the OS temp dir forever. Called once at startup
/// ([`crate::app::App::new`]), alongside `recover_pending_swaps`' marker-based
/// recovery for the other two layers' settings-swap mechanism.
///
/// Conservative by design, with no separate registration file: a candidate
/// folder (named `vicebench-dataroot-<pid>-...`, see [`data_root_dest`]) is
/// removed only when the ViceBench process whose pid is encoded in its name is
/// NOT currently running — i.e. that session is provably gone, not merely
/// between polls. A folder whose encoded pid still matches a live process
/// (the common case: the running session hasn't reached this sweep call a
/// second time, or — vanishingly unlikely — a reused pid) is left alone: only
/// the session that created a copy ever reads from it again, so nothing
/// legitimate still needs one once that session has actually exited. Returns
/// every folder actually removed, for logging/testing.
pub fn sweep_orphaned_data_roots() -> Vec<PathBuf> {
    let mut removed = Vec::new();
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return removed;
    };
    // Built lazily — most temp dirs have no leftover copies at all, so the
    // (relatively expensive) full process enumeration only runs when there's
    // at least one candidate to check.
    let mut sys: Option<sysinfo::System> = None;
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Some(rest) = name.strip_prefix(DATA_ROOT_PREFIX) else {
            continue;
        };
        let Some(Ok(pid)) = rest.split('-').next().map(str::parse::<u32>) else {
            continue;
        };
        let sys = sys.get_or_insert_with(|| {
            let mut s = sysinfo::System::new();
            s.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            s
        });
        if sys.process(sysinfo::Pid::from_u32(pid)).is_some() {
            continue; // that session is still running — leave its copy alone
        }
        let path = entry.path();
        if std::fs::remove_dir_all(&path).is_ok() {
            removed.push(path);
        }
    }
    removed
}

/// Spawns the launch command detached — the app never waits on the layer or
/// the game, and closing it isn't the app's job. Stdio is nulled so no
/// console window or pipe keeps the launcher tied to ViceBench.
pub fn spawn_detached(cmd: &LaunchCommand) -> Result<()> {
    #[cfg(test)]
    if capture_spawn_for_test(cmd) {
        return Ok(());
    }

    let mut command = std::process::Command::new(&cmd.program);
    command
        .args(&cmd.args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Some(cwd) = &cmd.cwd {
        command.current_dir(cwd);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // The launcher scripts are console programs; don't flash a console
        // window over the game.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .spawn()
        .with_context(|| format!("starting {}", cmd.program.display()))?;
    Ok(())
}

#[cfg(test)]
std::thread_local! {
    /// Test-only capture: when set, [`spawn_detached`] records the command
    /// instead of spawning a real process.
    static CAPTURED_SPAWNS: std::cell::RefCell<Option<Vec<LaunchCommand>>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn capture_spawn_for_test(cmd: &LaunchCommand) -> bool {
    CAPTURED_SPAWNS.with(|slot| {
        if let Some(captured) = slot.borrow_mut().as_mut() {
            captured.push(cmd.clone());
            true
        } else {
            false
        }
    })
}

#[cfg(test)]
pub(crate) fn capture_spawns_begin() {
    CAPTURED_SPAWNS.with(|slot| *slot.borrow_mut() = Some(Vec::new()));
}

#[cfg(test)]
pub(crate) fn capture_spawns_take() -> Vec<LaunchCommand> {
    CAPTURED_SPAWNS.with(|slot| slot.borrow_mut().take().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Serializes the three `sweep_*` tests against each other. Every one of
    /// them creates a fixture in the REAL temp dir and calls the global
    /// `sweep_orphaned_data_roots()`, which walks the whole temp dir — so run
    /// in parallel, the "leaves"/"ignores" tests' sweeps also see the "removes"
    /// test's fixture (dead pid `u32::MAX`) and delete it, making that test's
    /// own sweep find nothing. Holding this lock for each test's whole body
    /// (fixture creation → sweep → assertions → guard drop) means no sweep ever
    /// runs while another test's fixture exists.
    static SWEEP_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn vodka_launches_its_launcher_with_play() {
        let root = Path::new(r"D:\VODKA");
        let cmd = launch_command(LayerId::VODKA, root, None, None).unwrap();
        assert_eq!(cmd.program, root.join("vodka-continued-launcher.exe"));
        assert_eq!(cmd.args, ["--play"]);
        assert_eq!(cmd.cwd.as_deref(), Some(root));
    }

    /// A native build has a script of its own. An older one beside it wins only
    /// while the layer still ships it.
    #[test]
    fn a_native_build_starts_with_the_script_its_conversion_wrote() {
        let dir = tempfile::tempdir().unwrap();
        for file in [contracts::LARP_EXE, "larp-manifest.json"] {
            std::fs::write(dir.path().join(file), b"").unwrap();
        }
        let script = |layer| {
            let command = launch_command(layer, dir.path(), None, None).unwrap();
            command.args.last().cloned().unwrap()
        };
        let own = dir.path().join("launch-larp.ps1").display().to_string();
        assert_eq!(script(LayerId::LARP_CITY), own);
        assert_eq!(script(LayerId::LARP_MORE_BETTER), own);
        std::fs::write(dir.path().join(contracts::LMB_LAUNCHER_EXE), b"").unwrap();
        assert_eq!(script(LayerId::LARP_MORE_BETTER), "--play");
    }

    #[test]
    fn larp_more_better_passes_the_dataroot_copy_to_launch_ps1() {
        let root = Path::new(r"C:\lmb");
        let copy = Path::new(r"C:\Temp\dataroot");
        let cmd = launch_command(LayerId::LARP_MORE_BETTER, root, Some(copy), None).unwrap();
        assert_eq!(cmd.program, PathBuf::from("powershell.exe"));
        assert_eq!(
            cmd.args,
            [
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                r"C:\lmb\bin\launch.ps1",
                "-DataRoot",
                r"C:\Temp\dataroot",
            ]
        );
        assert_eq!(cmd.cwd.as_deref(), Some(root));
    }

    #[test]
    fn larp_more_better_launches_with_its_own_data_without_a_dataroot_copy() {
        // A scene-dictated run with no settings picture launches lmb the way its
        // own launcher does: `launch.ps1` without `-DataRoot`, reading the
        // install's own `data\`.
        let root = Path::new(r"C:\lmb");
        let cmd = launch_command(LayerId::LARP_MORE_BETTER, root, None, None).unwrap();
        assert_eq!(cmd.program, PathBuf::from("powershell.exe"));
        assert_eq!(
            cmd.args,
            [
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                r"C:\lmb\bin\launch.ps1",
            ]
        );
        assert_eq!(cmd.cwd.as_deref(), Some(root));
    }

    #[test]
    fn larp_city_launches_its_own_launch_ps1() {
        let root = Path::new(r"C:\LARPCity");
        let cmd = launch_command(LayerId::LARP_CITY, root, None, None).unwrap();
        assert_eq!(cmd.program, PathBuf::from("powershell.exe"));
        assert_eq!(
            cmd.args,
            [
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                r"C:\LARPCity\bin\launch.ps1",
            ]
        );
        assert_eq!(cmd.cwd.as_deref(), Some(root));
    }

    #[test]
    fn dataroot_destinations_are_unique() {
        let a = data_root_dest();
        let b = data_root_dest();
        assert_ne!(a, b);
        assert!(a.starts_with(std::env::temp_dir()));
    }

    /// A folder named for a pid that isn't running any more is orphaned — a
    /// crashed/killed session that never reached `restore_layer_run` — and
    /// the sweep removes it.
    #[test]
    fn sweep_removes_a_dataroot_dir_whose_owning_process_is_gone() {
        let _lock = SWEEP_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // A pid essentially guaranteed not to be running: real pids are far
        // smaller than `u32::MAX` on every platform this ships for.
        let dead_pid: u32 = u32::MAX;
        let dir =
            std::env::temp_dir().join(format!("{DATA_ROOT_PREFIX}{dead_pid}-20260101-000000-0"));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        struct Guard(PathBuf);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = Guard(dir.clone());

        let removed = sweep_orphaned_data_roots();

        assert!(
            removed.contains(&dir),
            "expected {} to be swept, got {removed:?}",
            dir.display()
        );
        assert!(!dir.exists());
    }

    /// A folder named for the CURRENT process's pid — standing in for a
    /// session that's still running — is left alone: the sweep must not
    /// delete a copy a live session might still be using.
    #[test]
    fn sweep_leaves_a_dataroot_dir_whose_owning_process_is_still_running() {
        let _lock = SWEEP_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let live_pid = std::process::id();
        let dir =
            std::env::temp_dir().join(format!("{DATA_ROOT_PREFIX}{live_pid}-20260101-000000-1"));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        struct Guard(PathBuf);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = Guard(dir.clone());

        let removed = sweep_orphaned_data_roots();

        assert!(
            !removed.contains(&dir),
            "a folder owned by a still-running process must not be swept"
        );
        assert!(dir.exists());
    }

    /// A temp-dir entry that doesn't match the `vicebench-dataroot-` naming
    /// at all (someone else's temp file, or a folder from an unrelated tool)
    /// is never touched.
    #[test]
    fn sweep_ignores_unrelated_temp_entries() {
        let _lock = SWEEP_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join("not-a-vicebench-folder-at-all");
        std::fs::create_dir_all(&dir).unwrap();
        struct Guard(PathBuf);
        impl Drop for Guard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = Guard(dir.clone());

        let removed = sweep_orphaned_data_roots();

        assert!(!removed.contains(&dir));
        assert!(dir.exists());
    }

    /// Darner is started the way it was last started by hand; without that, by
    /// itself beside the game, or else with the game VIceBench found. Which
    /// console it is stays its own choice unless it was started with one.
    #[test]
    fn darner_is_started_the_way_it_was_by_hand() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game.exe");
        std::fs::write(&game, b"").unwrap();
        let path = game.to_str().unwrap();
        let words = |args: &[&str]| args.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let darner = LayerId::DARNER;

        let by_hand = worth_remembering(
            darner,
            words(&["run", "game.exe", "--execute", "--console", "series-x"]),
            Some(dir.path()),
        )
        .unwrap();
        assert_eq!(
            by_hand,
            words(&["run", path, "--execute", "--console", "series-x"])
        );
        assert_eq!(
            start_args(darner, None, Some(&by_hand), None),
            Some(by_hand.clone())
        );
        let own = words(&["run", path, "--execute"]);
        assert_eq!(
            start_args(darner, None, None, Some(&game)),
            Some(own.clone())
        );
        // Its other commands start no game.
        assert_eq!(
            worth_remembering(darner, words(&["get-dlss"]), Some(dir.path())),
            None
        );
        // The game was moved.
        let gone = words(&["run", "/nowhere/game.exe", "--execute"]);
        assert_eq!(
            start_args(darner, None, Some(&gone), Some(&game)),
            Some(own.clone())
        );
        assert_eq!(start_args(darner, None, Some(&gone), None), None);
        // A double-click, with the game in the same folder and without it.
        let clicked = worth_remembering(darner, Vec::new(), None).unwrap();
        let beside = tempfile::tempdir().unwrap();
        std::fs::write(beside.path().join(contracts::TITLE_EXE), b"").unwrap();
        for last in [Some(&clicked[..]), None] {
            assert_eq!(
                start_args(darner, Some(beside.path()), last, Some(&game)),
                Some(Vec::new())
            );
            assert_eq!(start_args(darner, Some(dir.path()), last, None), None);
        }

        let command = launch_command(darner, dir.path(), None, Some(&own)).unwrap();
        assert_eq!(command.program, dir.path().join("darner.exe"));
        assert_eq!(command.args, own);
        let unknown = launch_command(darner, dir.path(), None, None).unwrap_err();
        assert!(unknown.to_string().contains("Start Darner yourself once"));
        // No other layer is told.
        assert_eq!(start_args(LayerId::VODKA, None, None, Some(&game)), None);
    }

    /// VODKA Continued's launcher, and an older one while it's all there is.
    #[test]
    fn vodkas_launcher_is_the_newest_one_there() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "larp-launcher.exe",
            "vodka-launcher.exe",
            "vodka-continued-launcher.exe",
        ] {
            std::fs::write(dir.path().join(name), b"").unwrap();
            let command = launch_command(LayerId::VODKA, dir.path(), None, None).unwrap();
            assert_eq!(command.program, dir.path().join(name));
            assert_eq!(command.args, ["--play"]);
        }
    }
}
