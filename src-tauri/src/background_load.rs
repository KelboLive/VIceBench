//! Background-load sampler: captures CPU/RAM from all processes except the
//! game and ViceBench itself, so a run can be flagged as `contaminated` when
//! background processes are competing for resources.
//!
//! This is the "contaminated-run detection" from VIrage's reproducibility
//! discipline (Phase 4b of the port-agnostic plan). A contaminated run's
//! stats are unreliable (the game is competing for resources), so the run
//! should be flagged and excluded from strict comparisons (A/B eligibility,
//! drift verdict) or at least surfaced prominently.
//!
//! The sampler enumerates all processes at a lower rate than the telemetry
//! loop (20 Hz) — background-load sampling is expensive, and contamination
//! is a slow-moving signal (a background process doesn't start/stop every
//! 50 ms). The default rate is 2 Hz (once per 500 ms), matching the detached
//! scan interval in `process_util.rs`.

use std::time::{Duration, Instant};

use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

/// How often the background-load sampler refreshes the process list. The
/// telemetry loop polls at 20 Hz, but enumerating every process is the
/// expensive part — contamination is a slow-moving signal, so 2 Hz is enough.
const BACKGROUND_SCAN_INTERVAL: Duration = Duration::from_millis(500);

/// A snapshot of background load, taken at one instant.
#[derive(Clone, Copy, Debug, Default)]
pub struct BackgroundSample {
    /// Sum of CPU usage across all background processes (percent of one core,
    /// can exceed 100% on multiple cores).
    pub cpu_percent: f32,
    /// Sum of resident working set across all background processes (MB).
    pub ram_mb: f64,
}

/// Accumulated background-load stats over a run.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct BackgroundStats {
    /// Average background CPU usage across all samples.
    pub avg_cpu_percent: f32,
    /// Peak background CPU usage across all samples.
    pub peak_cpu_percent: f32,
    /// Average background RAM usage across all samples.
    pub avg_ram_mb: f64,
    /// Peak background RAM usage across all samples.
    pub peak_ram_mb: f64,
    /// Number of samples captured.
    pub sample_count: u32,
}

/// Watches background load: CPU/RAM from all processes except the game and
/// ViceBench itself.
pub struct BackgroundWatch {
    sys: System,
    /// The game's executable name (case-insensitive), excluded from the sum.
    game_exe: String,
    /// ViceBench's own executable name (case-insensitive), excluded from the sum.
    self_exe: String,
    /// When the last full process enumeration happened.
    last_scan: Option<Instant>,
    /// Accumulated samples for the BackgroundStats.
    samples: Vec<BackgroundSample>,
}

