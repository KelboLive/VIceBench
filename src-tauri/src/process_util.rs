//! Finding the target process and reading its CPU/memory use from outside.
//!
//! Everything here is read-only observation (via `sysinfo`, which on
//! Windows reads the same performance counters Task Manager does). Nothing
//! in this module injects into, attaches a debugger to, or otherwise
//! touches the target process.

use std::time::{Duration, Instant};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// How often the detached watch re-enumerates every process looking for
/// the target. The telemetry loop polls at 20 Hz, but the full enumeration
/// is the expensive part — while no target is running there's no reason to
/// pay it more than twice a second.
const DETACHED_SCAN_INTERVAL: Duration = Duration::from_millis(500);

/// A snapshot of the target process, taken at one instant.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessSample {
    /// Percent of one logical core, i.e. can exceed 100% on multiple cores.
    pub cpu_percent: f32,
    /// Resident working set, in megabytes.
    pub ram_mb: f64,
}

/// Watches one process, identified by its executable's file name
/// (case-insensitive, e.g. `"game_scarlett_master.exe"`).
pub struct ProcessWatch {
    sys: System,
    exe_name: String,
    pid: Option<Pid>,
    /// When the last full process enumeration happened. `None` means "scan
    /// on the next poll" — set at construction and whenever the target name
    /// changes, so a runner switch never waits for the backoff window.
    last_scan: Option<Instant>,
}

impl ProcessWatch {
    pub fn new(exe_name: impl Into<String>) -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_all();
        Self {
            sys,
            exe_name: exe_name.into(),
            pid: None,
            last_scan: None,
        }
    }

    pub fn set_exe_name(&mut self, exe_name: impl Into<String>) {
        self.exe_name = exe_name.into();
        self.pid = None;
        self.last_scan = None;
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid.map(|p| p.as_u32())
    }

    /// Test-only seam: the watched executable name, so tests can assert the
    /// watcher was pointed at a scene layer's exe and restored afterwards.
    #[cfg(test)]
    pub(crate) fn exe_name(&self) -> &str {
        &self.exe_name
    }

    /// True once a process matching the configured executable name has
    /// been found and is still running.
    pub fn is_attached(&self) -> bool {
        self.pid.is_some()
    }

    /// Test-only seam: flips attached state without a real matching process,
    /// so state-machine tests can drive attach/detach transitions directly.
    #[cfg(test)]
    pub(crate) fn set_attached_for_test(&mut self, attached: bool) {
        self.pid = attached.then(|| Pid::from_u32(std::process::id()));
        if let Some(pid) = self.pid {
            // [`Self::poll`]'s exit check looks the pid up in sysinfo's
            // process list, which starts empty — register this pid so the
            // seam survives a poll instead of being cleared as "exited".
            // (The same call shape the attached branch of `poll` uses; the
            // refresh kind is irrelevant — the entry is inserted either way.)
            self.sys.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[pid]),
                true,
                ProcessRefreshKind::nothing(),
            );
        }
    }

    /// Looks for the process if not already attached, and refreshes CPU
    /// and memory for it if so. Returns `None` while no matching process
    /// is running (that is not an error: the title may still be loading,
    /// or the player may be at a menu outside the window the tool cares
    /// about launching itself).
    ///
    /// While detached, the full process enumeration runs at most once per
    /// [`DETACHED_SCAN_INTERVAL`] instead of once per poll — the telemetry
    /// loop calls this at 20 Hz, and enumerating every process is the
    /// expensive part. The first poll after construction or a name change
    /// always scans (`last_scan` is `None` then).
    pub fn poll(&mut self) -> Option<ProcessSample> {
        if let Some(pid) = self.pid
            && self.sys.process(pid).is_none()
        {
            // The process we were watching has exited.
            self.pid = None;
        }

        if self.pid.is_none()
            && self
                .last_scan
                .is_none_or(|at| at.elapsed() >= DETACHED_SCAN_INTERVAL)
        {
            self.last_scan = Some(Instant::now());
            // Only to find it: its path says which one it is, and doesn't change.
            self.sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
            );
            // Collect every match rather than stopping at the first: `sys.processes()`
            // is a HashMap, so a plain `.find()` would pick in iteration order --
            // effectively at random, and able to flip between polls even with
            // the same two processes alive the whole time.
            let matches: Vec<Pid> = self
                .sys
                .processes()
                .iter()
                .filter(|(_, process)| {
                    process
                        .exe()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                        // Case-insensitive compare without lowercasing both
                        // sides — the old code allocated two strings per
                        // scan (one for the target, one per process).
                        .is_some_and(|n| is_exe(n, &self.exe_name))
                })
                .map(|(pid, _)| *pid)
                .collect();
            self.pid = pick_deterministic(matches, &self.exe_name);
        }

        let pid = self.pid?;
        self.sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            true,
            ProcessRefreshKind::nothing().with_cpu().with_memory(),
        );
        let process = self.sys.process(pid)?;
        Some(ProcessSample {
            // sysinfo reports CPU as a percentage of one core already
            // normalized per refresh interval; divide by core count only
            // if you want "percent of the whole machine" instead — the
            // dashboard shows both.
            cpu_percent: process.cpu_usage(),
            ram_mb: process.memory() as f64 / (1024.0 * 1024.0),
        })
    }

    /// The attached process's own executable path, used to fingerprint
    /// exactly which build is running (see `crate::build_identity`).
    pub fn exe_path(&self) -> Option<std::path::PathBuf> {
        let pid = self.pid?;
        self.sys.process(pid)?.exe().map(|p| p.to_path_buf())
    }
}

