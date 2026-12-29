//! Ties the process, VRAM and frame-time sources together into one
//! regularly-sampled stream, and flags stutters in that stream.

use serde::{Deserialize, Serialize};

use crate::{
    dxgi_vram::VramMonitor,
    gpu_telemetry::{GpuTelemetry, GpuTelemetryMonitor},
    presentmon::PresentMonSession,
    process_util::{ProcessWatch, SystemWatch},
    window_util,
};

// Test-only seam: real DXGI opens can't be forced to fail from a unit test
// (there's no mock adapter), so a thread-local override lets
// `vram_unavailable_is_reported_when_opening_fails` simulate the failure
// deterministically without touching any other, concurrently-running
// test's VRAM opens (thread-local rather than a shared static/global flag).
#[cfg(test)]
thread_local! {
    static FORCE_VRAM_OPEN_FAILURE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn force_vram_open_failure_for_test(force: bool) {
    FORCE_VRAM_OPEN_FAILURE.with(|f| f.set(force));
}

fn try_open_default_vram() -> Option<VramMonitor> {
    #[cfg(test)]
    if FORCE_VRAM_OPEN_FAILURE.with(|f| f.get()) {
        return None;
    }
    VramMonitor::open_default().ok()
}

fn try_open_vram(index: u32) -> Option<VramMonitor> {
    #[cfg(test)]
    if FORCE_VRAM_OPEN_FAILURE.with(|f| f.get()) {
        return None;
    }
    VramMonitor::open(index).ok()
}

/// Opens the NVIDIA GPU telemetry monitor (see [`crate::gpu_telemetry`]),
/// reconciled against `vram`'s DXGI adapter (by PCI vendor/device ID) when a
/// VRAM monitor is open, so GPU utilization/power/clock/temp telemetry comes
/// from the same physical card VRAM monitoring is using instead of whatever
/// NVML enumerates as device 0. Falls back to the bare default open when no
/// VRAM monitor is open (no DXGI adapter to reconcile against). `None` on
/// any non-NVIDIA machine or NVML init failure either way — every tick's
/// [`GpuTelemetry`] then reports all fields unavailable instead of failing
/// the run. No test-only force-failure seam: unlike VRAM (`DXGI_ERROR_NOT_FOUND`
/// on a bogus index, deterministic on any machine), there's no way to force
/// an NVML failure without real hardware either way, so the degrade path here
/// is exercised by `GpuTelemetryMonitor`'s own tests instead.
fn try_open_default_gpu_telemetry(vram: Option<&VramMonitor>) -> Option<GpuTelemetryMonitor> {
    match vram {
        Some(vram) => {
            GpuTelemetryMonitor::open_reconciled(vram.info.vendor_id, vram.info.device_id)
        }
        None => GpuTelemetryMonitor::open_default(),
    }
}

/// One row of everything the dashboard and the run record care about,
/// taken at one instant. `samples.csv` writes it flattened through
/// [`SnapshotRow`] (the csv writer needs one flat column per field and
/// can't serialize a struct nested inside a struct), so adding a field
/// here is a (minor, additive) change to that file format too — and has
/// to be added to [`SnapshotRow`] as well.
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
    /// The driver's current budget for the local memory segment, in
    /// megabytes — what the dashboard's VRAM tile shows `vram_used_mb`
    /// against (e.g. "6.2 / 8.0 GB"). Shares `vram_valid`'s degrade
    /// contract: 0.0 and meaningless whenever that flag is `false`. `#[serde(default)]`
    /// so older `samples.csv` files (written before this field existed) still
    /// parse, with the budget simply absent.
    #[serde(default)]
    pub vram_budget_mb: f64,
    /// Whether this tick's `vram_used_mb` is a real reading. `false` when the
    /// VRAM monitor isn't open or this tick's poll failed — the value then
    /// degrades to 0.0. [`crate::run_record::Stats::compute`] excludes invalid
    /// samples from the VRAM avg/peak and stamps `vram_available` from them,
    /// so a run with VRAM polling down never persists 0.0 as if measured.
    /// `#[serde(default = ...)]` so older `samples.csv` files (written before
    /// this field existed, when VRAM monitoring was assumed healthy) still
    /// parse with every sample valid.
    #[serde(default = "vram_valid_default")]
    pub vram_valid: bool,
    /// NVIDIA-only GPU telemetry beyond VRAM (utilization/power/clocks/temp)
    /// — see [`crate::gpu_telemetry`]. Every field is independently `None`
    /// when unavailable (no NVIDIA GPU, no NVML, or that tick's query
    /// failed), so this never needs its own `_valid` flag the way VRAM does.
    /// `#[serde(default)]` so older `samples.csv` files (written before this
    /// field existed) still parse, with every reading unavailable.
    #[serde(default)]
    pub gpu: GpuTelemetry,
}

/// Older `samples.csv` files predate `vram_valid`; they were written when VRAM
/// monitoring was assumed healthy, so a missing column deserializes as valid.
fn vram_valid_default() -> bool {
    true
}

/// One `samples.csv` row: [`Snapshot`] with the nested `gpu` telemetry
/// flattened into `gpu_*` columns. The csv writer derives one column per
/// field and can't serialize a struct nested inside a struct, so save/load
/// convert through this row instead of writing [`Snapshot`] directly.
/// Column names are additive: files written before the `gpu_*` columns
/// existed still parse, with every reading unavailable — the same
/// degrade-to-`None` contract [`Snapshot::gpu`]'s `#[serde(default)]`
/// documents.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct SnapshotRow {
    pub t_ms: u64,
    pub fps: f64,
    pub frame_ms: f64,
    pub cpu_process_percent: f32,
    pub cpu_system_percent: f32,
    pub ram_process_mb: f64,
    pub ram_system_used_mb: f64,
    pub vram_used_mb: f64,
    #[serde(default)]
    pub vram_budget_mb: f64,
    #[serde(default = "vram_valid_default")]
    pub vram_valid: bool,
    #[serde(default)]
    pub gpu_util_percent: Option<f32>,
    #[serde(default)]
    pub gpu_power_watts: Option<f32>,
    #[serde(default)]
    pub gpu_core_clock_mhz: Option<u32>,
    #[serde(default)]
    pub gpu_mem_clock_mhz: Option<u32>,
    #[serde(default)]
    pub gpu_temp_c: Option<f32>,
}

impl From<&Snapshot> for SnapshotRow {
    fn from(s: &Snapshot) -> Self {
        Self {
            t_ms: s.t_ms,
            fps: s.fps,
            frame_ms: s.frame_ms,
            cpu_process_percent: s.cpu_process_percent,
            cpu_system_percent: s.cpu_system_percent,
            ram_process_mb: s.ram_process_mb,
            ram_system_used_mb: s.ram_system_used_mb,
            vram_used_mb: s.vram_used_mb,
            vram_budget_mb: s.vram_budget_mb,
            vram_valid: s.vram_valid,
            gpu_util_percent: s.gpu.util_percent,
            gpu_power_watts: s.gpu.power_watts,
            gpu_core_clock_mhz: s.gpu.core_clock_mhz,
            gpu_mem_clock_mhz: s.gpu.mem_clock_mhz,
            gpu_temp_c: s.gpu.temp_c,
        }
    }
}

