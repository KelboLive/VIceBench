//! Ties the process, VRAM and frame-time sources together into one
//! regularly-sampled stream, and flags stutters in that stream.

use serde::{Deserialize, Serialize};

use crate::{
    dxgi_vram::VramMonitor,
    presentmon::PresentMonSession,
    process_util::{ProcessWatch, SystemWatch},
    window_util,
};

/// One row of everything the dashboard and the run record care about,
/// taken at one instant. This is exactly what gets written to a run's
/// `samples.csv`, so adding a field here is a (minor, additive) change to
/// that file format too.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub t_ms: u64,
    pub fps: f64,
    pub frame_ms: f64,
    pub cpu_process_percent: f32,
    pub cpu_system_percent: f32,
    pub ram_process_mb: f64,
    pub ram_system_used_mb: f64,
    pub vram_used_mb: f64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Hitch {
    pub t_ms: u64,
    pub frame_ms: f64,
    /// How far over the rolling baseline this frame was, in milliseconds.
    pub over_baseline_ms: f64,
}

/// Where the frame-time numbers are coming from right now. Shown in the
/// dashboard so a reading is never mistaken for one it isn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrameSourceKind {
    /// The layer's own window-title suffix, polled a few times a second.
    /// Zero setup, but only as fine-grained as the engine's own log
    /// cadence (a handful of updates a second, not a true per-present
    /// trace).
    WindowCaption,
    /// Per-present timing from PresentMon, at the real present rate.
    PresentMon,
}

/// Rolling-median hitch detector: a frame counts as a hitch when it
/// exceeds the larger of an absolute floor (so a fast, perfectly smooth
/// 240 fps session doesn't get flagged by ordinary jitter) and a
/// multiple of the recent rolling median (so slower, heavier scenes are
/// judged against their own baseline rather than a fixed number).
pub struct HitchDetector {
    window: std::collections::VecDeque<f64>,
    window_len: usize,
    pub floor_ms: f64,
    pub multiplier: f64,
}

impl HitchDetector {
    pub fn new(floor_ms: f64, multiplier: f64) -> Self {
        Self { window: std::collections::VecDeque::with_capacity(128), window_len: 120, floor_ms, multiplier }
    }

    fn rolling_median(&self) -> Option<f64> {
        if self.window.is_empty() {
            return None;
        }
        let mut sorted: Vec<f64> = self.window.iter().copied().collect();
        sorted.sort_by(|a, b| a.total_cmp(b));
        Some(sorted[sorted.len() / 2])
    }

    /// Feeds one frame time and returns `Some(hitch)` if it qualifies.
    /// The frame itself is still added to the rolling window either way,
    /// so one hitch does not permanently bias the baseline upward.
    pub fn observe(&mut self, t_ms: u64, frame_ms: f64) -> Option<Hitch> {
        let threshold = self.rolling_median().map(|m| (m * self.multiplier).max(self.floor_ms));
        let hitch = threshold.filter(|&t| frame_ms > t).map(|t| Hitch { t_ms, frame_ms, over_baseline_ms: frame_ms - t });
        self.window.push_back(frame_ms);
        if self.window.len() > self.window_len {
            self.window.pop_front();
        }
        hitch
    }
}

enum FrameSource {
    Caption { hwnd: isize },
    PresentMon(PresentMonSession),
}

/// Drives process discovery, VRAM, and frame timing together. Call
/// [`Monitor::poll`] on a steady cadence (the dashboard polls every time
/// it repaints, throttled to ~20 Hz by `min_interval_ms`).
pub struct Monitor {
    process: ProcessWatch,
    system: SystemWatch,
    vram: Option<VramMonitor>,
    frame_source: Option<FrameSource>,
    presentmon_exe: Option<std::path::PathBuf>,
    presentmon_command_template: String,
    /// The live-stats marker of the layer in effect, so the caption
    /// parser knows which suffix to look for (see
    /// [`crate::Runner::caption_marker`]).
    caption_marker: String,
    /// One-shot: latched when the live PresentMon child process exits
    /// mid-run (see [`PresentMonSession::take_child_exited`]); taken by
    /// [`Self::take_presentmon_child_exited`] so `App::poll_monitor` can
    /// warn about it exactly once instead of the run silently ending with
    /// no frame data.
    presentmon_child_exited: bool,
    start: std::time::Instant,
    min_interval: std::time::Duration,
    last_sample_at: std::time::Instant,
}

impl Monitor {
    pub fn new(exe_name: impl Into<String>, caption_marker: impl Into<String>) -> Self {
        let now = std::time::Instant::now();
        Self {
            process: ProcessWatch::new(exe_name),
            system: SystemWatch::new(),
            vram: VramMonitor::open_default().ok(),
            frame_source: None,
            presentmon_exe: None,
            presentmon_command_template: default_presentmon_template(),
            caption_marker: caption_marker.into(),
            presentmon_child_exited: false,
            start: now,
            min_interval: std::time::Duration::from_millis(50),
            last_sample_at: now - std::time::Duration::from_secs(1),
        }
    }

    pub fn set_caption_marker(&mut self, marker: impl Into<String>) {
        self.caption_marker = marker.into();
    }

    pub fn set_exe_name(&mut self, exe_name: impl Into<String>) {
        self.process.set_exe_name(exe_name);
    }

    pub fn set_vram_adapter(&mut self, index: u32) {
        self.vram = crate::dxgi_vram::VramMonitor::open(index).ok();
    }