/// Whether a process called `name` is the one `wanted` stands for: that name,
/// or what larp-more-better calls the same program built for one processor.
pub(crate) fn is_exe(name: &str, wanted: &str) -> bool {
    use crate::runner::contracts::{
        LARP_EXE, LARP_EXE_VARIANTS, TITLE_EXE, VODKA_EXE, VODKA_OLD_EXE,
    };
    let vodka =
        |exe: &str| exe.eq_ignore_ascii_case(VODKA_EXE) || exe.eq_ignore_ascii_case(VODKA_OLD_EXE);
    name.eq_ignore_ascii_case(wanted)
        || (wanted.eq_ignore_ascii_case(LARP_EXE)
            && LARP_EXE_VARIANTS
                .iter()
                .any(|variant| name.eq_ignore_ascii_case(variant)))
        // An older VODKA ran the title as a program of its own.
        || (vodka(wanted) && (vodka(name) || name.eq_ignore_ascii_case(TITLE_EXE)))
}

/// What a running program was started with, without its own name, and the folder
/// it was started in. For Darner's game that's the Darner that started it: it runs
/// the game in a second one, with arguments of its own.
pub fn started_with(pid: u32) -> Option<(Vec<String>, Option<std::path::PathBuf>)> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
    let mut pid = Pid::from_u32(pid);
    let mut sys = System::new();
    let mut look = |pid: Pid| {
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[pid]),
            false,
            ProcessRefreshKind::nothing()
                .with_exe(UpdateKind::Always)
                .with_cmd(UpdateKind::Always)
                .with_cwd(UpdateKind::Always),
        );
        let process = sys.process(pid)?;
        let second = process
            .exe()
            .is_some_and(|exe| crate::runner::darners_own(exe) != exe);
        Some((second, process.parent()))
    };
    if let (true, parent) = look(pid)? {
        pid = parent?;
        look(pid)?;
    }
    let process = sys.process(pid)?;
    let args = process
        .cmd()
        .iter()
        .skip(1)
        .map(|arg| arg.to_str().map(str::to_string))
        .collect::<Option<Vec<_>>>()?;
    Some((args, process.cwd().map(std::path::Path::to_path_buf)))
}

/// Picks which process to watch out of every PID matching `exe_name`.
/// `matches` is a HashMap-iteration-order list, so a plain "first" pick
/// would be effectively random and could flip between two different polls
/// even with the exact same two processes alive the whole time. The lowest
/// PID is deterministic across polls (barring a PID actually exiting), and
/// a non-trivial `matches.len()` is surfaced with a warning rather than
/// silently watching an arbitrary one of them.
fn pick_deterministic(mut matches: Vec<Pid>, exe_name: &str) -> Option<Pid> {
    matches.sort_unstable();
    if matches.len() > 1 {
        eprintln!(
            "process watch: {} processes named {exe_name:?} are running -- watching the lowest PID ({}) deterministically",
            matches.len(),
            matches[0].as_u32()
        );
    }
    matches.into_iter().next()
}

/// System-wide CPU and RAM, independent of any one process.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemSample {
    pub cpu_percent: f32,
    pub ram_used_mb: f64,
}

pub struct SystemWatch {
    sys: System,
}