impl From<SnapshotRow> for Snapshot {
    fn from(r: SnapshotRow) -> Self {
        Self {
            t_ms: r.t_ms,
            fps: r.fps,
            frame_ms: r.frame_ms,
            cpu_process_percent: r.cpu_process_percent,
            cpu_system_percent: r.cpu_system_percent,
            ram_process_mb: r.ram_process_mb,
            ram_system_used_mb: r.ram_system_used_mb,
            vram_used_mb: r.vram_used_mb,
            vram_budget_mb: r.vram_budget_mb,
            vram_valid: r.vram_valid,
            gpu: GpuTelemetry {
                util_percent: r.gpu_util_percent,
                power_watts: r.gpu_power_watts,
                core_clock_mhz: r.gpu_core_clock_mhz,
                mem_clock_mhz: r.gpu_mem_clock_mhz,
                temp_c: r.gpu_temp_c,
            },
        }
    }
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

/// What happened the one time PresentMon's child process was found to have
/// exited mid-run (see [`Monitor::handle_presentmon_death`]). Taken once by
/// [`Monitor::take_presentmon_recovery`] so `App::poll_monitor` can toast the
/// right explanation instead of a generic "exited unexpectedly" — a telemetry-
/// source change mid-run with no explanation would otherwise leave someone
/// reviewing the run's data confused about why its frame-time trace changes
/// character partway through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentMonRecovery {
    /// The process died mid-run; the one supervised restart this run gets
    /// succeeded, and high-resolution frame timing resumed (with a small gap
    /// for the samples lost between death and restart).
    Restarted,
    /// The process died mid-run and either the supervised restart failed to
    /// launch, or this run had already used its one restart — frame timing
    /// fell back to window-caption polling for the rest of the run instead of
    /// silently losing all subsequent frame-time data.
    FellBackToCaption,
    /// It runs but reports no frames, while the game's window title shows there
    /// are some: frame timing comes from the title until the game is restarted.
    Silent,
}

/// How long PresentMon may say nothing before the window's title is asked
/// whether the game is drawing at all.
const PRESENTMON_QUIET: std::time::Duration = std::time::Duration::from_secs(8);

/// How often GPU telemetry (NVML) is polled. Each poll is five GPU-driver
/// round-trips under the global lock, while the run is being measured — at the
/// 20 Hz tick cadence that's 100 questions a second to the graphics card,
/// mildly perturbing the very frame times being captured. GPU util/power/
/// clock/temp change slowly (the HUD renders at 10 Hz, a human perceives
/// ~2–4 Hz), so 2 Hz is far more than any consumer needs.
const GPU_TELEMETRY_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);

/// Throttles GPU-telemetry polling to [`GPU_TELEMETRY_INTERVAL`], carrying
/// the last reading between polls (sticky, like the dashboard's stat tiles
/// keep their last reading while idle). Peak run stats are preserved exactly
/// (every polled value still appears in the sample stream, possibly repeated);
/// the average becomes time-weighted.
///
/// The poll is passed as a closure so the cadence is unit-testable without
/// real NVML hardware — see [`GpuTelemetryThrottle::sample`]'s tests.
struct GpuTelemetryThrottle {
    interval: std::time::Duration,
    /// When the GPU was last polled; `None` means "poll on the next sample".
    last_poll: Option<std::time::Instant>,
    /// The last reading, carried between polls.
    last_value: GpuTelemetry,
}

impl GpuTelemetryThrottle {
    fn new(interval: std::time::Duration) -> Self {
        Self {
            interval,
            last_poll: None,
            last_value: GpuTelemetry::default(),
        }
    }

    /// This sample's GPU reading: poll (via `poll`) when the interval has
    /// elapsed since the last poll (or on the first sample), otherwise carry
    /// the last reading. `now` is passed in so tests can drive the cadence
    /// deterministically without sleeping.
    fn sample<F>(&mut self, now: std::time::Instant, mut poll: F) -> GpuTelemetry
    where
        F: FnMut() -> GpuTelemetry,
    {
        let due = self
            .last_poll
            .is_none_or(|at| now.duration_since(at) >= self.interval);
        if due {
            self.last_poll = Some(now);
            self.last_value = poll();
        }
        self.last_value
    }

    /// Forget the last poll and reading, so the next sample polls fresh. Called
    /// when the target process detaches, so a re-attach doesn't carry a stale
    /// reading across the gap.
    fn reset(&mut self) {
        self.last_poll = None;
        self.last_value = GpuTelemetry::default();
    }
}

/// Rolling-median hitch detector: a frame counts as a hitch when it
/// exceeds the larger of an absolute floor (so a fast, perfectly smooth
/// 240 fps session doesn't get flagged by ordinary jitter) and a
/// multiple of the recent rolling median (so slower, heavier scenes are
/// judged against their own baseline rather than a fixed number).
pub struct HitchDetector {
    window: std::collections::VecDeque<f64>,
    /// `window` kept sorted in the same `total_cmp` order the old full sort
    /// used, maintained incrementally so `rolling_median` reads one element
    /// instead of sorting all 120 frames on every `observe`.
    sorted: Vec<f64>,
    window_len: usize,
    pub floor_ms: f64,
    pub multiplier: f64,
}

impl HitchDetector {
    pub fn new(floor_ms: f64, multiplier: f64) -> Self {
        Self {
            window: std::collections::VecDeque::with_capacity(128),
            sorted: Vec::with_capacity(128),
            window_len: 120,
            floor_ms,
            multiplier,
        }
    }

    fn rolling_median(&self) -> Option<f64> {
        // Same pick as the old sorted copy: `sorted[len / 2]`, the
        // upper-middle element. An empty window has no median.
        self.sorted.get(self.sorted.len() / 2).copied()
    }

    /// Feeds one frame time and returns `Some(hitch)` if it qualifies.
    /// The frame itself is still added to the rolling window either way,
    /// so one hitch does not permanently bias the baseline upward.
    pub fn observe(&mut self, t_ms: u64, frame_ms: f64) -> Option<Hitch> {
        let threshold = self
            .rolling_median()
            .map(|m| (m * self.multiplier).max(self.floor_ms));
        let hitch = threshold.filter(|&t| frame_ms > t).map(|t| Hitch {
            t_ms,
            frame_ms,
            over_baseline_ms: frame_ms - t,
        });
        self.window.push_back(frame_ms);
        // Keep the sorted mirror in step: insert at the `total_cmp`
        // position. `total_cmp` reports Equal only for bitwise-identical
        // values, so where an equal value lands among its peers doesn't
        // matter — the element at `len / 2` is the same either way.
        match self.sorted.binary_search_by(|s| s.total_cmp(&frame_ms)) {
            Ok(i) | Err(i) => self.sorted.insert(i, frame_ms),
        }
        if self.window.len() > self.window_len
            && let Some(evicted) = self.window.pop_front()
        {
            match self.sorted.binary_search_by(|s| s.total_cmp(&evicted)) {
                Ok(i) => {
                    self.sorted.remove(i);
                }
                // Unreachable while the mirror invariant holds (every
                // `push_back` inserted here); rebuild rather than leave
                // a stale median behind if it ever doesn't.
                Err(_) => {
                    let mut rebuilt: Vec<f64> = self.window.iter().copied().collect();
                    rebuilt.sort_by(|a, b| a.total_cmp(b));
                    self.sorted = rebuilt;
                }
            }
        }
        hitch
    }
}

enum FrameSource {
    Caption { hwnd: isize },
    PresentMon(PresentMonSession),
}

/// Tracks the window title the caption source last read, so a frozen title
/// (game paused, alt-tabbed, layer stopped updating its caption) is not
/// re-emitted as fresh samples (M3). The title is the layer's own per-frame
/// signal: an unchanged title means no new frame data arrived, and emitting
/// it again would fabricate samples — a 30s pause would add ~600 fake rows.
#[derive(Default)]
struct CaptionTracker {
    last_title: Option<String>,
}

impl CaptionTracker {
    /// Reads `title` and returns the parsed `(fps, frame_ms)` when it is
    /// fresh and carries the layer's stats. Every title read is remembered —
    /// even one without parseable stats — so a title that changes to a
    /// non-stats form and back counts as fresh again, while a frozen title
    /// stays suppressed until it actually changes.
    fn sample(&mut self, title: &str, marker: &str) -> Option<(f64, f64)> {
        if self.last_title.as_deref() == Some(title) {
            return None;
        }
        self.last_title = Some(title.to_string());
        window_util::parse_caption_stats(title, marker)
    }

