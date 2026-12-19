//! Launches the compatibility layer's own launcher for a run.
//!
//! ViceBench normally only observes the game the layer runs, but reproducing
//! a creator's settings 1:1 needs ViceBench to start the layer itself: the
//! settings swap/copy ([`crate::settings_apply`]) is only in effect for the
//! process ViceBench launches, and the runner's own settings must come back
//! the moment that process exits. Each layer is started the way its own
//! launcher/scripts expect:
//!
//! - **VODKA** — `larp-launcher.exe --play` (its saved launcher config).
//! - **larp-more-better** — `powershell -File bin\launch.ps1 -DataRoot <copy>`
//!   so the game reads the throwaway copy's `data\` (settings + saves).
//! - **LARPCity** — `powershell -File bin\launch.ps1` (its script reads the
//!   fixed `data\` path the swap wrote into).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};

use crate::runner::{Runner, contracts};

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
/// scene-dictated run with no settings picture uses.
pub fn launch_command(
    runner: Runner,
    root: &Path,
    data_root: Option<&Path>,
) -> Result<LaunchCommand> {
    match runner {
        Runner::Vodka => Ok(LaunchCommand {
            program: root.join(contracts::VODKA_LAUNCHER_EXE),
            args: vec![contracts::VODKA_LAUNCH_ARG.to_string()],
            cwd: Some(root.to_path_buf()),
        }),
        Runner::LarpMoreBetter => {
            let extra = match data_root {
                Some(data_root) => vec![
                    contracts::DATA_ROOT_ARG.to_string(),
                    data_root.display().to_string(),
                ],
                None => Vec::new(),
            };
            Ok(powershell_launch(root, extra))
        }
        Runner::LarpCity => Ok(powershell_launch(root, Vec::new())),
    }
}

fn powershell_launch(root: &Path, extra_args: Vec<String>) -> LaunchCommand {
    let script = root.join(contracts::BIN_DIR).join(contracts::LAUNCH_SCRIPT);
    let mut args = vec![
        "-NoProfile".to_string(),
        "-ExecutionPolicy".to_string(),
        "Bypass".to_string(),
        "-File".to_string(),
        script.display().to_string(),
    ];
    args.extend(extra_args);
    LaunchCommand {
        program: PathBuf::from(contracts::POWERSHELL_EXE),
        args,
        cwd: Some(root.to_path_buf()),
    }
}

/// A fresh throwaway folder for a larp-more-better `-DataRoot` copy, under the
/// system temp dir. Unique per process/launch so a leftover from a crashed
/// run can never be mistaken for the current copy.
pub fn data_root_dest() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    std::env::temp_dir().join(format!(
        "vicebench-dataroot-{}-{}-{}",
        std::process::id(),
        stamp,
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ))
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

    #[test]
    fn vodka_launches_its_launcher_with_play() {
        let root = Path::new(r"D:\VODKA");
        let cmd = launch_command(Runner::Vodka, root, None).unwrap();
        assert_eq!(cmd.program, root.join("larp-launcher.exe"));
        assert_eq!(cmd.args, ["--play"]);
        assert_eq!(cmd.cwd.as_deref(), Some(root));
    }

    #[test]
    fn larp_more_better_passes_the_dataroot_copy_to_launch_ps1() {
        let root = Path::new(r"C:\lmb");
        let copy = Path::new(r"C:\Temp\dataroot");
        let cmd = launch_command(Runner::LarpMoreBetter, root, Some(copy)).unwrap();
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
        let cmd = launch_command(Runner::LarpMoreBetter, root, None).unwrap();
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
        let cmd = launch_command(Runner::LarpCity, root, None).unwrap();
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
}