impl SystemWatch {
    // `new()` refreshes CPU/memory immediately; a `Default` impl would be
    // misleading — allow the lint.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_memory();
        sys.refresh_cpu_all();
        Self { sys }
    }

    pub fn poll(&mut self) -> SystemSample {
        self.sys.refresh_cpu_all();
        self.sys.refresh_memory();
        SystemSample {
            cpu_percent: self.sys.global_cpu_usage(),
            ram_used_mb: self.sys.used_memory() as f64 / (1024.0 * 1024.0),
        }
    }
}

/// The files a running program has loaded, or none when Windows won't say. Only
/// their paths: nothing of the program itself is read.
#[cfg(windows)]
pub(crate) fn loaded_files(pid: u32) -> Vec<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt as _;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, TH32CS_SNAPMODULE,
    };
    let mut files = Vec::new();
    // SAFETY: the snapshot is closed once, after its last use, and `entry` says
    // its own size, as the call wants.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid) else {
            return files;
        };
        let mut entry = MODULEENTRY32W {
            dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Module32FirstW(snapshot, &raw mut entry).is_ok();
        while more {
            let path = &entry.szExePath;
            let end = path.iter().position(|c| *c == 0).unwrap_or(path.len());
            files.push(std::ffi::OsString::from_wide(&path[..end]).into());
            more = Module32NextW(snapshot, &raw mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    files
}
#[cfg(not(windows))]
pub(crate) fn loaded_files(_pid: u32) -> Vec<std::path::PathBuf> {
    Vec::new()
}

/// When the program with this id was started.
pub(crate) fn started_at(pid: u32) -> Option<std::time::SystemTime> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate};
    let pid = Pid::from_u32(pid);
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        false,
        ProcessRefreshKind::nothing(),
    );
    let since = sys.process(pid)?.start_time();
    (since > 0).then(|| std::time::UNIX_EPOCH + std::time::Duration::from_secs(since))
}