    /// Forgets the remembered title. A freshly (re-)found window source gets
    /// a fresh title to compare against, and a detached process must not leak
    /// its last title into the next attach.
    fn reset(&mut self) {
        self.last_title = None;
    }
}

/// Drives process discovery, VRAM, and frame timing together. Call
/// [`Monitor::poll`] on a steady cadence (the dashboard polls every time
/// it repaints, throttled to ~20 Hz by `min_interval_ms`).
pub struct Monitor {
    process: ProcessWatch,
    system: SystemWatch,
    vram: Option<VramMonitor>,
    /// NVIDIA-only GPU telemetry beyond VRAM — see [`crate::gpu_telemetry`].
    /// Opened once alongside `vram` (best-effort; `None` on any non-NVIDIA
    /// machine). Polled through [`Self::gpu_throttle`] at [`GPU_TELEMETRY_INTERVAL`]
    /// rather than every tick, so the run isn't perturbed by 100 NVML
    /// questions a second. No `_unavailable` one-shot latch like `vram`'s:
    /// every field already degrades to `None` on its own, so there's no
    /// plausible-looking-zero failure mode to warn about.
    gpu: Option<GpuTelemetryMonitor>,
    /// Throttles [`Self::gpu`] polling and carries the last reading between
    /// polls (see [`GpuTelemetryThrottle`]).
    gpu_throttle: GpuTelemetryThrottle,
    /// The live-stats marker of the layer in effect, so the caption
    /// parser knows which suffix to look for (see
    /// [`crate::LayerId::caption_marker`]).
    caption_marker: String,
    frame_source: Option<FrameSource>,
    presentmon_exe: Option<std::path::PathBuf>,
    presentmon_command_template: String,
    /// One-shot: latched when the live PresentMon child process exits
    /// mid-run and [`Self::handle_presentmon_death`] has decided what to do
    /// about it; taken by [`Self::take_presentmon_recovery`] so
    /// `App::poll_monitor` can warn about it exactly once instead of the run
    /// silently ending with no frame data.
    presentmon_recovery: Option<PresentMonRecovery>,
    /// `true` once this attach has used its one supervised PresentMon
    /// restart (see [`Self::handle_presentmon_death`]) — a process that keeps
    /// dying falls back to window-caption timing instead of being restarted
    /// forever. Cleared when the target process detaches, so the next attach
    /// gets its own restart.
    presentmon_restart_used: bool,
    /// How often another session of its name was in the way. See
    /// [`Self::handle_presentmon_death`].
    presentmon_name_taken: u8,
    /// When PresentMon last reported a frame, or started.
    presentmon_heard_at: std::time::Instant,
    /// Whether this start of it reported any.
    presentmon_has_frames: bool,
    /// The window's title changed its numbers this often since then.
    frames_missed: u32,
    /// `true` once this attach has fallen back to window-caption timing
    /// after a mid-run PresentMon death (restart failed, or already used).
    /// Stops [`Self::ensure_frame_source`] from trying to restart PresentMon
    /// again just because the caption window hasn't been found yet on a
    /// given tick — once disabled, only the caption source is retried for
    /// the rest of this attach. Cleared on detach.
    presentmon_disabled_for_run: bool,
    /// One-shot: latched when the VRAM monitor fails to open (a bad adapter
    /// index, DXGI unavailable, driver hiccup); taken by
    /// [`Self::take_vram_unavailable`] so `App::poll_monitor` can warn about
    /// it exactly once instead of every sample silently carrying 0.0 VRAM.
    /// Cleared when a later [`Self::set_vram_adapter`] opens successfully.
    vram_unavailable: bool,
    /// Edge-trigger latch for the error log: `true` once a per-tick VRAM
    /// *poll* failure has been recorded, so a persistently failing poll
    /// doesn't log every tick. Cleared on the next successful poll.
    vram_poll_failed: bool,
    /// Edge-trigger latch for the error log: `true` once a PresentMon start
    /// failure has been recorded for this attach, so the per-tick retry
    /// doesn't log every tick. Cleared when the target process detaches,
    /// so the next attach can log again.
    presentmon_start_logged: bool,
    /// The window title the caption source last read, so a frozen title
    /// (game paused, alt-tabbed, layer stopped updating) is not re-emitted as
    /// a fresh sample (M3). See [`CaptionTracker`].
    caption_tracker: CaptionTracker,
    /// One-shot: latched when the caption source's window handle went stale
    /// (the game recreated its window) and the source was re-found; taken by
    /// [`Self::take_caption_window_recovered`] so `App::poll_monitor` can warn
    /// about the gap in frame timing exactly once (M4).
    caption_window_recovered: bool,
    start: std::time::Instant,
    min_interval: std::time::Duration,
    last_sample_at: std::time::Instant,
    /// The newest timestamp given out.
    last_stamp: u64,
}

impl Monitor {
    pub fn new(exe_name: impl Into<String>, caption_marker: impl Into<String>) -> Self {
        let now = std::time::Instant::now();
        let vram = try_open_default_vram();
        let gpu = try_open_default_gpu_telemetry(vram.as_ref());
        Self {
            process: ProcessWatch::new(exe_name),
            system: SystemWatch::new(),
            vram_unavailable: vram.is_none(),
            vram_poll_failed: false,
            presentmon_start_logged: false,
            vram,
            gpu,
            gpu_throttle: GpuTelemetryThrottle::new(GPU_TELEMETRY_INTERVAL),
            frame_source: None,
            presentmon_exe: None,
            presentmon_command_template: default_presentmon_template(),
            caption_marker: caption_marker.into(),
            presentmon_recovery: None,
            presentmon_restart_used: false,
            presentmon_name_taken: 0,
            presentmon_heard_at: std::time::Instant::now(),
            presentmon_has_frames: false,
            frames_missed: 0,
            presentmon_disabled_for_run: false,
            caption_tracker: CaptionTracker::default(),
            caption_window_recovered: false,
            start: now,
            min_interval: std::time::Duration::from_millis(50),
            last_sample_at: now - std::time::Duration::from_secs(1),
            last_stamp: 0,
        }
    }

    pub fn set_caption_marker(&mut self, marker: impl Into<String>) {
        self.caption_marker = marker.into();
    }

    pub fn set_exe_name(&mut self, exe_name: impl Into<String>) {
        self.process.set_exe_name(exe_name);
    }

    /// Test-only seam: the watched exe name and caption marker, so tests can
    /// assert a scene-layer run pointed the watcher at the scene's layer and
    /// restored the layer in effect afterwards.
    #[cfg(test)]
    pub(crate) fn exe_name(&self) -> &str {
        self.process.exe_name()
    }

    /// Test-only seam: see [`Self::exe_name`] (caption marker half).
    #[cfg(test)]
    pub(crate) fn caption_marker(&self) -> &str {
        &self.caption_marker
    }

    pub fn set_vram_adapter(&mut self, index: u32) {
        self.vram = try_open_vram(index);
        self.vram_unavailable = self.vram.is_none();
        // Re-reconcile GPU telemetry against the newly-selected adapter too
        // — otherwise switching the VRAM adapter in App Settings would leave
        // utilization/power/clock/temp still reporting the old card.
        self.gpu = try_open_default_gpu_telemetry(self.vram.as_ref());
    }