impl BackgroundWatch {
    pub fn new(game_exe: impl Into<String>, self_exe: impl Into<String>) -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_all();
        Self {
            sys,
            game_exe: game_exe.into(),
            self_exe: self_exe.into(),
            last_scan: None,
            samples: Vec::new(),
        }
    }

    /// Sets the game's executable name (case-insensitive).
    pub fn set_game_exe(&mut self, game_exe: impl Into<String>) {
        self.game_exe = game_exe.into();
        self.last_scan = None; // Force a rescan on the next poll.
    }

    /// Polls the background load. Returns `None` if the scan interval hasn't
    /// elapsed yet (the caller should poll again later).
    pub fn poll(&mut self) -> Option<BackgroundSample> {
        if self
            .last_scan
            .is_some_and(|at| at.elapsed() < BACKGROUND_SCAN_INTERVAL)
        {
            return None; // Too soon; wait for the next poll.
        }

        self.last_scan = Some(Instant::now());
        self.sys.refresh_processes(ProcessesToUpdate::All, true);

        // Collect the PIDs of background processes first (to avoid borrowing
        // `self.sys` immutably in the loop and then mutating it).
        let background_pids: Vec<Pid> = self
            .sys
            .processes()
            .iter()
            .filter(|(_, process)| {
                let exe_name = process
                    .exe()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str());
                if let Some(name) = exe_name {
                    return !name.eq_ignore_ascii_case(&self.game_exe)
                        && !name.eq_ignore_ascii_case(&self.self_exe);
                }
                true // Include processes with no exe name.
            })
            .map(|(pid, _)| *pid)
            .collect();

        let mut cpu_sum = 0.0;
        let mut ram_sum = 0.0;

        // Refresh CPU/memory for each background process.
        for pid in background_pids {
            self.sys.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[pid]),
                true,
                ProcessRefreshKind::nothing().with_cpu().with_memory(),
            );
            if let Some(process) = self.sys.process(pid) {
                cpu_sum += process.cpu_usage();
                ram_sum += process.memory() as f64 / (1024.0 * 1024.0);
            }
        }

        let sample = BackgroundSample {
            cpu_percent: cpu_sum,
            ram_mb: ram_sum,
        };
        self.samples.push(sample);
        Some(sample)
    }

    /// Computes the accumulated BackgroundStats from all samples.
    pub fn stats(&self) -> BackgroundStats {
        if self.samples.is_empty() {
            return BackgroundStats::default();
        }

        let sample_count = self.samples.len() as u32;
        let avg_cpu_percent =
            self.samples.iter().map(|s| s.cpu_percent).sum::<f32>() / sample_count as f32;
        let peak_cpu_percent = self
            .samples
            .iter()
            .map(|s| s.cpu_percent)
            .fold(0.0, f32::max);
        let avg_ram_mb = self.samples.iter().map(|s| s.ram_mb).sum::<f64>() / sample_count as f64;
        let peak_ram_mb = self.samples.iter().map(|s| s.ram_mb).fold(0.0, f64::max);

        BackgroundStats {
            avg_cpu_percent,
            peak_cpu_percent,
            avg_ram_mb,
            peak_ram_mb,
            sample_count,
        }
    }

    /// Clears the accumulated samples (called at run start).
    pub fn reset(&mut self) {
        self.samples.clear();
    }
}

/// Contamination threshold: a run is `contaminated` when background load
/// exceeds this threshold. The threshold is a heuristic; it should be
/// configurable (App settings) or derived from the run's own noise floor.
///
/// Default: 20% avg background CPU or 50% peak background CPU.
pub const CONTAMINATION_THRESHOLD_AVG_CPU: f32 = 20.0;
pub const CONTAMINATION_THRESHOLD_PEAK_CPU: f32 = 50.0;

/// Determines whether a run is contaminated based on its background stats.
pub fn is_contaminated(stats: &BackgroundStats) -> bool {
    stats.avg_cpu_percent > CONTAMINATION_THRESHOLD_AVG_CPU
        || stats.peak_cpu_percent > CONTAMINATION_THRESHOLD_PEAK_CPU
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_stats_empty_is_default() {
        let watch = BackgroundWatch::new("game.exe", "vicebench.exe");
        let stats = watch.stats();
        assert_eq!(stats.sample_count, 0);
        assert_eq!(stats.avg_cpu_percent, 0.0);
        assert_eq!(stats.peak_cpu_percent, 0.0);
    }

    #[test]
    fn contamination_threshold_is_consistent() {
        let clean = BackgroundStats {
            avg_cpu_percent: 10.0,
            peak_cpu_percent: 30.0,
            avg_ram_mb: 1000.0,
            peak_ram_mb: 2000.0,
            sample_count: 10,
        };
        assert!(!is_contaminated(&clean));

        let contaminated_avg = BackgroundStats {
            avg_cpu_percent: 25.0,
            peak_cpu_percent: 30.0,
            avg_ram_mb: 1000.0,
            peak_ram_mb: 2000.0,
            sample_count: 10,
        };
        assert!(is_contaminated(&contaminated_avg));

        let contaminated_peak = BackgroundStats {
            avg_cpu_percent: 10.0,
            peak_cpu_percent: 60.0,
            avg_ram_mb: 1000.0,
            peak_ram_mb: 2000.0,
            sample_count: 10,
        };
        assert!(is_contaminated(&contaminated_peak));
    }
}