/// Whether the program with this id is still running.
pub(crate) fn is_running(pid: u32) -> bool {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let pid = Pid::from_u32(pid);
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    sys.process(pid).is_some()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::time::{Duration, Instant};

    use super::{
        DETACHED_SCAN_INTERVAL, ProcessSample, ProcessWatch, SystemWatch, pick_deterministic,
    };
    use sysinfo::Pid;

    #[test]
    fn a_build_for_one_processor_is_the_same_program() {
        assert!(super::is_exe("LARP.exe", "larp.exe"));
        assert!(super::is_exe("larp-znver5.exe", "larp.exe"));
        assert!(!super::is_exe("larp-launcher.exe", "larp.exe"));
        assert!(!super::is_exe("larp-znver5.exe", "vodka.exe"));
        // VODKA by its new name, its old one, and the title's own.
        for name in [
            "vodka-continued.exe",
            "VODKA.exe",
            "game_scarlett_master.exe",
        ] {
            assert!(super::is_exe(name, "vodka-continued.exe"), "{name}");
            assert!(super::is_exe(name, "vodka.exe"), "{name}");
        }
        assert!(!super::is_exe("vodka-continued-launcher.exe", "vodka.exe"));
    }

    /// A name no real process will ever have, so detached scans deterministically
    /// find nothing.
    const NO_SUCH_EXE: &str = "vicebench_definitely_not_a_process_12345.exe";

    #[test]
    fn process_sample_defaults_are_zero() {
        let sample = ProcessSample::default();
        assert_eq!(sample.cpu_percent, 0.0);
        assert_eq!(sample.ram_mb, 0.0);
    }

    #[test]
    fn a_fresh_watch_starts_detached() {
        let watch = ProcessWatch::new(NO_SUCH_EXE);
        assert!(!watch.is_attached());
        assert_eq!(watch.pid(), None);
        assert_eq!(watch.exe_path(), None);
        // `None` means "scan on the next poll" — the first poll never waits
        // for the backoff window.
        assert_eq!(watch.last_scan, None);
    }

    #[test]
    fn set_exe_name_resets_attached_state_and_forces_a_rescan() {
        let mut watch = ProcessWatch::new("first.exe");
        // Pretend we were attached to something, with a scan already on record.
        watch.pid = Some(Pid::from_u32(4242));
        watch.last_scan = Some(Instant::now());

        watch.set_exe_name("second.exe");

        assert_eq!(watch.exe_name, "second.exe");
        assert!(!watch.is_attached());
        assert_eq!(watch.pid(), None);
        assert_eq!(watch.last_scan, None);
        assert_eq!(watch.exe_path(), None);
    }

    #[test]
    fn a_detached_poll_scans_and_finds_nothing() {
        let mut watch = ProcessWatch::new(NO_SUCH_EXE);
        assert!(watch.poll().is_none());
        assert!(!watch.is_attached());
        // The scan happened, so the backoff window now applies.
        assert!(watch.last_scan.is_some());
    }

    #[test]
    fn detached_polls_within_the_backoff_window_do_not_rescan() {
        let mut watch = ProcessWatch::new(NO_SUCH_EXE);
        assert!(watch.poll().is_none());
        let first_scan = watch.last_scan.unwrap();

        // Still inside the 500 ms window: the second poll must reuse the
        // recorded scan time instead of enumerating every process again.
        assert!(watch.poll().is_none());
        assert_eq!(watch.last_scan, Some(first_scan));
    }

    #[test]
    fn detached_poll_rescans_once_the_backoff_window_has_elapsed() {
        let mut watch = ProcessWatch::new(NO_SUCH_EXE);
        // Backdate the last scan past the interval instead of really sleeping,
        // so the test stays deterministic and fast.
        let stale = Instant::now()
            .checked_sub(DETACHED_SCAN_INTERVAL + Duration::from_millis(100))
            .unwrap();
        watch.last_scan = Some(stale);

        assert!(watch.poll().is_none());
        // The scan re-ran and stamped a fresh time.
        assert!(watch.last_scan.is_some());
        assert_ne!(watch.last_scan, Some(stale));
    }

    #[test]
    fn poll_detaches_when_the_tracked_pid_is_gone() {
        let mut watch = ProcessWatch::new(NO_SUCH_EXE);
        // A pid that cannot exist: the cached process table knows nothing about
        // it, so the watch must treat it as exited and drop it.
        watch.pid = Some(Pid::from_u32(u32::MAX));
        assert!(watch.is_attached());

        assert!(watch.poll().is_none());
        assert!(!watch.is_attached());
        assert_eq!(watch.pid(), None);
        assert_eq!(watch.exe_path(), None);
    }

    #[test]
    fn poll_attaches_to_a_process_with_the_matching_exe_name() {
        // The test harness itself is a live process whose exe name we know
        // exactly — no spawning, no windowed processes, no timing assumptions.
        let exe = std::env::current_exe().unwrap();
        let name = exe.file_name().unwrap().to_str().unwrap().to_string();

        let mut watch = ProcessWatch::new(name.clone());
        let sample = watch.poll().unwrap();

        assert!(watch.is_attached());
        assert!(watch.pid().is_some());
        let path = watch.exe_path().unwrap();
        assert!(
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .eq_ignore_ascii_case(&name)
        );
        // A live process always has some resident working set.
        assert!(sample.ram_mb > 0.0);
    }

    /// Several processes sharing an exe name (`matches` in iteration order,
    /// which can differ run to run since it comes off a HashMap) must still
    /// resolve to the same PID every time -- the lowest one -- rather than
    /// whichever happened to be first in the map.
    #[test]
    fn pick_deterministic_always_picks_the_lowest_pid_regardless_of_order() {
        let a = Pid::from_u32(500);
        let b = Pid::from_u32(100);
        let c = Pid::from_u32(900);
        assert_eq!(
            pick_deterministic(vec![a, b, c], "shared.exe"),
            Some(Pid::from_u32(100))
        );
        // Same set, different arrival order -- same answer.
        assert_eq!(
            pick_deterministic(vec![c, a, b], "shared.exe"),
            Some(Pid::from_u32(100))
        );
    }

    #[test]
    fn pick_deterministic_on_no_matches_is_none() {
        assert_eq!(pick_deterministic(Vec::new(), "nothing.exe"), None);
    }

    #[test]
    fn pick_deterministic_on_one_match_returns_it() {
        let only = Pid::from_u32(4242);
        assert_eq!(pick_deterministic(vec![only], "solo.exe"), Some(only));
    }

    #[test]
    fn a_running_program_says_what_it_loaded() {
        let files = super::loaded_files(std::process::id());
        let has = |name: &str| {
            files.iter().any(|file| {
                file.file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
        };
        assert!(has("kernel32.dll"), "{files:?}");
        assert!(super::is_running(std::process::id()));
    }

    #[test]
    fn system_watch_reports_plausible_samples() {
        let mut watch = SystemWatch::new();
        let sample = watch.poll();
        assert!(sample.cpu_percent >= 0.0);
        // Some memory is always in use on any machine.
        assert!(sample.ram_used_mb > 0.0);
    }
}