    /// `true` once VRAM monitoring failed to open -- the dashboard then
    /// shows "VRAM monitoring unavailable" instead of a silent 0 MB.
    pub fn vram_unavailable(&self) -> bool {
        self.vram_unavailable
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

    /// Takes the one-shot "PresentMon died mid-run" recovery outcome — set
    /// exactly once per death, so `App::poll_monitor` can warn about it a
    /// single time instead of the run silently ending with no frame data.
    pub fn take_presentmon_recovery(&mut self) -> Option<PresentMonRecovery> {
        self.presentmon_recovery.take()
    }

    /// `true` while a live VRAM monitor is attached. Run stats no longer stamp
    /// availability from this: [`crate::run_record::Stats::compute`] derives it
    /// per-sample (a poll that failed marks its sample invalid), so a monitor
    /// that opens but then fails mid-run isn't persisted as if it measured.
    /// Test-only: production reads per-sample availability instead; the two
    /// VRAM-latch tests assert against this.
    #[cfg(test)]
    pub fn vram_available(&self) -> bool {
        self.vram.is_some()
    }

    /// Takes the one-shot "the VRAM monitor failed to open" flag — `true`
    /// exactly once, so `App::poll_monitor` can warn a single time instead of
    /// every sample silently carrying 0.0 VRAM as if it were measured.
    pub fn take_vram_unavailable(&mut self) -> bool {
        std::mem::take(&mut self.vram_unavailable)
    }

    /// Takes the one-shot "the caption source's window handle went stale and
    /// was re-found" flag — `true` exactly once, so `App::poll_monitor` can
    /// warn about the gap in frame timing a window recreation caused (M4)
    /// instead of the run silently ending with no caption data.
    pub fn take_caption_window_recovered(&mut self) -> bool {
        std::mem::take(&mut self.caption_window_recovered)
    }

    pub fn is_attached(&self) -> bool {
        self.process.is_attached()
    }

    /// Test-only seam: flips attached state without a live target, so the
    /// run lifecycle (creator-settings relaunch/restore) can be driven
    /// deterministically in unit tests.
    #[cfg(test)]
    pub(crate) fn set_attached_for_test(&mut self, attached: bool) {
        self.process.set_attached_for_test(attached);
    }

    /// Test-only seam: plants a caption source with a specific window handle,
    /// so a test can simulate the game recreating its window (a stale handle)
    /// without destroying a real one.
    #[cfg(test)]
    pub(crate) fn force_caption_source_for_test(&mut self, hwnd: isize) {
        self.frame_source = Some(FrameSource::Caption { hwnd });
    }

    /// Test-only seam: the caption source's window handle, if one is live, so
    /// a test can assert a stale handle was dropped/replaced.
    #[cfg(test)]
    pub(crate) fn frame_source_hwnd(&self) -> Option<isize> {
        match self.frame_source {
            Some(FrameSource::Caption { hwnd }) => Some(hwnd),
            _ => None,
        }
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

    /// Whether PresentMon has reported the game's frames since it was started for
    /// it. `None` while it isn't watching.
    pub fn presentmon_has_frames(&self) -> Option<bool> {
        match self.frame_source {
            Some(FrameSource::PresentMon(_)) => Some(self.presentmon_has_frames),
            _ => None,
        }
    }

    /// Whether this game's frame times were left to the window's title, because
    /// PresentMon couldn't do it.
    pub fn presentmon_gave_up(&self) -> bool {
        self.presentmon_disabled_for_run
    }

    /// Whether the graphics card's load, power and temperature can be read.
    pub fn reads_graphics_card(&self) -> bool {
        self.gpu.is_some()
    }

    /// Call once attached, before the first [`Self::poll`] of a benchmark
    /// run, to pick (and start, for PresentMon) the frame-time source.
    fn ensure_frame_source(&mut self) {
        // A caption source whose window handle went stale (the game recreated
        // its window — a resolution change, a layer restart) reads nothing and
        // silently produces no frame data. Re-find the window instead of
        // giving up: the handle is cheap to re-resolve from the pid, and the
        // one-shot flag lets the caller warn about the gap once (M4).
        if let Some(FrameSource::Caption { hwnd }) = self.frame_source
            && !window_util::is_window(hwnd)
        {
            self.frame_source = None;
            self.caption_window_recovered = true;
        }
        if self.frame_source.is_some() {
            return;
        }
        let Some(pid) = self.process.pid() else {
            return;
        };
        // Once a mid-run PresentMon death has fallen back to captions (see
        // `handle_presentmon_death`), don't let a tick where the caption
        // window just hasn't been found yet re-try PresentMon — that would
        // spend more than the one supervised restart a run gets.
        if !self.presentmon_disabled_for_run
            && let Some(exe) = &self.presentmon_exe
        {
            match PresentMonSession::start(exe, &self.presentmon_command_template, pid) {
                Ok(session) => {
                    self.frame_source = Some(FrameSource::PresentMon(session));
                    self.heard_from_presentmon();
                    self.presentmon_has_frames = false;
                    return;
                }
                Err(e) => {
                    // Degraded but usable: the caption fallback below still
                    // gives frame timing. Log once per attach (the retry is
                    // per-tick while no source sticks), so the export shows
                    // why a run fell back to captions.
                    if !self.presentmon_start_logged {
                        self.presentmon_start_logged = true;
                        crate::error_log::record(
                            crate::error_log::LogLevel::Warn,
                            "metrics",
                            format!(
                                "PresentMon failed to start ({e}) — falling back to window-caption frame timing"
                            ),
                        );
                    }
                }
            }
        }
        if let Some(hwnd) = window_util::find_window_for_pid(pid) {
            self.frame_source = Some(FrameSource::Caption { hwnd });
            // A fresh source means a fresh title to compare against — the
            // previous source's last title must not suppress the first read.
            self.caption_tracker.reset();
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
            self.presentmon_start_logged = false;
            self.presentmon_restart_used = false;
            self.presentmon_name_taken = 0;
            self.presentmon_disabled_for_run = false;
            // The caption source is gone with the process; its last title and
            // any stale-handle latch must not leak into the next attach.
            self.caption_tracker.reset();
            self.caption_window_recovered = false;
            // Same discipline for the GPU reading: a re-attach polls fresh
            // instead of carrying a stale value across the gap.
            self.gpu_throttle.reset();
            return Vec::new();
        };
        self.ensure_frame_source();
        let system_sample = self.system.poll();
        // A poll failure degrades this tick's VRAM to 0.0 and marks the sample
        // invalid, so `Stats::compute` leaves it out of the run record's VRAM
        // stats instead of persisting the 0.0 as a measurement. Log the
        // transition into failure only — a persistently failing poll would
        // otherwise log every tick.
        let (vram_mb, vram_budget_mb, vram_valid) = match self.vram.as_ref().map(|v| v.poll()) {
            Some(Ok(v)) => {
                self.vram_poll_failed = false;
                (v.used_mb, v.budget_mb, true)
            }
            Some(Err(e)) => {
                if !self.vram_poll_failed {
                    self.vram_poll_failed = true;
                    crate::error_log::record(
                        crate::error_log::LogLevel::Warn,
                        "metrics",
                        format!("VRAM poll failed ({e}) — samples carry 0.0 MB until it recovers"),
                    );
                }
                (0.0, 0.0, false)
            }
            None => (0.0, 0.0, false),
        };
        // Every field degrades to `None` on its own (no monitor, or this
        // tick's query failed), so there's no analogous `_valid` flag to
        // track or log here — see `GpuTelemetry`'s doc comment. Polled at
        // [`GPU_TELEMETRY_INTERVAL`] (not every tick) and carried between
        // polls, so the run isn't perturbed by 100 NVML questions a second.
        let gpu = match self.gpu.as_ref() {
            Some(monitor) => self
                .gpu_throttle
                .sample(std::time::Instant::now(), || monitor.poll()),
            None => GpuTelemetry::default(),
        };
        let t_ms = self.start.elapsed().as_millis() as u64;

        let mut rows = Vec::new();
        let mut presentmon_died = false;
        let mut presentmon_spoke = false;
        match &mut self.frame_source {
            Some(FrameSource::PresentMon(session)) => {
                let samples = session.poll();
                presentmon_spoke = !samples.is_empty();
                // A single poll can flush several buffered PresentMon rows
                // at once; stamping all of them with this poll's `t_ms`
                // would collapse their real timing onto one instant.
                let frame_times: Vec<f64> = samples.iter().map(|s| s.frame_ms).collect();
                // Never before the last one: they're one timeline, and a flush
                // that comes late would otherwise overlap the one before.
                let mut stamped = stamp_batch_times(&frame_times, t_ms);
                for at in &mut stamped {
                    *at = (*at).max(self.last_stamp);
                }
                self.last_stamp = stamped.last().copied().unwrap_or(self.last_stamp);
                for (sample, t_ms) in samples.into_iter().zip(stamped) {
                    rows.push(Snapshot {
                        t_ms,
                        fps: 1000.0 / sample.frame_ms.max(0.001),
                        frame_ms: sample.frame_ms,
                        cpu_process_percent: process_sample.cpu_percent,
                        cpu_system_percent: system_sample.cpu_percent,
                        ram_process_mb: process_sample.ram_mb,
                        ram_system_used_mb: system_sample.ram_used_mb,
                        vram_used_mb: vram_mb,
                        vram_budget_mb,
                        vram_valid,
                        gpu,
                    });
                }
                // The child may have died during this poll's read; handled
                // below, once `frame_source` isn't borrowed any more.
                presentmon_died = session.take_child_exited();
            }
            Some(FrameSource::Caption { hwnd }) => {
                // Only emit a snapshot when the caption actually CHANGED this
                // poll (see [`CaptionTracker`]): a frozen/stale title (game
                // paused, alt-tabbed, layer stopped updating) must NOT re-emit
                // its old numbers as brand-new samples — that fabricates ~600
                // fake samples per 30s pause (M3).
                if let Some(title) = window_util::window_title(*hwnd)
                    && let Some((fps, frame_ms)) =
                        self.caption_tracker.sample(&title, &self.caption_marker)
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
                        vram_budget_mb,
                        vram_valid,
                        gpu,
                    });
                }
            }
            None => {}
        }
        if let Some(pid) = self.process.pid() {
            if presentmon_died {
                self.handle_presentmon_death(pid);
            } else if presentmon_spoke {
                self.heard_from_presentmon();
                self.presentmon_has_frames = true;
            } else {
                self.check_silent_presentmon(pid);
            }
        }
        rows
    }

    fn heard_from_presentmon(&mut self) {
        self.presentmon_heard_at = std::time::Instant::now();
        self.frames_missed = 0;
        self.caption_tracker.reset();
    }

    /// PresentMon can run and report nothing: no permission to watch the game,
    /// or a version whose output this can't read. A paused or loading game looks
    /// the same, so the window's title decides: it only changes with new frames.
    fn check_silent_presentmon(&mut self, pid: u32) {
        if !matches!(self.frame_source, Some(FrameSource::PresentMon(_)))
            || self.presentmon_heard_at.elapsed() < PRESENTMON_QUIET
        {
            return;
        }
        let Some(hwnd) = window_util::find_window_for_pid(pid) else {
            return;
        };
        if window_util::window_title(hwnd)
            .and_then(|title| self.caption_tracker.sample(&title, &self.caption_marker))
            .is_some()
        {
            self.frames_missed += 1;
        }
        // The first is whatever the title happened to say already.
        if self.frames_missed < 3 {
            return;
        }
        let why = match &self.frame_source {
            Some(FrameSource::PresentMon(session)) => session.last_words(),
            _ => None,
        };
        crate::error_log::record(
            crate::error_log::LogLevel::Warn,
            "metrics",
            format!(
                "PresentMon runs but reports no frames — using window-caption frame timing instead. It said: {}",
                why.as_deref().unwrap_or("nothing")
            ),
        );
        self.presentmon_disabled_for_run = true;
        self.frame_source = Some(FrameSource::Caption { hwnd });
        self.caption_tracker.reset();
        self.presentmon_recovery = Some(PresentMonRecovery::Silent);
    }

    /// Called once `poll` notices the live PresentMon session's child process
    /// has exited mid-run (crashed, killed by antivirus, etc. — a start-time
    /// failure is handled separately by `ensure_frame_source`'s caption
    /// fallback). Tries exactly one supervised restart per attach: a fresh
    /// PresentMon process against the same pid and template, writing to a new
    /// temp CSV ([`PresentMonSession::start`] already gives every session its
    /// own nonce'd path). If that restart isn't available — this attach
    /// already used its one restart, or the relaunch itself fails to start —
    /// falls back to the window-caption source for the rest of the run rather
    /// than silently losing all subsequent frame-time data. Either outcome is
    /// recorded in the error log and latched in `presentmon_recovery` so
    /// `App::poll_monitor` can toast a specific, one-time explanation: someone
    /// reviewing a run's data should never be left wondering why its
    /// frame-time trace changes character partway through with no note of why.
    fn handle_presentmon_death(&mut self, pid: u32) {
        // It ends with the game, usually a moment before that's noticed here.
        if !crate::process_util::is_running(pid) {
            self.frame_source = None;
            crate::error_log::record(
                crate::error_log::LogLevel::Warn,
                "metrics",
                "The game closed.",
            );
            return;
        }
        if let Some(FrameSource::PresentMon(session)) = &self.frame_source
            && let Some(why) = session.last_words()
        {
            crate::error_log::record(
                crate::error_log::LogLevel::Warn,
                "metrics",
                format!("PresentMon exited. It said: {why}"),
            );
            // One left over from before still had the name. It's stopped by now,
            // and nothing was measured yet: no news for anybody.
            if why.contains("--session_name")
                && self.presentmon_name_taken < 3
                && let Some(exe) = self.presentmon_exe.clone()
                && let Ok(session) =
                    PresentMonSession::start(&exe, &self.presentmon_command_template, pid)
            {
                self.presentmon_name_taken += 1;
                self.frame_source = Some(FrameSource::PresentMon(session));
                self.heard_from_presentmon();
                return;
            }
        }
        let restart_result = if self.presentmon_restart_used {
            None
        } else {
            self.presentmon_restart_used = true;
            self.presentmon_exe
                .clone()
                .map(|exe| PresentMonSession::start(&exe, &self.presentmon_command_template, pid))
        };

        match restart_result {
            Some(Ok(session)) => {
                self.frame_source = Some(FrameSource::PresentMon(session));
                self.heard_from_presentmon();
                self.presentmon_recovery = Some(PresentMonRecovery::Restarted);
                crate::error_log::record(
                    crate::error_log::LogLevel::Warn,
                    "metrics",
                    "PresentMon exited mid-run — restarted it and resumed high-resolution frame timing",
                );
                return;
            }
            Some(Err(e)) => {
                crate::error_log::record(
                    crate::error_log::LogLevel::Warn,
                    "metrics",
                    format!(
                        "PresentMon exited mid-run and the supervised restart failed to launch ({e}) — falling back to window-caption frame timing for the rest of this run"
                    ),
                );
            }
            None => {
                crate::error_log::record(
                    crate::error_log::LogLevel::Warn,
                    "metrics",
                    "PresentMon exited mid-run again after an earlier restart this run — falling back to window-caption frame timing for the rest of this run",
                );
            }
        }
        // Fall back to window captions: this attach's one restart is used up
        // (or wasn't available), so stop spending further attempts on a
        // process that keeps dying.
        self.presentmon_disabled_for_run = true;
        self.frame_source =
            window_util::find_window_for_pid(pid).map(|hwnd| FrameSource::Caption { hwnd });
        // A fresh source means a fresh title to compare against — the dead
        // PresentMon source's absence of a "last title" state is moot, but
        // this matches `ensure_frame_source`'s own caption-(re)find contract.
        self.caption_tracker.reset();
        self.presentmon_recovery = Some(PresentMonRecovery::FellBackToCaption);
    }
}