    /// Updates the PresentMon executable and command template. Deliberately
    /// does NOT reset `frame_source`: a live session keeps running with the
    /// settings it was started with, and resetting mid-attach would kill it
    /// (dropping its buffered rows and its CSV) and respawn against the same
    /// pid for no benefit — or, with PresentMon unconfigured, fall back to
    /// window captions mid-run. New settings take effect on the next attach.
    pub fn set_presentmon(&mut self, exe: Option<std::path::PathBuf>, template: String) {
        self.presentmon_exe = exe;
        self.presentmon_command_template = template;
    }

    /// Takes the one-shot "the PresentMon process exited mid-run" flag —
    /// `true` exactly once, so `App::poll_monitor` can warn about it a single
    /// time instead of the run silently ending with no frame data.
    pub fn take_presentmon_child_exited(&mut self) -> bool {
        std::mem::take(&mut self.presentmon_child_exited)
    }

    pub fn is_attached(&self) -> bool {
        self.process.is_attached()
    }

    pub fn pid(&self) -> Option<u32> {
        self.process.pid()
    }

    pub fn exe_path(&self) -> Option<std::path::PathBuf> {
        self.process.exe_path()
    }

    /// `true` once PresentMon's own CSV header has been read and it turned
    /// out not to include a usable frame-time column — every row since is
    /// being silently skipped (see `PresentMonSession::poll`), so a run can
    /// end with zero samples and no other clue why. Surfaced by
    /// `App::stop_benchmark` as a specific diagnosis instead of a generic
    /// "no frame data was captured".
    pub fn frame_time_column_missing(&self) -> bool {
        matches!(&self.frame_source, Some(FrameSource::PresentMon(s)) if s.frame_time_column_found() == Some(false))
    }

    pub fn frame_source_kind(&self) -> Option<FrameSourceKind> {
        match self.frame_source {
            Some(FrameSource::Caption { .. }) => Some(FrameSourceKind::WindowCaption),
            Some(FrameSource::PresentMon(_)) => Some(FrameSourceKind::PresentMon),
            None => None,
        }
    }

    /// Call once attached, before the first [`Self::poll`] of a benchmark
    /// run, to pick (and start, for PresentMon) the frame-time source.
    fn ensure_frame_source(&mut self) {
        if self.frame_source.is_some() {
            return;
        }
        let Some(pid) = self.process.pid() else { return };
        if let Some(exe) = &self.presentmon_exe
            && let Ok(session) = PresentMonSession::start(exe, &self.presentmon_command_template, pid)
        {
            self.frame_source = Some(FrameSource::PresentMon(session));
            return;
        }
        if let Some(hwnd) = window_util::find_window_for_pid(pid) {
            self.frame_source = Some(FrameSource::Caption { hwnd });
        }
    }

    /// Returns every new [`Snapshot`] since the last call (usually zero
    /// or one with the window-caption source, possibly several at once
    /// right after a PresentMon flush). Returns nothing while no target
    /// process is attached.
    pub fn poll(&mut self) -> Vec<Snapshot> {
        if self.last_sample_at.elapsed() < self.min_interval {
            return Vec::new();
        }
        self.last_sample_at = std::time::Instant::now();

        let Some(process_sample) = self.process.poll() else {
            self.frame_source = None;
            return Vec::new();
        };
        self.ensure_frame_source();
        let system_sample = self.system.poll();
        let vram_mb = self.vram.as_ref().and_then(|v| v.poll().ok()).map(|v| v.used_mb).unwrap_or(0.0);
        let t_ms = self.start.elapsed().as_millis() as u64;

        let mut rows = Vec::new();
        match &mut self.frame_source {
            Some(FrameSource::PresentMon(session)) => {
                for sample in session.poll() {
                    rows.push(Snapshot {
                        t_ms,
                        fps: 1000.0 / sample.frame_ms.max(0.001),
                        frame_ms: sample.frame_ms,
                        cpu_process_percent: process_sample.cpu_percent,
                        cpu_system_percent: system_sample.cpu_percent,
                        ram_process_mb: process_sample.ram_mb,
                        ram_system_used_mb: system_sample.ram_used_mb,
                        vram_used_mb: vram_mb,
                    });
                }
                // The child may have died during this poll's read; latch the
                // one-shot flag for `take_presentmon_child_exited`.
                if session.take_child_exited() {
                    self.presentmon_child_exited = true;
                }
            }
            Some(FrameSource::Caption { hwnd }) => {
                // Only emit a snapshot when the caption was actually
                // parsed fresh this poll. A frozen/stale title (game
                // paused, alt-tabbed, layer stopped updating) must NOT
                // re-emit old numbers as brand-new samples.
                if let Some(title) = window_util::window_title(*hwnd)
                    && let Some((fps, frame_ms)) = window_util::parse_caption_stats(&title, &self.caption_marker)
                {
                    rows.push(Snapshot {
                        t_ms,
                        fps,
                        frame_ms,
                        cpu_process_percent: process_sample.cpu_percent,
                        cpu_system_percent: system_sample.cpu_percent,
                        ram_process_mb: process_sample.ram_mb,
                        ram_system_used_mb: system_sample.ram_used_mb,
                        vram_used_mb: vram_mb,
                    });
                }
            }
            None => {}
        }
        rows
    }
}

pub fn default_presentmon_template() -> String {
    // PresentMon 2.x's console build. If you're on PresentMon 1.x, change
    // this to the older single-dash flags (see App Settings' help text).
    r#""{exe}" --process_id {pid} --output_file "{out}" --terminate_on_proc_exit --stop_existing_session"#.to_string()
}
