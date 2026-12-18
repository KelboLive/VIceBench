//! Finding the target process and reading its CPU/memory use from outside.
//!
//! Everything here is read-only observation (via `sysinfo`, which on
//! Windows reads the same performance counters Task Manager does). Nothing
//! in this module injects into, attaches a debugger to, or otherwise
//! touches the target process.

use std::time::{Duration, Instant};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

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

    /// True once a process matching the configured executable name has
    /// been found and is still running.
    pub fn is_attached(&self) -> bool {
        self.pid.is_some()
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
            self.sys.refresh_processes(ProcessesToUpdate::All, true);
            self.pid = self
                .sys
                .processes()
                .iter()
                .find(|(_, process)| {
                    process
                        .exe()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                        // Case-insensitive compare without lowercasing both
                        // sides — the old code allocated two strings per
                        // scan (one for the target, one per process).
                        .is_some_and(|n| n.eq_ignore_ascii_case(&self.exe_name))
                })
                .map(|(pid, _)| *pid);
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