/// Assigns each sample in one PresentMon poll batch its own timestamp
/// instead of collapsing the whole batch onto `latest_t_ms`: walks
/// backward from the newest sample (which gets `latest_t_ms` itself,
/// since that's "now") subtracting each sample's own `frame_ms` to land on
/// the one before it, so a flush of several buffered rows keeps its
/// intra-batch timing resolution instead of every row reporting the exact
/// same instant.
fn stamp_batch_times(frame_times_ms: &[f64], latest_t_ms: u64) -> Vec<u64> {
    let mut running_t_ms = latest_t_ms;
    let mut stamped = vec![0u64; frame_times_ms.len()];
    for (i, frame_ms) in frame_times_ms.iter().enumerate().rev() {
        stamped[i] = running_t_ms;
        running_t_ms = running_t_ms.saturating_sub(frame_ms.round() as u64);
    }
    stamped
}

pub fn default_presentmon_template() -> String {
    // PresentMon 2.x's console build. If you're on PresentMon 1.x, change
    // this to the older single-dash flags (see App Settings' help text).
    // Other tools use PresentMon too. Under its usual name, each of them stops
    // the one before.
    r#""{exe}" --process_id {pid} --session_name VIceBench --output_stdout --terminate_on_proc_exit --stop_existing_session"#
        .to_string()
}

/// The templates before [`default_presentmon_template`]'s, which saved settings
/// still carry. Nothing the first captures can be read while the game runs, and
/// the second has the name every other tool uses.
pub(crate) const OLD_PRESENTMON_TEMPLATES: [&str; 2] = [
    r#""{exe}" --process_id {pid} --output_file "{out}" --terminate_on_proc_exit --stop_existing_session"#,
    r#""{exe}" --process_id {pid} --output_stdout --terminate_on_proc_exit --stop_existing_session"#,
];

#[cfg(test)]
mod tests {
    use super::{
        CaptionTracker, FrameSourceKind, GPU_TELEMETRY_INTERVAL, GpuTelemetry,
        GpuTelemetryThrottle, HitchDetector, Monitor, PresentMonRecovery,
        force_vram_open_failure_for_test, stamp_batch_times,
    };

    /// A real, short-lived executable to stand in for a PresentMon process
    /// that dies almost immediately — see `presentmon::tests::test_shell_exe`
    /// for why the Windows command shell is a good stand-in here. `None`
    /// skips the mid-run-death tests on a machine with no shell to find
    /// (e.g. a non-Windows dev box).
    fn test_shell_exe() -> Option<std::path::PathBuf> {
        let path = std::path::PathBuf::from(std::env::var("COMSPEC").ok()?);
        path.is_file().then_some(path)
    }

    /// Polls `monitor` until a PresentMon recovery outcome is latched (or
    /// gives up after a few seconds) — the child's death and the resulting
    /// restart/fallback are detected asynchronously via `try_wait`, so the
    /// test has to poll rather than assert immediately.
    fn poll_until_recovery(monitor: &mut Monitor) -> Option<PresentMonRecovery> {
        for _ in 0..500 {
            monitor.poll();
            if let Some(recovery) = monitor.take_presentmon_recovery() {
                return Some(recovery);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        None
    }

    /// GPU telemetry is polled at [`GPU_TELEMETRY_INTERVAL`], not every tick:
    /// within the window the last reading is carried (no new NVML poll), and
    /// once the window elapses the next sample polls again. Driven with a fake
    /// poller and a passed-in `now`, so the cadence is pinned without real
    /// NVML hardware (which CI has none of) — the pre-fix code had no throttle
    /// at all, so this test does not even compile against it.
    #[test]
    fn gpu_telemetry_is_polled_at_the_throttle_interval_not_every_tick() {
        let mut throttle = GpuTelemetryThrottle::new(GPU_TELEMETRY_INTERVAL);
        let start = std::time::Instant::now();
        // `Cell` so the fake poller can bump the count while the test also
        // reads it between samples — a plain `u32` captured by `&mut` would
        // conflict with those reads.
        let polls = std::cell::Cell::new(0u32);
        let mut fake_poll = || {
            let n = polls.get() + 1;
            polls.set(n);
            GpuTelemetry {
                util_percent: Some(n as f32),
                ..GpuTelemetry::default()
            }
        };

        // First sample: polls (no reading carried yet).
        let first = throttle.sample(start, &mut fake_poll);
        assert_eq!(polls.get(), 1);
        assert_eq!(first.util_percent, Some(1.0));

        // 100 ms later — inside the 500 ms window: carries the last reading,
        // no new poll.
        let carried = throttle.sample(
            start + std::time::Duration::from_millis(100),
            &mut fake_poll,
        );
        assert_eq!(polls.get(), 1);
        assert_eq!(carried.util_percent, Some(1.0));

        // 600 ms after the start — past the window: polls again, fresh reading.
        let refreshed = throttle.sample(
            start + std::time::Duration::from_millis(600),
            &mut fake_poll,
        );
        assert_eq!(polls.get(), 2);
        assert_eq!(refreshed.util_percent, Some(2.0));

        // Reset (detach): the next sample polls fresh instead of carrying.
        throttle.reset();
        let after_reset = throttle.sample(
            start + std::time::Duration::from_millis(650),
            &mut fake_poll,
        );
        assert_eq!(polls.get(), 3);
        assert_eq!(after_reset.util_percent, Some(3.0));
    }

    /// A single poll can flush several buffered PresentMon rows at once;
    /// each must get its own backward-interpolated timestamp (newest =
    /// `latest_t_ms`, each earlier one `frame_ms` before the next) instead
    /// of every row in the batch reporting the identical instant.
    #[test]
    fn stamp_batch_times_spreads_a_batch_across_its_own_frame_times() {
        // Oldest first, as `session.poll()` returns them: three frames of
        // 10ms, 20ms, 16ms, flushed together at t=1000ms (the newest one).
        let stamped = stamp_batch_times(&[10.0, 20.0, 16.0], 1000);
        assert_eq!(stamped, vec![1000 - 20 - 16, 1000 - 16, 1000]);
    }

    #[test]
    fn stamp_batch_times_on_a_single_sample_is_just_latest_t_ms() {
        assert_eq!(stamp_batch_times(&[16.7], 500), vec![500]);
    }

    #[test]
    fn stamp_batch_times_on_an_empty_batch_is_empty() {
        assert!(stamp_batch_times(&[], 500).is_empty());
    }

    /// `saturating_sub` must stop at zero rather than underflowing/panicking
    /// when a batch's total frame time exceeds how long the monitor has
    /// been running (e.g. right after attach, with a backlog of samples).
    #[test]
    fn stamp_batch_times_saturates_instead_of_underflowing() {
        let stamped = stamp_batch_times(&[1000.0, 1000.0], 500);
        assert_eq!(stamped, vec![0, 500]);
    }

    /// A failed VRAM-monitor open must be surfaced, not silently degrade to
    /// "always 0 MB" with no explanation. Real DXGI can't be forced to fail
    /// from a unit test, so `force_vram_open_failure_for_test` is a
    /// thread-local seam standing in for "no usable adapter".
    #[test]
    fn vram_unavailable_is_reported_when_opening_fails() {
        force_vram_open_failure_for_test(true);
        let monitor = Monitor::new("vicebench-test.exe", "test");
        force_vram_open_failure_for_test(false);
        assert!(monitor.vram_unavailable());
    }

    /// A PresentMon start failure must reach the error log — before this it
    /// was swallowed by the caption fallback, leaving no way to see why a run
    /// used caption timing. The per-attach latch keeps the log at one entry
    /// even though the source retry is per-tick.
    #[test]
    fn a_presentmon_start_failure_is_logged_once_per_attach() {
        let dir = tempfile::tempdir().expect("tempdir");
        let _guard = crate::error_log::isolate_for_test(&dir);

        let mut monitor = Monitor::new("vicebench-test.exe", "test");
        // An exe that doesn't exist: the start fails deterministically.
        monitor.set_presentmon(
            Some(dir.path().join("no-such-presentmon.exe")),
            String::new(),
        );
        monitor.set_attached_for_test(true);

        // First poll: the start fails and is recorded. (The test process has
        // no window, so the caption fallback doesn't stick either — the
        // retry path is what the second poll exercises.)
        monitor.poll();
        let log = std::fs::read_to_string(dir.path().join("vicebench-error-log.txt"))
            .expect("the record must have landed");
        assert!(
            log.contains("PresentMon failed to start"),
            "unexpected log: {log}"
        );

        // Second poll past the throttle: the retry still fails, but the latch
        // keeps the log at one entry.
        std::thread::sleep(std::time::Duration::from_millis(60));
        monitor.poll();
        let log = std::fs::read_to_string(dir.path().join("vicebench-error-log.txt"))
            .expect("the log file must exist");
        assert_eq!(
            log.matches("PresentMon failed to start").count(),
            1,
            "the failure must be logged once per attach, not per tick: {log}"
        );
    }

    /// M3 regression: a frozen caption (game paused, alt-tabbed, layer stopped
    /// updating) must NOT be re-emitted as fresh samples. Before this, every
    /// poll re-parsed the same title and pushed a new Snapshot — a 30s pause
    /// fabricated ~600 fake samples.
    #[test]
    fn a_frozen_caption_is_not_re_emitted_as_fresh_samples() {
        let mut tracker = CaptionTracker::default();
        let title = "VODKA | larp 87.2 fps 11.4 ms/frame 412 draws/frame";
        // The first read is fresh: it emits.
        assert_eq!(tracker.sample(title, "| larp "), Some((87.2, 11.4)));
        // The same frozen title emits nothing, no matter how many polls.
        assert_eq!(tracker.sample(title, "| larp "), None);
        assert_eq!(tracker.sample(title, "| larp "), None);
    }

    /// A caption that actually changed carries new numbers and must emit them.
    #[test]
    fn a_changed_caption_emits_its_new_numbers() {
        let mut tracker = CaptionTracker::default();
        assert_eq!(
            tracker.sample(
                "VODKA | larp 87.2 fps 11.4 ms/frame 412 draws/frame",
                "| larp "
            ),
            Some((87.2, 11.4))
        );
        assert_eq!(
            tracker.sample(
                "VODKA | larp 60.0 fps 16.6 ms/frame 300 draws/frame",
                "| larp "
            ),
            Some((60.0, 16.6))
        );
    }

    /// A title that drops its stats (a loading screen) is remembered, so when
    /// stats come back the title differs from the remembered one and counts as
    /// fresh again — while the stats-less title itself emits nothing.
    #[test]
    fn a_title_without_stats_is_remembered_so_returning_to_stats_is_fresh() {
        let mut tracker = CaptionTracker::default();
        let stats = "VODKA | larp 87.2 fps 11.4 ms/frame 412 draws/frame";
        assert_eq!(tracker.sample(stats, "| larp "), Some((87.2, 11.4)));
        assert_eq!(tracker.sample("VODKA | loading...", "| larp "), None);
        assert_eq!(tracker.sample(stats, "| larp "), Some((87.2, 11.4)));
    }

    /// A freshly (re-)found window source resets the tracker so its first read
    /// is never suppressed by the previous source's last title.
    #[test]
    fn reset_lets_the_next_read_emit_again() {
        let mut tracker = CaptionTracker::default();
        let title = "VODKA | larp 87.2 fps 11.4 ms/frame 412 draws/frame";
        assert_eq!(tracker.sample(title, "| larp "), Some((87.2, 11.4)));
        tracker.reset();
        assert_eq!(tracker.sample(title, "| larp "), Some((87.2, 11.4)));
    }

    /// M4 regression: a stale caption window handle (the game recreated its
    /// window) must be detected and the source re-found, with a one-shot
    /// warning — before this the stale handle silently produced no frame data.
    #[test]
    fn a_stale_caption_window_handle_is_detected_and_recovered_once() {
        let mut monitor = Monitor::new("vicebench-test.exe", "test");
        monitor.set_attached_for_test(true);
        // Handle 0 is never a valid window: `is_window` reports it stale.
        monitor.force_caption_source_for_test(0);
        monitor.ensure_frame_source();
        // The stale handle is gone (dropped, or replaced by a re-found window).
        assert_ne!(monitor.frame_source_hwnd(), Some(0));
        // The recovery warning fires exactly once.
        assert!(monitor.take_caption_window_recovered());
        assert!(!monitor.take_caption_window_recovered());
    }

    /// Detaching must clear the caption source's remembered title and the
    /// stale-handle latch so neither leaks into the next attach.
    #[test]
    fn detaching_clears_the_caption_state() {
        let mut monitor = Monitor::new("vicebench-test.exe", "test");
        monitor.set_attached_for_test(true);
        monitor.force_caption_source_for_test(0);
        monitor.ensure_frame_source();
        assert!(monitor.take_caption_window_recovered());
        monitor.set_attached_for_test(false);
        assert!(monitor.poll().is_empty());
        assert!(!monitor.take_caption_window_recovered());
    }

    /// Nothing to judge against yet: the first frame never hitches.
    #[test]
    fn an_empty_window_has_no_median_and_no_hitch() {
        let mut detector = HitchDetector::new(50.0, 2.0);
        assert_eq!(detector.rolling_median(), None);
        assert!(
            detector.observe(0, 10.0).is_none(),
            "the first frame has no baseline to exceed"
        );
    }

    /// The median is the upper-middle element of the sorted window (the
    /// same `sorted[len / 2]` pick `observe` judges against).
    #[test]
    fn rolling_median_is_the_upper_middle_of_the_window() {
        let mut detector = HitchDetector::new(50.0, 2.0);
        for (i, frame_ms) in [5.0, 1.0, 3.0, 2.0, 4.0].into_iter().enumerate() {
            detector.observe(i as u64, frame_ms);
        }
        // Sorted: [1, 2, 3, 4, 5] — odd length, the true middle.
        assert_eq!(detector.rolling_median(), Some(3.0));

        // Even length takes the upper-middle element, matching the pick.
        let mut even = HitchDetector::new(50.0, 2.0);
        for (i, frame_ms) in [1.0, 2.0, 3.0, 4.0].into_iter().enumerate() {
            even.observe(i as u64, frame_ms);
        }
        assert_eq!(even.rolling_median(), Some(3.0));
    }

    /// The absolute floor wins while the median is far below it — a fast,
    /// smooth session isn't flagged by ordinary jitter.
    #[test]
    fn the_floor_sets_the_threshold_when_the_median_is_low() {
        let mut detector = HitchDetector::new(50.0, 2.0);
        detector.observe(0, 10.0);
        detector.observe(1, 10.0);
        // Median 10 → 10 * 2 = 20, but the 50 ms floor is larger.
        assert!(
            detector.observe(2, 49.0).is_none(),
            "49 ms is under the 50 ms floor"
        );
        let hitch = detector
            .observe(3, 60.0)
            .expect("60 ms exceeds the 50 ms floor");
        assert_eq!(hitch.over_baseline_ms, 10.0);
    }

    /// The median multiplier wins while the floor is far below it — a
    /// slower scene is judged against its own baseline.
    #[test]
    fn the_multiplier_sets_the_threshold_when_the_floor_is_low() {
        let mut detector = HitchDetector::new(1.0, 2.0);
        detector.observe(0, 10.0);
        detector.observe(1, 10.0);
        // Median 10 → threshold 20 (the 1 ms floor is far below).
        assert!(
            detector.observe(2, 19.0).is_none(),
            "19 ms is under the 20 ms baseline"
        );
        let hitch = detector
            .observe(3, 25.0)
            .expect("25 ms exceeds the 20 ms baseline");
        assert_eq!(hitch.over_baseline_ms, 5.0);
    }

    /// The comparison is strict: a frame exactly AT the threshold is not
    /// a hitch.
    #[test]
    fn a_frame_at_the_threshold_is_not_a_hitch() {
        let mut detector = HitchDetector::new(50.0, 2.0);
        detector.observe(0, 10.0);
        detector.observe(1, 10.0);
        // Threshold is max(10 * 2, 50) = 50.
        assert!(
            detector.observe(2, 50.0).is_none(),
            "equal to the threshold is not over it"
        );
    }

    /// The window is capped at `window_len` (120): once full, each new
    /// frame evicts the oldest, so a long run of fast frames fully flushes
    /// an earlier run of slow ones out of the baseline.
    #[test]
    fn the_window_evicts_oldest_frames_past_its_length() {
        let mut detector = HitchDetector::new(1.0, 2.0);
        for t in 0..120 {
            detector.observe(t, 100.0);
        }
        assert_eq!(detector.window.len(), 120);
        for t in 120..240 {
            detector.observe(t, 10.0);
        }
        // Still capped, and every 100 ms frame has been evicted.
        assert_eq!(detector.window.len(), 120);
        assert_eq!(detector.rolling_median(), Some(10.0));
        assert!(detector.window.iter().all(|&frame_ms| frame_ms == 10.0));
    }

    /// A flagged hitch is still fed into the window like any other frame,
    /// so one spike doesn't permanently bias the baseline upward: later
    /// normal frames dilute it back out.
    #[test]
    fn a_hitch_frame_still_enters_the_window() {
        let mut detector = HitchDetector::new(50.0, 2.0);
        detector.observe(0, 10.0);
        let hitch = detector
            .observe(1, 1000.0)
            .expect("a 1 s frame is far over the 50 ms floor");
        assert_eq!(hitch.over_baseline_ms, 950.0);
        // The hitch frame itself is in the window — median now reflects it.
        assert_eq!(detector.window.len(), 2);
        assert!(detector.window.contains(&1000.0));
        assert_eq!(detector.rolling_median(), Some(1000.0));

        // Two more normal frames push the median back down to 10: the
        // spike biased the baseline only until it was flushed out.
        detector.observe(2, 10.0);
        detector.observe(3, 10.0);
        assert_eq!(detector.rolling_median(), Some(10.0));
    }

    /// A failed VRAM adapter open must latch a one-shot "unavailable" signal
    /// instead of silently degrading to 0.0 VRAM forever. Pre-fix the failure
    /// vanished into `None` and every sample carried a plausible-looking 0 —
    /// this test doesn't even compile against the old code (no latch, no
    /// accessors), which is the point: the signal is the fix.
    #[test]
    fn a_failed_vram_open_latches_the_unavailable_signal_once() {
        let mut monitor = Monitor::new("vicebench-test.exe", "test");
        // A bogus adapter index fails deterministically (EnumAdapters1 →
        // DXGI_ERROR_NOT_FOUND) whether or not the test machine has a GPU.
        monitor.set_vram_adapter(u32::MAX);
        assert!(
            !monitor.vram_available(),
            "a failed open must leave no live VRAM monitor"
        );
        assert!(
            monitor.take_vram_unavailable(),
            "the failed open must latch the one-shot warning"
        );
        assert!(
            !monitor.take_vram_unavailable(),
            "the warning must be one-shot, not repeated on every poll"
        );
    }

    /// A successful adapter open clears the latch, so a failure the user
    /// fixed (picking a working adapter after a failed startup open) can't
    /// toast later.
    #[test]
    fn a_successful_vram_open_clears_the_unavailable_latch() {
        let mut monitor = Monitor::new("vicebench-test.exe", "test");
        monitor.set_vram_adapter(u32::MAX);
        assert!(monitor.take_vram_unavailable(), "the failed open latches");
        // DXGI enumerates at least one adapter on any machine with a display
        // driver, so index 0 opens there; on a machine with none the open
        // fails and the latch correctly stays set (nothing to clear against).
        if crate::dxgi_vram::VramMonitor::open(0).is_ok() {
            monitor.set_vram_adapter(0);
            assert!(
                monitor.vram_available(),
                "index 0 must open on this machine"
            );
            assert!(
                !monitor.take_vram_unavailable(),
                "a successful open must clear the stale failure latch"
            );
        }
    }

    /// The heart of the supervised-restart feature: a PresentMon process that
    /// dies mid-run gets exactly one restart attempt, and — since the restart
    /// uses the very same (immediately-dying) command — dies again right
    /// away too, so the *second* death must fall back to captions instead of
    /// restarting forever.
    #[test]
    fn a_mid_run_presentmon_death_restarts_once_then_falls_back_to_captions() {
        let Some(exe) = test_shell_exe() else {
            return; // No shell found on this machine — nothing to test against.
        };
        let mut monitor = Monitor::new("vicebench-test.exe", "test");
        // Dies almost immediately every time it's (re)started.
        monitor.set_presentmon(Some(exe), r#""{exe}" /C exit 0"#.to_string());
        monitor.set_attached_for_test(true);

        // First poll starts the (immediately-dying) PresentMon session.
        monitor.poll();
        assert_eq!(
            monitor.frame_source_kind(),
            Some(FrameSourceKind::PresentMon)
        );

        // First death: the one supervised restart this run gets.
        let first = poll_until_recovery(&mut monitor);
        assert_eq!(
            first,
            Some(PresentMonRecovery::Restarted),
            "the first mid-run death must use the one supervised restart"
        );
        assert_eq!(
            monitor.frame_source_kind(),
            Some(FrameSourceKind::PresentMon),
            "a successful restart keeps the PresentMon source"
        );

        // Second death: no restart left, so this run falls back to captions.
        let second = poll_until_recovery(&mut monitor);
        assert_eq!(
            second,
            Some(PresentMonRecovery::FellBackToCaption),
            "a second mid-run death must not get another restart"
        );
        assert_ne!(
            monitor.frame_source_kind(),
            Some(FrameSourceKind::PresentMon),
            "the fallback must drop the PresentMon source"
        );

        // The fallback is for the rest of the run: further polls (the test
        // process owns no window, so the caption source never actually
        // sticks) must not spend another restart on PresentMon.
        for _ in 0..5 {
            monitor.poll();
            assert_ne!(
                monitor.frame_source_kind(),
                Some(FrameSourceKind::PresentMon)
            );
        }
    }

    /// Detaching clears the one-restart-per-run latches too, so the next
    /// attach gets its own fresh restart budget instead of inheriting a
    /// previous run's exhausted one.
    #[test]
    fn detaching_resets_the_presentmon_restart_budget() {
        let Some(exe) = test_shell_exe() else {
            return;
        };
        let mut monitor = Monitor::new("vicebench-test.exe", "test");
        monitor.set_presentmon(Some(exe), r#""{exe}" /C exit 0"#.to_string());
        monitor.set_attached_for_test(true);
        monitor.poll();

        // Use up this attach's one restart, then fall back.
        poll_until_recovery(&mut monitor);
        poll_until_recovery(&mut monitor);
        assert_ne!(
            monitor.frame_source_kind(),
            Some(FrameSourceKind::PresentMon)
        );

        monitor.set_attached_for_test(false);
        // `poll` is throttled to ~20 Hz by `min_interval`, so a back-to-back
        // detach/re-attach would have its second call return early before the
        // reset (and the re-attach) ran. Give each poll time to actually execute.
        std::thread::sleep(std::time::Duration::from_millis(60));
        monitor.poll();
        monitor.set_attached_for_test(true);
        std::thread::sleep(std::time::Duration::from_millis(60));
        monitor.poll();
        // A fresh attach must try PresentMon again — the previous run's
        // "disabled for this run" latch must not have leaked into this one.
        assert_eq!(
            monitor.frame_source_kind(),
            Some(FrameSourceKind::PresentMon)
        );
    }
}
