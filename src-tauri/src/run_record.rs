//! Record keeping: everything about one benchmark run, written to its own
//! folder (`<output dir>/<timestamp>-<slug>/`) as:
//!
//! - `run.json`      — summary stats, settings snapshot, hardware, scene.
//! - `samples.csv`   — every [`crate::metrics::Snapshot`] taken, in order
//!   (flattened through [`crate::metrics::SnapshotRow`], which spreads the
//!   nested `gpu` telemetry into `gpu_*` columns).
//! - `hitches.csv`   — every detected [`crate::metrics::Hitch`].
//!
//! `run.json` alone is enough to list and compare runs in History; the
//! CSVs are loaded only when a run's full frame graph is opened, so
//! History stays fast even with a long run history. Saves and imports
//! commit `run.json` LAST — after both CSVs land atomically — so an
//! interrupted write never leaves a listed run with missing or partial
//! CSVs; the interrupted folder simply has no `run.json` and stays
//! unlisted.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{
    background_load::BackgroundStats,
    bottleneck::{TickClass, WINDOW_TICKS, classify_samples, windowed_majorities},
    build_identity::BuildIdentity,
    gpu_telemetry::GpuTelemetry,
    hardware::HardwareInfo,
    metrics::{FrameSourceKind, Hitch, Snapshot, SnapshotRow},
    store_util::{list_json, write_atomic},
};

/// The same without sorting the rest: `values` can be in any order, and is in
/// another one afterwards.
fn percentile_low(values: &mut [f64], fraction: f64) -> f64 {
    let count = ((values.len() as f64 * fraction).ceil() as usize).max(1);
    if count < values.len() {
        values.select_nth_unstable_by(count - 1, f64::total_cmp);
    }
    let lowest = &mut values[..count];
    lowest.sort_unstable_by(f64::total_cmp);
    percentile_low_of_sorted(lowest, 1.0)
}

/// The slowest `fraction` of a sorted sample list, averaged — the standard
/// "1% low" / "0.1% low" a player actually feels. `sorted` must already be
/// ascending; shared by [`Stats::compute`] (end-of-run, over every sample)
/// and [`live_fps_percentile_lows`] (live, over an in-progress run's samples
/// so far).
fn percentile_low_of_sorted(sorted: &[f64], fraction: f64) -> f64 {
    let count = ((sorted.len() as f64 * fraction).ceil() as usize).max(1);
    sorted[..count].iter().sum::<f64>() / count as f64
}

/// One bucket of [`low_pct_over_time`]'s output: this bucket's own slowest
/// 1%/0.1% of frames, not a cumulative-so-far figure — a cumulative version
/// would mostly just trend toward the run's final numbers as more samples
/// dilute whatever rough patch caused them, which defeats the point of a
/// History chart meant to show WHERE in the run things got rough.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LowPctPoint {
    /// This bucket's end time, relative to the run's first sample.
    pub t_ms: u64,
    pub low_1pct_fps: f64,
    pub low_0_1pct_fps: f64,
}

/// How wide a bucket [`low_pct_over_time`] groups samples into. 5 s gives a
/// ~24-point chart for a 2-minute run — enough resolution to see where a
/// rough patch happened without so many points the chart turns to noise.
pub const LOW_PCT_BUCKET_MS: u64 = 5_000;

/// Buckets `samples` into fixed `bucket_ms`-wide windows (by `t_ms`, relative
/// to the first sample) and computes each bucket's OWN 1%/0.1% low FPS —
/// see [`LowPctPoint`] for why this is per-bucket, not cumulative. Computed
/// once, at the end of a run (from `RunRecord`'s construction in
/// `app/run.rs`'s `stop_benchmark`), not maintained live — unlike
/// [`live_fps_percentile_lows`], there's no "so far" reading this needs to
/// serve mid-run, so there's no reason to pay this cost on every telemetry
/// tick. Empty input yields an empty history, not a panic.
pub fn low_pct_over_time(samples: &[Snapshot], bucket_ms: u64) -> Vec<LowPctPoint> {
    if samples.is_empty() || bucket_ms == 0 {
        return Vec::new();
    }
    // Rows from one PresentMon flush are stamped back from when they arrived,
    // so one can land just before the first. It counts as the start.
    let first_t_ms = samples[0].t_ms;
    let since = |s: &Snapshot| s.t_ms.saturating_sub(first_t_ms);
    let mut points = Vec::new();
    let mut bucket_start = 0usize;
    while bucket_start < samples.len() {
        let bucket_end_t = since(&samples[bucket_start]).saturating_add(bucket_ms);
        let bucket_end = samples[bucket_start..]
            .iter()
            .position(|s| since(s) >= bucket_end_t)
            // Always past where it started, or this would never end.
            .map(|rel| bucket_start + rel.max(1))
            .unwrap_or(samples.len());
        let bucket = &samples[bucket_start..bucket_end];
        let (low_1pct_fps, low_0_1pct_fps) = live_fps_percentile_lows(bucket);
        points.push(LowPctPoint {
            t_ms: bucket.last().map_or(bucket_end_t, since),
            low_1pct_fps,
            low_0_1pct_fps,
        });
        bucket_start = bucket_end;
    }
    points
}

/// The live 1% low / 0.1% low FPS over whatever an in-progress run has
/// sampled so far, picked out of all of them each time. `(0.0, 0.0)` for no samples yet,
/// matching [`Stats::compute`]'s empty-run convention. Pub(crate): read by
/// `telemetry.rs` each tick to populate `RunStatus.low_1pct_fps`/
/// `low_0_1pct_fps`, the same figures [`Stats::compute`] reports once the
/// run ends — so the HUD's live reading and the saved report's final
/// reading are always computed by the identical formula.
pub(crate) fn live_fps_percentile_lows(samples: &[Snapshot]) -> (f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0);
    }
    let mut fps: Vec<f64> = samples.iter().map(|s| s.fps).collect();
    (
        percentile_low(&mut fps, 0.01),
        percentile_low(&mut fps, 0.001),
    )
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stats {
    pub sample_count: usize,
    pub duration_s: f64,
    pub avg_fps: f64,
    pub min_fps: f64,
    pub max_fps: f64,
    pub low_1pct_fps: f64,
    pub low_0_1pct_fps: f64,
    pub frame_ms_p50: f64,
    pub frame_ms_p95: f64,
    pub frame_ms_p99: f64,
    pub avg_cpu_process_percent: f32,
    pub peak_cpu_process_percent: f32,
    pub avg_cpu_system_percent: f32,
    pub avg_vram_mb: f64,
    pub peak_vram_mb: f64,
    /// The driver's VRAM budget for this run, in megabytes — the latest
    /// valid reading (see [`Snapshot::vram_budget_mb`]), since the budget is
    /// effectively constant for one run (same adapter, same segment) rather
    /// than something to average or peak the way usage is. `None` when the
    /// run has no real VRAM readings at all (same condition as
    /// `vram_available` being `false`). `#[serde(default)]` so older
    /// `run.json` files (saved before this field existed) still load, with
    /// the budget simply absent.
    #[serde(default)]
    pub vram_budget_mb: Option<f64>,
    /// `false` when the run has no real VRAM readings at all — the monitor was
    /// down, or every poll failed — so the two VRAM fields above are meaningless
    /// 0.0, not real readings. Ticks whose poll failed are excluded from those
    /// fields even when some readings exist (see [`Stats::compute`]). Old
    /// `run.json` files predate this field and deserialize as `true` — they
    /// were written when VRAM monitoring was assumed healthy.
    #[serde(default = "vram_available_default")]
    pub vram_available: bool,
    pub avg_ram_process_mb: f64,
    pub peak_ram_process_mb: f64,
    pub hitch_count: usize,
    pub hitch_total_extra_ms: f64,
    pub worst_hitch_ms: f64,
    /// NVIDIA-only GPU telemetry beyond VRAM (utilization/power/clocks/temp),
    /// averaged and peaked across the run — see [`GpuStatsSummary`] and
    /// [`crate::gpu_telemetry`]. `#[serde(default)]` so older `run.json`
    /// files (saved before this field existed) still load, with every
    /// figure reported unavailable rather than a misleading 0.0.
    #[serde(default)]
    pub gpu: GpuStatsSummary,
    /// Share of the run spent GPU-bound / CPU-bound / balanced — see
    /// [`BottleneckSummary`]. `#[serde(default)]` so older `run.json` files
    /// (saved before this field existed) still load, with the breakdown
    /// simply absent.
    #[serde(default)]
    pub bottleneck: BottleneckSummary,
}

/// Old `run.json` files predate `vram_available`; they were written when
/// VRAM monitoring was assumed healthy, so they deserialize as available.
fn vram_available_default() -> bool {
    true
}

/// Avg + peak NVIDIA GPU telemetry across a run — the same avg/peak
/// treatment [`Stats`] already gives CPU and VRAM. Each field is `None`
/// independently when that metric never had a real reading this run (no
/// NVIDIA GPU, no NVML, every poll for that metric failed), mirroring
/// [`crate::gpu_telemetry::GpuTelemetry`]'s per-field degrade — there's no
/// single "gpu_available" flag because one metric (say, power) can be
/// unsupported on a card while the others read fine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GpuStatsSummary {
    pub avg_util_percent: Option<f64>,
    pub peak_util_percent: Option<f64>,
    pub avg_power_watts: Option<f64>,
    pub peak_power_watts: Option<f64>,
    pub avg_core_clock_mhz: Option<f64>,
    pub peak_core_clock_mhz: Option<f64>,
    pub avg_mem_clock_mhz: Option<f64>,
    pub peak_mem_clock_mhz: Option<f64>,
    pub avg_temp_c: Option<f64>,
    pub peak_temp_c: Option<f64>,
}

/// Averages the `Some` readings of one [`GpuTelemetry`] field across
/// `samples`, or `None` if none of them ever had a reading for it. Each
/// metric is reduced independently (see [`GpuStatsSummary`]'s doc comment),
/// so one metric being unsupported on a card doesn't blank out the others.
fn avg_gpu_metric(samples: &[Snapshot], f: impl Fn(&GpuTelemetry) -> Option<f32>) -> Option<f64> {
    let readings: Vec<f64> = samples
        .iter()
        .filter_map(|s| f(&s.gpu))
        .map(f64::from)
        .collect();
    if readings.is_empty() {
        None
    } else {
        Some(readings.iter().sum::<f64>() / readings.len() as f64)
    }
}

/// Peaks the `Some` readings of one [`GpuTelemetry`] field across `samples`,
/// or `None` if none of them ever had a reading for it. See [`avg_gpu_metric`].
fn peak_gpu_metric(samples: &[Snapshot], f: impl Fn(&GpuTelemetry) -> Option<f32>) -> Option<f64> {
    samples
        .iter()
        .filter_map(|s| f(&s.gpu))
        .map(f64::from)
        .fold(None, |acc, v| Some(acc.map_or(v, |a: f64| a.max(v))))
}

impl GpuStatsSummary {
    fn compute(samples: &[Snapshot]) -> Self {
        Self {
            avg_util_percent: avg_gpu_metric(samples, |g| g.util_percent),
            peak_util_percent: peak_gpu_metric(samples, |g| g.util_percent),
            avg_power_watts: avg_gpu_metric(samples, |g| g.power_watts),
            peak_power_watts: peak_gpu_metric(samples, |g| g.power_watts),
            avg_core_clock_mhz: avg_gpu_metric(samples, |g| g.core_clock_mhz.map(|v| v as f32)),
            peak_core_clock_mhz: peak_gpu_metric(samples, |g| g.core_clock_mhz.map(|v| v as f32)),
            avg_mem_clock_mhz: avg_gpu_metric(samples, |g| g.mem_clock_mhz.map(|v| v as f32)),
            peak_mem_clock_mhz: peak_gpu_metric(samples, |g| g.mem_clock_mhz.map(|v| v as f32)),
            avg_temp_c: avg_gpu_metric(samples, |g| g.temp_c),
            peak_temp_c: peak_gpu_metric(samples, |g| g.temp_c),
        }
    }
}

/// Share of a run spent GPU-bound / CPU-bound / balanced, by
/// [`crate::bottleneck`]'s windowed-majority classification (not a raw
/// per-tick percentage — see [`BottleneckSummary::compute`] for why).
/// `None` across all three fields when `gpu.util_percent` was `None` for
/// every sample this run (no NVIDIA GPU, no NVML, or telemetry never came
/// up) — there's no honest verdict to report without real GPU data, so the
/// caller must show "GPU data unavailable" rather than a guess from the CPU
/// percentage alone. `#[serde(default)]` so older `run.json` files (saved
/// before this field existed) still load, with the breakdown simply absent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BottleneckSummary {
    pub gpu_bound_percent: Option<f64>,
    pub cpu_bound_percent: Option<f64>,
    pub balanced_percent: Option<f64>,
}

impl BottleneckSummary {
    /// Classifies every sample, buckets into the same ~1 s windows the live
    /// badge uses ([`WINDOW_TICKS`]), takes each window's majority, and
    /// reports the percentage of windows landing in each class — among only
    /// the windows that had a real verdict (majority != `Unknown`). A run
    /// that's 60% GpuBound by windowed-majority is a more honest "mostly
    /// GPU-bound" than the raw per-tick percentage, which double-counts
    /// noisy transition ticks a human wouldn't call a real bottleneck shift.
    fn compute(samples: &[Snapshot]) -> Self {
        if !samples.iter().any(|s| s.gpu.util_percent.is_some()) {
            return Self::default();
        }
        let classes = classify_samples(samples);
        let windows = windowed_majorities(&classes, WINDOW_TICKS);
        let known: Vec<TickClass> = windows
            .into_iter()
            .filter(|c| *c != TickClass::Unknown)
            .collect();
        if known.is_empty() {
            return Self::default();
        }
        let n = known.len() as f64;
        let share =
            |class: TickClass| 100.0 * known.iter().filter(|&&c| c == class).count() as f64 / n;
        Self {
            gpu_bound_percent: Some(share(TickClass::GpuBound)),
            cpu_bound_percent: Some(share(TickClass::CpuBound)),
            balanced_percent: Some(share(TickClass::Balanced)),
        }
    }
}

/// How many equal-duration segments a run's samples are split into for the
/// per-pass measurement windows. Four matches VIrage's "quarter phases": the
/// first quarter is typically slower (shader compilation, cold caches) and the
/// last faster (warm caches), so a single whole-run average hides that shape.
const SEGMENT_COUNT: usize = 4;

/// One equal-duration segment of a run's frame-time samples, with the same
/// stats shape as the whole run. Computed on demand from the sample series
/// (the series is already stored), so it adds no storage overhead and old
/// runs get the breakdown for free.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SegmentStats {
    /// Zero-based segment index (0 = first quarter).
    pub index: usize,
    /// Segment's share of the run's total frame time, as a percent (0–100).
    pub frame_share_percent: f64,
    /// Stats over this segment's samples — same shape as [`Stats`], so the
    /// detail view can show avg FPS / percentiles / hitches per segment.
    pub stats: Stats,
}

/// Splits a run's samples into [`SEGMENT_COUNT`] equal-duration segments by
/// timestamp and computes per-segment stats. Segment boundaries are taken at
/// the exact quartile timestamps of the run's total duration, so a segment
/// holds every sample whose timestamp falls in [start, end) — the last
/// segment closes at the run's end. Returns an empty vec for an empty sample
/// series (there is nothing to segment).
pub fn compute_segments(samples: &[Snapshot], hitches: &[Hitch]) -> Vec<SegmentStats> {
    if samples.is_empty() {
        return Vec::new();
    }
    let first_t_ms = samples.first().map_or(0, |s| s.t_ms);
    let last_t_ms = samples.last().map_or(0, |s| s.t_ms);
    let total_ms = last_t_ms.saturating_sub(first_t_ms) as f64;
    let total_frames: f64 = samples.iter().map(|s| s.frame_ms).sum();

    let mut segments = Vec::with_capacity(SEGMENT_COUNT);
    for i in 0..SEGMENT_COUNT {
        // Segment i covers [first + i·quarter, first + (i+1)·quarter); the
        // last segment closes at the run's end so its samples aren't dropped.
        let start = first_t_ms as f64 + total_ms * (i as f64 / SEGMENT_COUNT as f64);
        let end = if i + 1 == SEGMENT_COUNT {
            last_t_ms as f64
        } else {
            first_t_ms as f64 + total_ms * ((i + 1) as f64 / SEGMENT_COUNT as f64)
        };
        let seg_samples: Vec<Snapshot> = samples
            .iter()
            .copied()
            .filter(|s| {
                let t = s.t_ms as f64;
                t >= start && (i + 1 == SEGMENT_COUNT || t < end)
            })
            .collect();
        let seg_hitches: Vec<Hitch> = hitches
            .iter()
            .copied()
            .filter(|h| {
                let t = h.t_ms as f64;
                t >= start && (i + 1 == SEGMENT_COUNT || t < end)
            })
            .collect();
        let stats = Stats::compute(&seg_samples, &seg_hitches);
        let frame_share_percent = if total_frames > 0.0 {
            100.0 * (seg_samples.iter().map(|s| s.frame_ms).sum::<f64>()) / total_frames
        } else {
            0.0
        };
        segments.push(SegmentStats {
            index: i,
            frame_share_percent,
            stats,
        });
    }
    segments
}

impl Stats {
    /// The VRAM fields come only from samples whose poll actually returned a
    /// reading (`Snapshot::vram_valid`): a monitor that's down, or a poll that
    /// failed mid-run, degrades those ticks to 0.0, and averaging those in
    /// would persist a misleading number. `vram_available` says whether ANY
    /// real reading exists — with none, the VRAM fields below are meaningless
    /// 0.0 and the flag says so instead of persisting them as measurements.
    pub fn compute(samples: &[Snapshot], hitches: &[Hitch]) -> Self {
        let vram_readings: Vec<f64> = samples
            .iter()
            .filter(|s| s.vram_valid)
            .map(|s| s.vram_used_mb)
            .collect();
        let vram_available = !vram_readings.is_empty();
        let avg_vram_mb = if vram_readings.is_empty() {
            0.0
        } else {
            vram_readings.iter().sum::<f64>() / vram_readings.len() as f64
        };
        let peak_vram_mb = if vram_readings.is_empty() {
            0.0
        } else {
            vram_readings.iter().copied().fold(f64::MIN, f64::max)
        };
        let vram_budget_mb = samples
            .iter()
            .rev()
            .find(|s| s.vram_valid)
            .map(|s| s.vram_budget_mb);
        if samples.is_empty() {
            return Self {
                sample_count: 0,
                duration_s: 0.0,
                avg_fps: 0.0,
                min_fps: 0.0,
                max_fps: 0.0,
                low_1pct_fps: 0.0,
                low_0_1pct_fps: 0.0,
                frame_ms_p50: 0.0,
                frame_ms_p95: 0.0,
                frame_ms_p99: 0.0,
                avg_cpu_process_percent: 0.0,
                peak_cpu_process_percent: 0.0,
                avg_cpu_system_percent: 0.0,
                avg_vram_mb: 0.0,
                peak_vram_mb: 0.0,
                vram_budget_mb,
                vram_available,
                avg_ram_process_mb: 0.0,
                peak_ram_process_mb: 0.0,
                hitch_count: 0,
                hitch_total_extra_ms: 0.0,
                worst_hitch_ms: 0.0,
                gpu: GpuStatsSummary::default(),
                bottleneck: BottleneckSummary::default(),
            };
        }
        let n = samples.len();
        let mean = |f: fn(&Snapshot) -> f64| samples.iter().map(f).sum::<f64>() / n as f64;
        let mean32 =
            |f: fn(&Snapshot) -> f32| samples.iter().map(|s| f(s) as f64).sum::<f64>() / n as f64;
        let max = |f: fn(&Snapshot) -> f64| samples.iter().map(f).fold(f64::MIN, f64::max);
        let max32 = |f: fn(&Snapshot) -> f32| samples.iter().map(f).fold(f32::MIN, f32::max);

        let mut fps_sorted: Vec<f64> = samples.iter().map(|s| s.fps).collect();
        fps_sorted.sort_by(f64::total_cmp);
        let mut frame_ms_sorted: Vec<f64> = samples.iter().map(|s| s.frame_ms).collect();
        frame_ms_sorted.sort_by(f64::total_cmp);

        let percentile_low =
            |sorted: &[f64], fraction: f64| percentile_low_of_sorted(sorted, fraction);
        let percentile = |sorted: &[f64], fraction: f64| {
            sorted[((sorted.len() - 1) as f64 * fraction).round() as usize]
        };

        // The empty-slice early return above guarantees `samples` is
        // non-empty here, but don't rely on it: `map_or(0, ...)` keeps this
        // panic-free even if a future refactor moves or drops the guard.
        let first_t_ms = samples.first().map_or(0, |s| s.t_ms);
        let last_t_ms = samples.last().map_or(0, |s| s.t_ms);

        // Avg FPS is total frames over total frame time — the harmonic mean
        // of the per-frame rates (1000·n / Σ frame_ms). The arithmetic mean
        // of per-frame FPS overstates the true rate whenever frame times
        // vary (mean of 1/x is >= 1/mean(x)), which would bias A/B deltas
        // toward whichever arm jitters more.
        let total_frame_ms = samples.iter().map(|s| s.frame_ms).sum::<f64>();
        let avg_fps = if total_frame_ms > 0.0 {
            1000.0 * n as f64 / total_frame_ms
        } else {
            0.0
        };

        Self {
            sample_count: n,
            duration_s: last_t_ms.saturating_sub(first_t_ms) as f64 / 1000.0,
            avg_fps,
            min_fps: fps_sorted.first().copied().unwrap_or(0.0),
            max_fps: fps_sorted.last().copied().unwrap_or(0.0),
            low_1pct_fps: percentile_low(&fps_sorted, 0.01),
            low_0_1pct_fps: percentile_low(&fps_sorted, 0.001),
            frame_ms_p50: percentile(&frame_ms_sorted, 0.50),
            frame_ms_p95: percentile(&frame_ms_sorted, 0.95),
            frame_ms_p99: percentile(&frame_ms_sorted, 0.99),
            avg_cpu_process_percent: mean32(|s| s.cpu_process_percent) as f32,
            peak_cpu_process_percent: max32(|s| s.cpu_process_percent),
            avg_cpu_system_percent: mean32(|s| s.cpu_system_percent) as f32,
            avg_vram_mb,
            peak_vram_mb,
            vram_budget_mb,
            vram_available,
            avg_ram_process_mb: mean(|s| s.ram_process_mb),
            peak_ram_process_mb: max(|s| s.ram_process_mb),
            hitch_count: hitches.len(),
            hitch_total_extra_ms: hitches.iter().map(|h| h.over_baseline_ms).sum(),
            worst_hitch_ms: hitches.iter().map(|h| h.frame_ms).fold(0.0, f64::max),
            gpu: GpuStatsSummary::compute(samples),
            bottleneck: BottleneckSummary::compute(samples),
        }
    }
}

/// Which registry interpreted a run's settings, and where it came from.
/// Two runs with identical `settings_snapshot` can still differ here: one
/// may have been taken under the vendored registry this build ships and the
/// other under a runtime override the user reviewed and applied from
/// upstream (see [`crate::registry_update`]). That's exactly the
/// reproducibility gap this pair closes — the settings text alone doesn't
/// say which registry resolved it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RegistryKind {
    /// This build's manually-synced snapshot of the layer's registry.
    Vendored,
    /// A runtime update fetched from upstream, reviewed, and applied.
    Override,
}

/// Provenance of the registry that interpreted a run's settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegistrySource {
    pub kind: RegistryKind,
    /// Where an override was fetched from; `None` for vendored.
    #[serde(default)]
    pub source_url: Option<String>,
    /// When an override was fetched (RFC3339 local time); `None` for
    /// vendored.
    #[serde(default)]
    pub fetched_at: Option<String>,
}

/// The value recorded for a setting the active registry states no fixed
/// default for — "whatever the layer/title defaults to". Resolvable only
/// against the registry named in [`EffectiveSettings::registry`]: a title
/// field's default is the title's own value, a profile-dependent option's
/// default depends on the card, and a runtime override's records carry no
/// default text at all.
pub const NO_DEFAULT_TEXT: &str = "(layer default)";

/// The full settings picture for one run, captured at START (not stop), so
/// a mid-run settings save can't misattribute. This is the reproducibility
/// record: every registry setting resolved to the value actually in effect,
/// where it was read from, and which registry interpreted it. [`RunRecord`]'s
/// `settings_snapshot` stays the editor's non-default overrides (what A/B
/// fairness and the Compare view read); this is the whole picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EffectiveSettings {
    /// Every registry setting (file + launch-only) and the value in effect:
    /// the raw text `settings.ini` carries for the key (no default/choice
    /// filtering — a value at Default or a custom one is recorded verbatim,
    /// the file's literal state), else the registry's own default text, else
    /// [`NO_DEFAULT_TEXT`] when the active registry states no fixed default.
    /// Launch-only settings (VODKA's Resolution) are always
    /// [`NO_DEFAULT_TEXT`] here — the layer passes them at launch, never
    /// reads them from the file; what the launcher actually passed is in
    /// [`RunRecord::launch_summary`].
    pub values: std::collections::BTreeMap<String, String>,
    /// The resolved `settings.ini` path for this run, if one resolved. The
    /// file may not exist yet (then every value above is the registry's
    /// default); the path still says where it would live.
    #[serde(default)]
    pub settings_ini_path: Option<String>,
    /// The runner's install folder, if known.
    #[serde(default)]
    pub runner_root: Option<String>,
    /// Which registry interpreted the values.
    pub registry: RegistrySource,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RunRecord {
    pub id: String,
    pub scene_name: String,
    /// Snapshotted from the scene at record time, so a run (including one
    /// someone else exported and you imported) is self-documenting about
    /// what it needs to be a fair comparison, without needing the
    /// original `.vmacro.json` scene file too.
    #[serde(default)]
    pub scene_starting_checkpoint: String,
    #[serde(default)]
    pub scene_requires_mods: Vec<String>,
    /// `Macro::content_hash()` of the scene actually played for this
    /// run, snapshotted at record time — not just its name. Two runs
    /// can share a `scene_name` ("Mayhem") while this differs, e.g.
    /// because one person's recording took a different route; History's
    /// Compare view warns when that happens instead of silently
    /// comparing two different recordings as if they were the same
    /// scene. `#[serde(default)]` so older run.json files (saved before
    /// this field existed) still load, just without the check.
    #[serde(default)]
    pub scene_macro_hash: String,
    /// `Macro::scene_fingerprint()` of the scene actually played for this
    /// run — the full comparability identity (input + route + start state),
    /// snapshotted at record time alongside [`Self::scene_macro_hash`]. Where
    /// the macro hash only says "the same input was replayed", this also says
    /// "the same start state and route", so two runs with identical input but
    /// a different checkpoint/weather/vehicle are NOT the same scene. Empty
    /// for runs recorded before this field existed — comparisons fall back to
    /// the macro hash for those (see [`scene_identities_match`]).
    /// `#[serde(default)]` so older run.json files still load.
    #[serde(default)]
    pub scene_fingerprint: String,
    /// Which compatibility layer (VODKA / larp-more-better / LARPCity) this
    /// run was benchmarked under. Captured at start (not read back from config
    /// at finish, since larp-more-better and LARPCity both run `bin\larp.exe`,
    /// so `target_exe` can't tell them apart). `#[serde(default)]` so older
    /// run.json files (saved before this field existed) still load as `None`.
    #[serde(default, deserialize_with = "crate::runner::known_layer")]
    pub runner: Option<crate::runner::LayerId>,
    pub started_at: String,
    pub duration_s: f64,
    /// Where the frame-time numbers came from. `None` when no frame-time
    /// source was active at stop (e.g. the target process detached
    /// mid-run), so such a run isn't mislabeled as WindowCaption.
    #[serde(default)]
    pub frame_source: Option<FrameSourceKind>,
    pub target_exe: String,
    pub build: BuildIdentity,
    pub hardware: HardwareInfo,
    /// E.g. "GeForce 581.29" — auto-detected at run finish from
    /// [`crate::app::App::driver_label`] (itself a best-effort
    /// [`crate::wmi::driver_version_label`] lookup against the DXGI-probed
    /// GPU, refreshed whenever hardware is re-probed), with a manual
    /// override via [`crate::commands::set_driver_label`] always winning
    /// (see [`crate::app::App::driver_label_is_manual`]). `None` only when
    /// the label is empty (WMI unavailable/restricted, or cleared by hand).
    pub driver_version: Option<String>,
    /// The settings.ini overrides in effect for this run (what the editor
    /// shows, not the whole file's contents).
    pub settings_snapshot: std::collections::BTreeMap<String, String>,
    /// The full settings picture in effect at run START — every registry
    /// setting resolved to its effective value, the settings.ini path, the
    /// runner root, and the registry provenance (vendored vs override). This
    /// is what makes a run reproducible down to the exact settings; the
    /// `settings_snapshot` above stays the editor's non-default overrides for
    /// A/B fairness and the Compare view. `None` for runs recorded before this
    /// field existed, and for runs with no runner in effect. `#[serde(default)]`
    /// so older run.json files still load.
    #[serde(default)]
    pub effective_settings: Option<EffectiveSettings>,
    /// True when this run applied the scene creator's captured settings
    /// picture for the run (see [`crate::input_macro::CreatorSettings`]) and
    /// launched the layer itself, instead of running with the runner's own
    /// settings. `#[serde(default)]` so older run.json files load as `false`.
    #[serde(default)]
    pub ran_with_creator_settings: bool,
    /// A short human-readable line built from the launcher's own launch
    /// options at the time of the run, when that config file could be
    /// found (see [`crate::config_snapshot`]). Informational only.
    pub launch_summary: Option<String>,
    /// Which A/B session (see [`crate::ab_test`]) this run was taken under,
    /// and which arm of it — stamped when a session was active at start.
    /// `None` for ordinary runs. `#[serde(default)]` so older run.json
    /// files still load.
    #[serde(default)]
    pub ab_test_id: Option<String>,
    #[serde(default)]
    pub arm_id: Option<String>,
    /// The weather id this run was taken under, when it was a pass of a run
    /// matrix or a weather × settings matrix (see
    /// [`crate::app::App::queue_test`]) — stamped from
    /// `App::pending_matrix_weather` at start, the same way `ab_test_id`/
    /// `arm_id` are stamped from `active_ab`. `None` for an ordinary run, a
    /// settings-only sweep pass, or a run taken before this field existed.
    /// `#[serde(default)]` so older run.json files still load as `None`.
    #[serde(default)]
    pub matrix_weather: Option<String>,
    /// True when this run was contaminated by excessive background load (CPU/RAM
    /// from non-game processes competing for resources). Contaminated runs are
    /// excluded from strict comparisons (A/B eligibility, drift verdict) or
    /// surfaced prominently. `#[serde(default)]` so older run.json files load
    /// as `false` (pre-fingerprint runs are assumed clean).
    #[serde(default)]
    pub contaminated: bool,
    /// Background-load stats captured during the run (CPU/RAM from non-game
    /// processes). `None` for runs recorded before this field existed, or for
    /// runs where background sampling was disabled. `#[serde(default)]` so
    /// older run.json files still load.
    #[serde(default)]
    pub background_stats: Option<BackgroundStats>,
    pub stats: Stats,
    /// This run's 1%/0.1% low FPS over time, bucketed per
    /// [`LOW_PCT_BUCKET_MS`] — see [`LowPctPoint`]. Lets History chart WHERE
    /// a run got rough, not just the single end-of-run low-percentile
    /// figures already in `stats`. `#[serde(default)]` so older run.json
    /// files (saved before this field existed) still load, just with an
    /// empty history and no chart.
    #[serde(default)]
    pub low_pct_history: Vec<LowPctPoint>,
}

/// Whether two scene identities refer to the same scene for comparison
/// purposes — the single rule A/B eligibility, the regression watch and
/// repeatability grouping all compare on, so they can never drift apart.
///
/// Each identity is a pair: the input-only content hash ([`RunRecord::scene_macro_hash`])
/// and the full scene fingerprint ([`RunRecord::scene_fingerprint`], input +
/// route + start state). When BOTH sides carry a fingerprint, that's the
/// strict comparison — identical input AND identical start state AND
/// identical route. When either side predates fingerprints (empty string),
/// the comparison falls back to the content hash alone — the old behavior —
/// so sessions, watches and history recorded before the fingerprint existed
/// keep working instead of silently becoming incomparable.
pub fn scene_identities_match(
    a_hash: &str,
    a_fingerprint: &str,
    b_hash: &str,
    b_fingerprint: &str,
) -> bool {
    if !a_fingerprint.is_empty() && !b_fingerprint.is_empty() {
        a_fingerprint == b_fingerprint
    } else {
        a_hash == b_hash
    }
}

#[derive(Clone)]
pub struct RunStore {
    root: PathBuf,
}

impl RunStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// The folder for one run, refusing an id that could escape the store
    /// root. This is the single path-building chokepoint every load/save/
    /// delete/import goes through, so validating here (rather than trusting
    /// each caller) is what keeps a crafted `run.json` id — or an id the
    /// frontend echoes back — from turning `delete` into an arbitrary
    /// `remove_dir_all`. See [`validate_run_id`].
    fn run_dir(&self, id: &str) -> Result<PathBuf> {
        validate_run_id(id).map_err(anyhow::Error::msg)?;
        Ok(self.root.join(id))
    }

    /// Persists a finished run. Both CSVs are staged and renamed into place
    /// first; `run.json` — the file History lists runs by — is committed
    /// LAST, so an interrupted save leaves a folder with no `run.json`
    /// (unlisted, inert) rather than a listed run whose frame graph is
    /// missing or half-written.
    pub fn save(
        &self,
        record: &RunRecord,
        samples: &[Snapshot],
        hitches: &[Hitch],
    ) -> Result<PathBuf> {
        let dir = self.run_dir(&record.id)?;
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;

        // Samples go through the flattened CSV row (the nested `gpu`
        // telemetry can't be serialized inside a struct by the csv writer) —
        // see [`crate::metrics::SnapshotRow`].
        let rows: Vec<SnapshotRow> = samples.iter().map(Into::into).collect();
        write_atomic(&dir.join("samples.csv"), &csv_bytes(&rows)?)?;
        write_atomic(&dir.join("hitches.csv"), &csv_bytes(hitches)?)?;

        write_atomic(
            &dir.join("run.json"),
            serde_json::to_string_pretty(record)?.as_bytes(),
        )?;

        Ok(dir)
    }

    /// Every run's summary, newest first. Cheap: reads only `run.json`
    /// per folder, never the sample CSVs. Equivalent to
    /// [`Self::list_with_failures`] without the failure count, for callers
    /// that don't need to report it.
    pub fn list(&self) -> Vec<RunRecord> {
        self.list_with_failures().0
    }

    /// Like [`Self::list`], but also reports how many run folders exist with
    /// a `run.json` that couldn't be read or parsed — a crash mid-write
    /// before `save` used [`write_atomic`], or a hand-edited file. `list`
    /// silently dropping such a run from History would hide real data loss;
    /// callers that can surface a warning (see [`crate::app::App::refresh_history`])
    /// should use this instead.
    pub fn list_with_failures(&self) -> (Vec<RunRecord>, usize) {
        let (mut records, failed) = list_json::<RunRecord>(&self.root, "run.json");
        records.sort_by(|a: &RunRecord, b: &RunRecord| b.started_at.cmp(&a.started_at));
        (records, failed)
    }

    pub fn load_samples(&self, id: &str) -> Result<Vec<Snapshot>> {
        let path = self.run_dir(id)?.join("samples.csv");
        let mut reader =
            csv::Reader::from_path(&path).with_context(|| format!("reading {}", path.display()))?;
        let rows: Vec<SnapshotRow> = reader
            .deserialize()
            .collect::<Result<Vec<_>, _>>()
            .context("parsing samples.csv")?;
        Ok(rows.into_iter().map(Snapshot::from).collect())
    }

    pub fn load_hitches(&self, id: &str) -> Result<Vec<Hitch>> {
        let path = self.run_dir(id)?.join("hitches.csv");
        let mut reader =
            csv::Reader::from_path(&path).with_context(|| format!("reading {}", path.display()))?;
        reader
            .deserialize()
            .collect::<Result<Vec<_>, _>>()
            .context("parsing hitches.csv")
    }

    /// The run's collector metrics directory (`<run-folder>/metrics/`), where a
    /// third-party probe's `*.jsonl` output lands (Phase 5 collector contract).
    /// Validated through [`Self::run_dir`] like every other path accessor, so a
    /// crafted id can't escape the store root. The directory may not exist yet
    /// (no probe wrote anything) — callers treat a missing dir as "no metrics".
    pub fn metrics_dir(&self, id: &str) -> Result<PathBuf> {
        Ok(self.run_dir(id)?.join("metrics"))
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        std::fs::remove_dir_all(self.run_dir(id)?).context("deleting run folder")
    }

    /// Imports a run someone else exported: `src_dir` must contain a
    /// `run.json` (the CSVs are optional — an import without them still
    /// shows up in the run list and in Compare, just without a frame
    /// graph or hitch timeline). If a run with the same id already
    /// exists locally, the import is given a new id instead of
    /// overwriting it, so re-importing never loses a local run.
    pub fn import(&self, src_dir: &Path) -> Result<String> {
        let run_json_path = src_dir.join("run.json");
        let text = std::fs::read_to_string(&run_json_path)
            .with_context(|| format!("reading {}", run_json_path.display()))?;
        let mut record: RunRecord = serde_json::from_str(&text).context("parsing run.json")?;

        // The id came from someone else's `run.json`, so it is untrusted: a
        // crafted `"..\x"` or absolute id would otherwise make `create_dir_all`
        // write outside the store root (and a later `delete` wipe whatever it
        // pointed at). `run_dir` validates, so a bad id fails the import here
        // instead of escaping the folder.
        if self.run_dir(&record.id)?.exists() {
            record.id = format!("{}_{}", record.id, &uuid::Uuid::new_v4().to_string()[..8]);
        }
        let dest = self.run_dir(&record.id)?;
        std::fs::create_dir_all(&dest)?;
        // CSVs land first (atomic), `run.json` last — same ordering as
        // [`Self::save`]: an interrupted import leaves a folder with no
        // `run.json` (unlisted) rather than a listed run with half-copied
        // CSVs.
        for file in ["samples.csv", "hitches.csv"] {
            let from = src_dir.join(file);
            if from.is_file() {
                let bytes = std::fs::read(&from).with_context(|| format!("reading {file}"))?;
                write_atomic(&dest.join(file), &bytes)
                    .with_context(|| format!("copying {file}"))?;
            }
        }
        write_atomic(
            &dest.join("run.json"),
            serde_json::to_string_pretty(&record)?.as_bytes(),
        )?;
        Ok(record.id)
    }

    /// Imports every exported run found one level under `parent_dir` —
    /// for pulling down a whole shared folder (a Discord drop folder, a
    /// synced community Drive folder) in one click instead of importing
    /// each run's subfolder by hand. A subfolder with no `run.json` is
    /// skipped, not an error: `parent_dir` is expected to also contain
    /// stray non-run folders sometimes. Returns how many imported
    /// successfully and the (folder name, error) pairs for the rest, so
    /// the caller can report both without aborting the whole batch over
    /// one bad folder.
    pub fn import_many(&self, parent_dir: &Path) -> Result<(usize, Vec<(String, String)>)> {
        let entries = std::fs::read_dir(parent_dir)
            .with_context(|| format!("reading {}", parent_dir.display()))?;
        let mut imported = 0usize;
        let mut failures = Vec::new();
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if !path.is_dir() || !path.join("run.json").is_file() {
                continue;
            }
            let label = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            match self.import(&path) {
                Ok(_) => imported += 1,
                Err(e) => failures.push((label, format!("{e:#}"))),
            }
        }
        Ok((imported, failures))
    }

    /// Every run in history as one flat CSV — one row per run, covering
    /// hardware, build, scene, the settings in effect and every stat — for
    /// people who'd rather pivot/chart the community data themselves in a
    /// spreadsheet than use the in-app Compare view. Staged into a sibling
    /// temp and renamed over the destination, so a failed export leaves any
    /// existing file at `dest_file` intact instead of a truncated one.
    pub fn export_all_csv(history: &[RunRecord], dest_file: &Path) -> Result<()> {
        let mut buf = Vec::new();
        {
            let mut writer = csv::Writer::from_writer(&mut buf);
            writer.write_record([
                "id",
                "scene_name",
                "scene_starting_checkpoint",
                "scene_requires_mods",
                "scene_macro_hash",
                "runner",
                "started_at",
                "duration_s",
                "build",
                "build_dirty",
                "driver_version",
                "settings_snapshot",
                "effective_settings",
                "registry_kind",
                "registry_source_url",
                "settings_ini_path",
                "runner_root",
                "cpu_name",
                "gpu_name",
                "gpu_vram_total_mb",
                "ram_total_mb",
                "os",
                "avg_fps",
                "min_fps",
                "max_fps",
                "low_1pct_fps",
                "low_0_1pct_fps",
                "frame_ms_p50",
                "frame_ms_p95",
                "frame_ms_p99",
                "avg_cpu_process_percent",
                "peak_cpu_process_percent",
                "avg_cpu_system_percent",
                "avg_vram_mb",
                "peak_vram_mb",
                "vram_budget_mb",
                "avg_ram_process_mb",
                "peak_ram_process_mb",
                "hitch_count",
                "hitch_total_extra_ms",
                "worst_hitch_ms",
                // The NVIDIA GPU avg/peak stats `Stats.gpu` carries — every
                // stat means every stat, so a metric that never had a real
                // reading this run writes an empty cell (never 0).
                "gpu_avg_util_percent",
                "gpu_peak_util_percent",
                "gpu_avg_power_watts",
                "gpu_peak_power_watts",
                "gpu_avg_core_clock_mhz",
                "gpu_peak_core_clock_mhz",
                "gpu_avg_mem_clock_mhz",
                "gpu_peak_mem_clock_mhz",
                "gpu_avg_temp_c",
                "gpu_peak_temp_c",
            ])?;
            for r in history {
                writer.write_record([
                    r.id.clone(),
                    r.scene_name.clone(),
                    r.scene_starting_checkpoint.clone(),
                    r.scene_requires_mods.join("; "),
                    r.scene_macro_hash.clone(),
                    // The descriptor's slug, which is the serde wire token
                    // (LayerId is `#[serde(rename_all = "lowercase")]`) and is
                    // pinned against serde's real output by
                    // `runner::tests::descriptor_ids_match_the_serde_wire_tokens`
                    // — so the CSV matches what run.json stores.
                    r.runner
                        .map(|x| x.descriptor().id)
                        .unwrap_or_default()
                        .to_string(),
                    r.started_at.clone(),
                    r.stats.duration_s.to_string(),
                    r.build.short(),
                    r.build.git_dirty.to_string(),
                    r.driver_version.clone().unwrap_or_default(),
                    join_settings(&r.settings_snapshot),
                    r.effective_settings
                        .as_ref()
                        .map_or_else(String::new, |e| join_settings(&e.values)),
                    r.effective_settings
                        .as_ref()
                        .map(|e| match e.registry.kind {
                            RegistryKind::Vendored => "vendored",
                            RegistryKind::Override => "override",
                        })
                        .unwrap_or_default()
                        .to_string(),
                    r.effective_settings
                        .as_ref()
                        .and_then(|e| e.registry.source_url.clone())
                        .unwrap_or_default(),
                    r.effective_settings
                        .as_ref()
                        .and_then(|e| e.settings_ini_path.clone())
                        .unwrap_or_default(),
                    r.effective_settings
                        .as_ref()
                        .and_then(|e| e.runner_root.clone())
                        .unwrap_or_default(),
                    r.hardware.cpu_name.clone(),
                    r.hardware.gpu_name.clone(),
                    format!("{:.0}", r.hardware.gpu_vram_total_mb),
                    format!("{:.0}", r.hardware.ram_total_mb),
                    r.hardware.os.clone(),
                    format!("{:.2}", r.stats.avg_fps),
                    format!("{:.2}", r.stats.min_fps),
                    format!("{:.2}", r.stats.max_fps),
                    format!("{:.2}", r.stats.low_1pct_fps),
                    format!("{:.2}", r.stats.low_0_1pct_fps),
                    format!("{:.2}", r.stats.frame_ms_p50),
                    format!("{:.2}", r.stats.frame_ms_p95),
                    format!("{:.2}", r.stats.frame_ms_p99),
                    format!("{:.1}", r.stats.avg_cpu_process_percent),
                    format!("{:.1}", r.stats.peak_cpu_process_percent),
                    format!("{:.1}", r.stats.avg_cpu_system_percent),
                    format!("{:.0}", r.stats.avg_vram_mb),
                    format!("{:.0}", r.stats.peak_vram_mb),
                    r.stats
                        .vram_budget_mb
                        .map_or_else(String::new, |v| format!("{v:.0}")),
                    format!("{:.0}", r.stats.avg_ram_process_mb),
                    format!("{:.0}", r.stats.peak_ram_process_mb),
                    r.stats.hitch_count.to_string(),
                    format!("{:.1}", r.stats.hitch_total_extra_ms),
                    format!("{:.1}", r.stats.worst_hitch_ms),
                    r.stats
                        .gpu
                        .avg_util_percent
                        .map_or_else(String::new, |v| format!("{:.1}", v)),
                    r.stats
                        .gpu
                        .peak_util_percent
                        .map_or_else(String::new, |v| format!("{:.1}", v)),
                    r.stats
                        .gpu
                        .avg_power_watts
                        .map_or_else(String::new, |v| format!("{:.1}", v)),
                    r.stats
                        .gpu
                        .peak_power_watts
                        .map_or_else(String::new, |v| format!("{:.1}", v)),
                    r.stats
                        .gpu
                        .avg_core_clock_mhz
                        .map_or_else(String::new, |v| format!("{:.0}", v)),
                    r.stats
                        .gpu
                        .peak_core_clock_mhz
                        .map_or_else(String::new, |v| format!("{:.0}", v)),
                    r.stats
                        .gpu
                        .avg_mem_clock_mhz
                        .map_or_else(String::new, |v| format!("{:.0}", v)),
                    r.stats
                        .gpu
                        .peak_mem_clock_mhz
                        .map_or_else(String::new, |v| format!("{:.0}", v)),
                    r.stats
                        .gpu
                        .avg_temp_c
                        .map_or_else(String::new, |v| format!("{:.1}", v)),
                    r.stats
                        .gpu
                        .peak_temp_c
                        .map_or_else(String::new, |v| format!("{:.1}", v)),
                ])?;
            }
            writer.flush()?;
        }
        write_atomic(dest_file, &buf)
    }
}

/// Serializes rows to CSV bytes in memory (same writer defaults as
/// `csv::Writer::from_path`, so the bytes are identical) so they can go
/// through [`write_atomic`] instead of truncating the target directly.
fn csv_bytes<T: serde::Serialize>(rows: &[T]) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    let mut writer = csv::Writer::from_writer(&mut buf);
    for row in rows {
        writer.serialize(row)?;
    }
    writer.flush()?;
    // End the borrow on `buf` before moving it out — `Writer`'s Drop may
    // touch the borrowed sink.
    drop(writer);
    Ok(buf)
}

/// Renders a settings map as one CSV cell: `key=value` pairs joined with
/// "; ", in the map's (sorted) key order, so the cell is deterministic and
/// a spreadsheet can split it back into pairs. Empty map → empty cell.
fn join_settings(values: &std::collections::BTreeMap<String, String>) -> String {
    values
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// The slug rule, shared with the demo fake backend (`runIdSlug` in
/// frontend/src/demo.ts) and pinned by the shared vectors in
/// frontend/src/test-vectors/demo-vectors.json: ASCII-only lowercasing
/// (`to_ascii_lowercase` leaves every non-ASCII character untouched), every
/// Unicode alphanumeric survives, anything else becomes '-', and leading /
/// trailing '-' are trimmed.
pub(crate) fn run_id_slug(scene_name: &str) -> String {
    let slug: String = scene_name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    slug.trim_matches('-').to_string()
}

/// Joins a stamp and a slug into an id: the stamp alone when the slug
/// collapsed to empty, otherwise `{stamp}_{slug}`. Shared with the demo
/// mirror (`buildRunId` in frontend/src/demo.ts).
pub(crate) fn build_run_id(stamp: &str, slug: &str) -> String {
    if slug.is_empty() {
        stamp.to_string()
    } else {
        format!("{stamp}_{slug}")
    }
}

/// A filesystem- and sort-friendly run id: `2026-12-16_193045_night-market-circuit`.
pub fn make_run_id(scene_name: &str) -> String {
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H%M%S").to_string();
    build_run_id(&stamp, &run_id_slug(scene_name))
}

/// Rejects a run id that could escape the store root or corrupt the
/// filesystem. Ids built by [`make_run_id`] are timestamps plus a slug of
/// alphanumerics/`-` and always pass; the check exists for the ids that
/// DON'T come from here — an imported `run.json` carries whatever id its
/// author wrote, and the frontend echoes ids back for load/delete. Without
/// this, a crafted `"..\x"` or absolute id would make `run_dir` point
/// outside the store, and `delete`'s `remove_dir_all` would wipe whatever
/// it landed on. Rejected: empty, `.`/any `..` substring, `/` or `\`,
/// control characters, any `:` (drive prefixes AND NTFS alternate data
/// streams — `foo:bar` resolves against `foo`, not to a directory named
/// `foo:bar`), trailing `.`/space (Win32 strips them per path component,
/// so `foo.` and `foo` are the same directory — two ids, one target), and
/// Windows reserved device names (`CON`, `NUL`, `COM1`…, with or without
/// an extension — those aren't directories at all).
///
/// `pub(crate)` so [`crate::ab_test::AbTestStore`] can reuse the exact same
/// chokepoint for A/B session ids — one validation rule, not two.
pub(crate) fn validate_run_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err("run id is empty".to_string());
    }
    if id == "." || id.contains("..") {
        return Err("run id may not be '.' or contain '..'".to_string());
    }
    if id.contains('/') || id.contains('\\') {
        return Err("run id may not contain path separators".to_string());
    }
    if id.chars().any(|c| c.is_control()) {
        return Err("run id may not contain control characters".to_string());
    }
    if id.contains(':') {
        return Err("run id may not contain ':'".to_string());
    }
    if id.ends_with('.') || id.ends_with(' ') {
        return Err("run id may not end with '.' or a space".to_string());
    }
    if is_reserved_device_name(id) {
        return Err("run id may not be a Windows reserved device name".to_string());
    }
    Ok(())
}

/// Windows reserved device names — case-insensitive, and the name still
/// refers to the device when an extension follows (`CON.txt`). The id's
/// extension part is everything after the first `.`. Shared with
/// [`crate::input_macro::scene`]'s scene-name sanitization, which has the
/// same reserved-name hazard once a `.vmacro.json` suffix is appended.
pub(crate) fn is_reserved_device_name(id: &str) -> bool {
    let base = id.split('.').next().unwrap_or(id).to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::{
        BottleneckSummary, EffectiveSettings, GpuStatsSummary, LowPctPoint, NO_DEFAULT_TEXT,
        RegistryKind, RegistrySource, RunRecord, RunStore, SEGMENT_COUNT, Stats, build_run_id,
        compute_segments, low_pct_over_time, make_run_id, run_id_slug, scene_identities_match,
        validate_run_id,
    };
    use crate::build_identity::BuildIdentity;
    use crate::hardware::HardwareInfo;
    use crate::metrics::{FrameSourceKind, Hitch, Snapshot};
    use crate::runner::LayerId;

    /// A snapshot with only the fields `Stats::compute` reads set to known
    /// values, so the arithmetic is easy to check by hand. VRAM is valid by
    /// default (a healthy monitor); the vram-availability tests build their
    /// own invalid samples.
    fn snapshot(t_ms: u64, fps: f64, frame_ms: f64) -> Snapshot {
        Snapshot {
            t_ms,
            fps,
            frame_ms,
            cpu_process_percent: 0.0,
            cpu_system_percent: 0.0,
            ram_process_mb: 0.0,
            ram_system_used_mb: 0.0,
            vram_used_mb: 0.0,
            vram_budget_mb: 0.0,
            vram_valid: true,
            gpu: crate::gpu_telemetry::GpuTelemetry::default(),
        }
    }

    /// A representative record exercising every field, including the ones
    /// added after the first run.json format (macro hash, runner).
    fn sample_record() -> RunRecord {
        RunRecord {
            id: "2026-12-16_193045_downtown-drive".to_string(),
            scene_name: "Downtown Drive".to_string(),
            scene_starting_checkpoint: "Downtown bookmark".to_string(),
            scene_requires_mods: vec!["Kerosene".to_string()],
            scene_macro_hash: "9f2c7ab1d3e54068a1c9de7f0b2a4c6d".to_string(),
            scene_fingerprint: "7d4e1b9c2f8a3e6d5c0b9a8f7e6d5c4b3a291807f6e5d4c3b2a1908f7e6d5c4b"
                .to_string(),
            runner: Some(LayerId::VODKA),
            started_at: "2026-12-16T19:30:45-05:00".to_string(),
            duration_s: 78.4,
            frame_source: Some(FrameSourceKind::PresentMon),
            target_exe: "game_scarlett_master.exe".to_string(),
            build: BuildIdentity {
                git_describe: Some("v0.4.2".to_string()),
                git_commit: Some("8f3a1c9".to_string()),
                git_dirty: false,
                exe_blake3: Some("a1b2c3".to_string()),
                exe_size_bytes: Some(15728640),
                exe_modified: Some("2026-12-10 18:22:41".to_string()),
                label: Some("v0.4.2".to_string()),
            },
            hardware: HardwareInfo {
                cpu_name: "Test CPU".to_string(),
                logical_cores: 16,
                physical_cores: 8,
                ram_total_mb: 32768.0,
                os: "Windows 11".to_string(),
                gpu_name: "Test GPU".to_string(),
                gpu_vram_total_mb: 16384.0,
                tool_version: "1.0".to_string(),
            },
            driver_version: Some("GeForce 566.36".to_string()),
            settings_snapshot: std::collections::BTreeMap::from([(
                "resolution".to_string(),
                "1920x1080".to_string(),
            )]),
            effective_settings: Some(EffectiveSettings {
                values: std::collections::BTreeMap::from([
                    ("resolution".to_string(), "1920x1080".to_string()),
                    ("hdr".to_string(), NO_DEFAULT_TEXT.to_string()),
                ]),
                settings_ini_path: Some("C:\\VODKA\\data\\settings.ini".to_string()),
                runner_root: Some("C:\\VODKA".to_string()),
                registry: RegistrySource {
                    kind: RegistryKind::Vendored,
                    source_url: None,
                    fetched_at: None,
                },
            }),
            ran_with_creator_settings: false,
            launch_summary: Some("console · 1920x1080 · dlss quality · rt on".to_string()),
            ab_test_id: Some("2026-12-16_190000_build-compare".to_string()),
            arm_id: Some("a".to_string()),
            matrix_weather: Some("am_rain".to_string()),
            stats: Stats {
                sample_count: 1200,
                duration_s: 78.4,
                avg_fps: 98.0,
                min_fps: 60.0,
                max_fps: 144.0,
                low_1pct_fps: 70.0,
                low_0_1pct_fps: 65.0,
                frame_ms_p50: 10.2,
                frame_ms_p95: 14.0,
                frame_ms_p99: 16.5,
                avg_cpu_process_percent: 30.0,
                peak_cpu_process_percent: 55.0,
                avg_cpu_system_percent: 10.0,
                avg_vram_mb: 8000.0,
                peak_vram_mb: 9000.0,
                vram_budget_mb: Some(9000.0),
                vram_available: true,
                avg_ram_process_mb: 4000.0,
                peak_ram_process_mb: 5000.0,
                hitch_count: 3,
                hitch_total_extra_ms: 45.0,
                worst_hitch_ms: 20.0,
                gpu: crate::run_record::GpuStatsSummary::default(),
                bottleneck: crate::run_record::BottleneckSummary::default(),
            },
            contaminated: false,
            background_stats: None,
            low_pct_history: Vec::new(),
        }
    }

    /// A run under a layer this VIceBench doesn't know is still a run.
    #[test]
    fn a_run_of_an_unknown_layer_still_loads() {
        let mut json = serde_json::to_value(sample_record()).unwrap();
        json["runner"] = "someone-elses".into();
        let record: RunRecord = serde_json::from_value(json).unwrap();
        assert_eq!(record.runner, None);
        assert_eq!(record.id, sample_record().id);
    }

    /// `run.json` is the one artifact users keep on disk and re-import years
    /// later, so its serialization must round-trip exactly — and the runner
    /// token must stay the lowercase string the frontend and older files use.
    #[test]
    fn run_record_round_trips_through_json() {
        let record = sample_record();
        let json = serde_json::to_string(&record).unwrap();
        assert!(
            json.contains("\"runner\":\"vodka\""),
            "runner should be lowercase: {json}"
        );

        let back: RunRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, record.id);
        assert_eq!(back.runner, Some(LayerId::VODKA));
        assert_eq!(back.scene_macro_hash, record.scene_macro_hash);
        assert_eq!(back.driver_version, record.driver_version);
        assert_eq!(back.stats.avg_fps, record.stats.avg_fps);
        assert_eq!(back.settings_snapshot, record.settings_snapshot);
        assert_eq!(back.effective_settings, record.effective_settings);
        assert_eq!(back.ab_test_id, record.ab_test_id);
        assert_eq!(back.arm_id, record.arm_id);
    }

    /// `save` must land `run.json` via temp-then-rename: the file is whole
    /// or absent, and no `.tmp` sibling is left behind. Re-saving the same
    /// id (an overwrite) must also succeed — the rename replaces the old
    /// file rather than failing on an existing target.
    #[test]
    fn run_store_save_writes_atomically_and_leaves_no_temp_file() {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root =
            std::env::temp_dir().join(format!("vicebench-atomic-{}-{n}", std::process::id()));
        let store = RunStore::new(root.clone());

        let record = sample_record();
        let dir = store.save(&record, &[], &[]).unwrap();
        let run_json = dir.join("run.json");
        assert!(run_json.exists(), "run.json should exist after save");
        let back: RunRecord =
            serde_json::from_str(&std::fs::read_to_string(&run_json).unwrap()).unwrap();
        assert_eq!(back.id, record.id);

        // No `.tmp` sibling may survive a successful save.
        assert!(
            !dir.join("run.json.tmp").exists(),
            "temp file must be renamed away, not left behind"
        );

        // Overwrite the same id: rename must replace, not error.
        let dir2 = store.save(&record, &[], &[]).unwrap();
        assert_eq!(dir, dir2);
        assert!(run_json.exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    /// `samples.csv` round-trips through save/load: the nested `gpu`
    /// telemetry flattens into `gpu_*` columns and comes back intact —
    /// unavailable readings stay `None` (empty columns), never 0.
    #[test]
    fn samples_csv_round_trips_with_gpu_telemetry() {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!(
            "vicebench-samples-roundtrip-{n}-{}",
            std::process::id()
        ));
        let store = RunStore::new(root.clone());

        let mut s = snapshot(0, 60.0, 16.6);
        s.gpu = crate::gpu_telemetry::GpuTelemetry {
            util_percent: Some(42.0),
            power_watts: Some(43.5),
            core_clock_mhz: Some(2640),
            mem_clock_mhz: Some(10251),
            temp_c: Some(44.0),
        };
        let record = sample_record();
        let dir = store.save(&record, &[s], &[]).unwrap();

        let csv_text = std::fs::read_to_string(dir.join("samples.csv")).unwrap();
        assert!(
            csv_text.contains("gpu_util_percent"),
            "the gpu columns must be present: {csv_text}"
        );

        let back = store.load_samples(&record.id).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].gpu, s.gpu);
        assert_eq!(back[0].t_ms, s.t_ms);
        assert_eq!(back[0].fps, s.fps);
        assert_eq!(back[0].vram_valid, s.vram_valid);

        let _ = std::fs::remove_dir_all(&root);
    }

    /// `samples.csv` written before the `gpu_*` columns existed (and before
    /// `vram_valid`) must still parse: the flattened columns are additive,
    /// and missing ones deserialize as unavailable readings / valid VRAM.
    #[test]
    fn samples_csv_without_newer_columns_still_parses() {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root =
            std::env::temp_dir().join(format!("vicebench-samples-old-{n}-{}", std::process::id()));
        let store = RunStore::new(root.clone());
        let record = sample_record();
        let dir = store.run_dir(&record.id).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        // The oldest format: no `vram_valid`, no `gpu_*` columns.
        std::fs::write(
            dir.join("samples.csv"),
            "t_ms,fps,frame_ms,cpu_process_percent,cpu_system_percent,ram_process_mb,ram_system_used_mb,vram_used_mb\n0,60.0,16.6,0.0,0.0,0.0,0.0,0.0\n",
        )
        .unwrap();

        let back = store.load_samples(&record.id).unwrap();
        assert_eq!(back.len(), 1);
        assert!(back[0].vram_valid, "pre-vram_valid files parse as valid");
        assert_eq!(
            back[0].gpu,
            crate::gpu_telemetry::GpuTelemetry::default(),
            "missing gpu columns parse as unavailable readings"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// A corrupt `run.json` must not just silently shrink History: `list`
    /// drops it like before (for callers that don't care), but
    /// `list_with_failures` reports it instead of a finished run vanishing
    /// with no signal. Regression guard for the C2 fix.
    #[test]
    fn list_with_failures_reports_unparseable_runs_separately() {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root =
            std::env::temp_dir().join(format!("vicebench-listfail-{}-{n}", std::process::id()));
        let store = RunStore::new(root.clone());
        store.save(&sample_record(), &[], &[]).unwrap();

        // A second, corrupt run folder: a truncated `run.json`, as a crash
        // mid-write would leave behind if it landed between `write_atomic`'s
        // temp-file write and its rename (or before that guard existed).
        let corrupt_dir = root.join("2026-12-16_190000_corrupt");
        std::fs::create_dir_all(&corrupt_dir).unwrap();
        std::fs::write(
            corrupt_dir.join("run.json"),
            r#"{"id":"2026-12-16_190000_cor"#,
        )
        .unwrap();

        // `list` keeps its old shape: just the readable runs.
        assert_eq!(store.list().len(), 1);

        // `list_with_failures` surfaces the corrupt one as a count.
        let (records, failed) = store.list_with_failures();
        assert_eq!(records.len(), 1);
        assert_eq!(failed, 1, "the truncated run.json must count as a failure");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// An interrupted save must never leave a LISTED run with missing or
    /// partial CSVs: `run.json` — the file History lists runs by — is
    /// committed LAST, after both CSVs land atomically. Blocking either CSV's
    /// staging temp with a directory makes that write fail; the run must then
    /// be absent from `list()` (no `run.json` committed), not present with a
    /// broken frame graph.
    #[test]
    fn run_store_save_commits_run_json_last() {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let record = sample_record();

        // Case 1: the samples.csv temp is blocked by a directory — the save
        // must fail before hitches.csv and run.json are touched.
        let root = std::env::temp_dir().join(format!(
            "vicebench-run-csv-order-a-{n}-{}",
            std::process::id()
        ));
        let store = RunStore::new(root.clone());
        let dir = store.run_dir(&record.id).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir(dir.join("samples.csv.tmp")).unwrap();

        let result = store.save(&record, &[snapshot(0, 60.0, 16.6)], &[]);
        assert!(
            result.is_err(),
            "save must fail when samples.csv cannot be staged"
        );
        assert!(
            !dir.join("run.json").exists(),
            "run.json must not be committed before the CSVs land"
        );
        assert!(
            !dir.join("samples.csv").exists(),
            "no partial samples.csv may exist"
        );
        assert!(
            !dir.join("hitches.csv").exists(),
            "hitches.csv must not be written yet"
        );
        assert!(
            store.list().is_empty(),
            "the interrupted run must not appear in History"
        );
        let _ = std::fs::remove_dir_all(&root);

        // Case 2: samples.csv stages fine but hitches.csv is blocked —
        // run.json still must not be committed.
        let root = std::env::temp_dir().join(format!(
            "vicebench-run-csv-order-b-{n}-{}",
            std::process::id()
        ));
        let store = RunStore::new(root.clone());
        let dir = store.run_dir(&record.id).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir(dir.join("hitches.csv.tmp")).unwrap();

        let result = store.save(&record, &[snapshot(0, 60.0, 16.6)], &[]);
        assert!(
            result.is_err(),
            "save must fail when hitches.csv cannot be staged"
        );
        assert!(
            !dir.join("run.json").exists(),
            "run.json must not be committed before the CSVs land"
        );
        assert!(
            store.list().is_empty(),
            "the interrupted run must not appear in History"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A failed export must not destroy a previous export at the destination:
    /// the CSV is staged into a sibling temp and renamed over the target, so
    /// a mid-write failure leaves the old file's bytes intact.
    #[test]
    fn export_all_csv_keeps_existing_file_on_failure() {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root =
            std::env::temp_dir().join(format!("vicebench-export-csv-{n}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let dest = root.join("history.csv");
        std::fs::write(&dest, b"previous export bytes").unwrap();
        // Block the staging temp with a directory so the atomic write fails.
        std::fs::create_dir(root.join("history.csv.tmp")).unwrap();

        let result = RunStore::export_all_csv(&[sample_record()], &dest);
        assert!(
            result.is_err(),
            "export must fail when the temp cannot be staged"
        );
        assert_eq!(
            std::fs::read(&dest).unwrap(),
            b"previous export bytes",
            "the previous export must survive a failed export"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The bulk CSV carries the NVIDIA GPU avg/peak stats too — "every stat"
    /// means every stat. A metric that never had a real reading writes an
    /// empty cell (never 0); recorded ones write their formatted value.
    #[test]
    fn export_all_csv_carries_gpu_stats_columns() {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root =
            std::env::temp_dir().join(format!("vicebench-export-gpu-{n}-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();

        // One run with no GPU readings at all: the gpu_* cells stay empty.
        let dest = root.join("history.csv");
        RunStore::export_all_csv(&[sample_record()], &dest).unwrap();
        let csv = std::fs::read_to_string(&dest).unwrap();
        let mut lines = csv.lines();
        let header = lines.next().unwrap();
        assert!(header.contains("gpu_avg_util_percent"));
        assert!(header.contains("gpu_peak_temp_c"));
        let row = lines.next().unwrap();
        assert!(
            row.ends_with(&",".repeat(10)),
            "unavailable gpu stats must write empty cells, got: {row}"
        );

        // One run with readings: the values land in the right columns.
        let mut recorded = sample_record();
        recorded.stats.gpu = GpuStatsSummary {
            avg_util_percent: Some(38.5),
            peak_util_percent: Some(99.0),
            avg_power_watts: Some(41.2),
            peak_power_watts: Some(55.5),
            avg_core_clock_mhz: Some(2580.0),
            peak_core_clock_mhz: Some(2700.0),
            avg_mem_clock_mhz: Some(10251.0),
            peak_mem_clock_mhz: Some(10251.0),
            avg_temp_c: Some(43.5),
            peak_temp_c: Some(51.0),
        };
        let dest2 = root.join("recorded.csv");
        RunStore::export_all_csv(&[recorded], &dest2).unwrap();
        let csv2 = std::fs::read_to_string(&dest2).unwrap();
        let row2 = csv2.lines().nth(1).unwrap();
        assert!(
            row2.contains("38.5,99.0,41.2,55.5,2580,2700,10251,10251,43.5,51.0"),
            "recorded gpu stats must be formatted into the columns, got: {row2}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// A run.json saved before `scene_macro_hash` / `runner` existed omits
    /// those fields; `#[serde(default)]` must fill them in so History still
    /// lists the old run instead of silently dropping it.
    #[test]
    fn run_record_loads_from_old_format_without_newer_fields() {
        let old = r#"{
            "id": "2026-12-01_120000_legacy",
            "scene_name": "Legacy Scene",
            "started_at": "2026-12-01T12:00:00-05:00",
            "duration_s": 60.0,
            "frame_source": "PresentMon",
            "target_exe": "game_scarlett_master.exe",
            "build": {"git_describe": null, "git_commit": null, "git_dirty": false, "exe_blake3": null, "exe_size_bytes": null, "exe_modified": null, "label": null},
            "hardware": {"cpu_name": "x", "logical_cores": 8, "physical_cores": 4, "ram_total_mb": 16384.0, "os": "Windows", "gpu_name": "y", "gpu_vram_total_mb": 8192.0, "tool_version": "1.0"},
            "driver_version": null,
            "settings_snapshot": {},
            "launch_summary": null,
            "stats": {"sample_count": 0, "duration_s": 0.0, "avg_fps": 0.0, "min_fps": 0.0, "max_fps": 0.0, "low_1pct_fps": 0.0, "low_0_1pct_fps": 0.0, "frame_ms_p50": 0.0, "frame_ms_p95": 0.0, "frame_ms_p99": 0.0, "avg_cpu_process_percent": 0.0, "peak_cpu_process_percent": 0.0, "avg_cpu_system_percent": 0.0, "avg_vram_mb": 0.0, "peak_vram_mb": 0.0, "avg_ram_process_mb": 0.0, "peak_ram_process_mb": 0.0, "hitch_count": 0, "hitch_total_extra_ms": 0.0, "worst_hitch_ms": 0.0}
        }"#;
        let record: RunRecord = serde_json::from_str(old).unwrap();
        assert_eq!(record.id, "2026-12-01_120000_legacy");
        assert_eq!(record.runner, None);
        assert_eq!(record.scene_macro_hash, "");
        assert_eq!(record.scene_fingerprint, "");
        assert_eq!(record.scene_starting_checkpoint, "");
        assert!(record.scene_requires_mods.is_empty());
        assert_eq!(record.ab_test_id, None);
        assert_eq!(record.arm_id, None);
        assert!(record.low_pct_history.is_empty());
    }

    #[test]
    fn low_pct_over_time_with_no_samples_is_empty() {
        assert_eq!(low_pct_over_time(&[], 5_000), Vec::<LowPctPoint>::new());
    }

    /// It used to never finish on this: the difference wrapped round.
    #[test]
    fn low_pct_over_time_ends_when_a_row_lands_before_the_first() {
        let samples = [1_000, 600, 7_000].map(|t| snapshot(t, 60.0, 16.6));
        let points = low_pct_over_time(&samples, 5_000);
        assert_eq!(points.len(), 2);
    }

    #[test]
    fn low_pct_over_time_one_bucket_when_the_run_is_shorter_than_the_bucket() {
        let samples = vec![snapshot(0, 60.0, 16.6), snapshot(1_000, 55.0, 18.0)];
        let points = low_pct_over_time(&samples, 5_000);
        assert_eq!(points.len(), 1);
        assert_eq!(points[0].t_ms, 1_000);
    }

    /// The point of this function: a bucket's own low-percentile figure, not
    /// a cumulative-so-far one — a single rough bucket surrounded by smooth
    /// ones must show up as rough in its own point, not get diluted by the
    /// calm samples elsewhere in the run.
    #[test]
    fn low_pct_over_time_reports_each_buckets_own_low_not_a_cumulative_one() {
        // Bucket 0 (0-5000ms): all smooth, 60 fps. Bucket 1 (5000-10000ms):
        // one bad frame (20 fps) among otherwise-smooth 60 fps samples.
        let mut samples: Vec<_> = (0..10).map(|i| snapshot(i * 500, 60.0, 16.6)).collect();
        samples.push(snapshot(7_000, 20.0, 50.0));
        samples.sort_by_key(|s| s.t_ms);
        let points = low_pct_over_time(&samples, 5_000);
        assert_eq!(points.len(), 2);
        // The calm first bucket's low is still ~60 — the second bucket's bad
        // frame hasn't leaked backward into it.
        assert_eq!(points[0].low_1pct_fps, 60.0);
        // The rough second bucket's low reflects its own bad frame, not an
        // average diluted by the whole run's mostly-smooth samples.
        assert_eq!(points[1].low_1pct_fps, 20.0);
    }

    /// The single comparability rule every site compares on: strict
    /// fingerprint when both sides carry one, content-hash fallback when
    /// either side predates fingerprints.
    #[test]
    fn scene_identities_match_is_strict_then_legacy_falls_back() {
        // Both sides fingerprinted: the fingerprint decides, not the hash.
        assert!(scene_identities_match("h1", "fp-a", "h1", "fp-a"));
        assert!(!scene_identities_match("h1", "fp-a", "h1", "fp-b"));
        // Either side legacy (empty fingerprint): fall back to the hash.
        assert!(scene_identities_match("h1", "", "h1", "fp-a"));
        assert!(scene_identities_match("h1", "fp-a", "h1", ""));
        assert!(scene_identities_match("h1", "", "h1", ""));
        assert!(!scene_identities_match("h1", "", "h2", ""));
        assert!(!scene_identities_match("h1", "fp-a", "h2", ""));
    }

    /// Every id `make_run_id` produces must pass — the validator can't reject
    /// the app's own ids, or saving a run would break.
    #[test]
    fn make_run_id_output_is_always_valid() {
        for name in [
            "Night Market Circuit",
            "Downtown Drive",
            "!!!", // slug collapses to empty → timestamp only
            "a",
            "Port of Vice City — Night Cruise",
        ] {
            let id = make_run_id(name);
            assert!(validate_run_id(&id).is_ok(), "id {id:?} should be valid");
        }
    }

    /// The traversal/escape shapes the audit flagged must all be rejected.
    #[test]
    fn dangerous_ids_are_rejected() {
        for bad in [
            "",            // empty
            "..",          // parent dir
            ".",           // the store root itself
            "a..b",        // contains ".."
            "..\\x",       // Windows traversal
            "../x",        // POSIX traversal
            "/etc",        // absolute POSIX
            "C:\\Windows", // absolute Windows
            "C:foo",       // drive-relative Windows
            "foo:bar",     // NTFS alternate data stream
            "a\\b",        // backslash separator
            "a\nb",        // control char (newline)
            "a\0b",        // NUL
            "run.",        // trailing dot — Win32 strips it, collides with "run"
            "run ",        // trailing space — same collision
            "CON",         // reserved device name
            "nul.txt",     // reserved name with extension
        ] {
            assert!(
                validate_run_id(bad).is_err(),
                "id {bad:?} should be rejected"
            );
        }
    }

    /// Ordinary legitimate ids pass.
    #[test]
    fn ordinary_ids_are_accepted() {
        for good in [
            "2026-12-16_193045_night-market-circuit",
            "2026-12-16_193045",
            "run_abc123",
            "some-imported_id-deadbeef",
        ] {
            assert!(
                validate_run_id(good).is_ok(),
                "id {good:?} should be accepted"
            );
        }
    }

    /// The shared demo vectors pin the slug rule, the id-build rule, the
    /// validation rules, and the RFC3339 shape. The frontend asserts the same
    /// file against the demo fake backend's mirrors under vitest
    /// (frontend/src/test-vectors/demo-parity.test.ts) — if the two
    /// implementations drift, one of the two suites fails.
    #[test]
    fn demo_id_vectors_match_rust() {
        use serde::Deserialize;

        #[derive(Deserialize)]
        struct Case {
            name: String,
            input: serde_json::Value,
            expected: serde_json::Value,
        }

        #[derive(Deserialize)]
        struct Section {
            cases: Vec<Case>,
        }

        #[derive(Deserialize)]
        struct Vectors {
            slug: Section,
            build: Section,
            validate: Section,
            rfc3339: Section,
        }

        let raw = include_str!("../../frontend/src/test-vectors/demo-vectors.json");
        let vectors: Vectors = serde_json::from_str(raw).expect("shared demo vectors must parse");
        assert!(
            !vectors.slug.cases.is_empty(),
            "the shared vector file must not be empty"
        );

        for case in &vectors.slug.cases {
            let input = case
                .input
                .as_str()
                .expect("slug case input must be a string");
            let expected = case
                .expected
                .as_str()
                .expect("slug case expected must be a string");
            assert_eq!(run_id_slug(input), expected, "slug case {}", case.name);
        }

        for case in &vectors.build.cases {
            let input = case
                .input
                .as_object()
                .expect("build case input must be an object");
            let stamp = input
                .get("stamp")
                .and_then(serde_json::Value::as_str)
                .expect("build case input needs a stamp");
            let slug = input
                .get("slug")
                .and_then(serde_json::Value::as_str)
                .expect("build case input needs a slug");
            let expected = case
                .expected
                .as_str()
                .expect("build case expected must be a string");
            assert_eq!(
                build_run_id(stamp, slug),
                expected,
                "build case {}",
                case.name
            );
        }

        for case in &vectors.validate.cases {
            let input = case
                .input
                .as_str()
                .expect("validate case input must be a string");
            let expected = case
                .expected
                .as_bool()
                .expect("validate case expected must be a bool");
            assert_eq!(
                validate_run_id(input).is_ok(),
                expected,
                "validate case {}",
                case.name
            );
        }

        for case in &vectors.rfc3339.cases {
            let input = case
                .input
                .as_str()
                .expect("rfc3339 case input must be a string");
            let expected = case
                .expected
                .as_str()
                .expect("rfc3339 case expected must be a string");
            let parsed =
                chrono::DateTime::parse_from_rfc3339(input).expect("rfc3339 case input must parse");
            assert_eq!(parsed.to_rfc3339(), expected, "rfc3339 case {}", case.name);
        }
    }

    /// Picking the slowest frames out gives what sorting them all does, to the
    /// last digit: the saved numbers have to match the live ones.
    #[test]
    fn the_lows_are_the_same_without_sorting_everything() {
        let mut seed = 7u64;
        for n in [1usize, 2, 9, 99, 100, 101, 1000, 5003] {
            let fps: Vec<f64> = (0..n)
                .map(|_| {
                    seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                    20.0 + (seed >> 40) as f64 / 97.0 % 400.0
                })
                .collect();
            let samples: Vec<Snapshot> = fps.iter().map(|f| snapshot(0, *f, 1.0)).collect();
            let mut sorted = fps;
            sorted.sort_by(f64::total_cmp);
            assert_eq!(
                super::live_fps_percentile_lows(&samples),
                (
                    super::percentile_low_of_sorted(&sorted, 0.01),
                    super::percentile_low_of_sorted(&sorted, 0.001)
                ),
                "{n} samples"
            );
        }
    }

    /// No samples must produce an all-zero Stats without panicking — this
    /// pins the early-return path in `Stats::compute` (a run stopped before
    /// any frame was sampled still has to produce a record).
    #[test]
    fn stats_of_no_samples_are_all_zero() {
        let stats = Stats::compute(&[], &[]);
        assert_eq!(stats.sample_count, 0);
        assert_eq!(stats.duration_s, 0.0);
        assert_eq!(stats.avg_fps, 0.0);
        assert_eq!(stats.min_fps, 0.0);
        assert_eq!(stats.max_fps, 0.0);
        assert_eq!(stats.low_1pct_fps, 0.0);
        assert_eq!(stats.low_0_1pct_fps, 0.0);
        assert_eq!(stats.frame_ms_p50, 0.0);
        assert_eq!(stats.frame_ms_p95, 0.0);
        assert_eq!(stats.frame_ms_p99, 0.0);
        assert_eq!(stats.avg_cpu_process_percent, 0.0);
        assert_eq!(stats.peak_cpu_process_percent, 0.0);
        assert_eq!(stats.avg_cpu_system_percent, 0.0);
        assert_eq!(stats.avg_vram_mb, 0.0);
        assert_eq!(stats.peak_vram_mb, 0.0);
        assert_eq!(stats.vram_budget_mb, None);
        assert_eq!(stats.avg_ram_process_mb, 0.0);
        assert_eq!(stats.peak_ram_process_mb, 0.0);
        assert_eq!(stats.hitch_count, 0);
        assert_eq!(stats.hitch_total_extra_ms, 0.0);
        assert_eq!(stats.worst_hitch_ms, 0.0);
    }

    /// One sample: duration is zero (first == last timestamp) and every
    /// stat collapses to that single sample — avg == min == max, and all
    /// percentiles (1% low, 0.1% low, p50/p95/p99) equal the sample too.
    /// The fixture's fps and frame_ms are exact reciprocals (and binary-
    /// exact), so the harmonic-mean avg_fps lands on exactly 62.5.
    #[test]
    fn stats_of_a_single_sample_collapse_to_that_sample() {
        let frame_ms = 16.0;
        let samples = [snapshot(1000, 62.5, frame_ms)];
        let stats = Stats::compute(&samples, &[]);
        assert_eq!(stats.sample_count, 1);
        assert_eq!(stats.duration_s, 0.0);
        assert_eq!(stats.avg_fps, 62.5);
        assert_eq!(stats.min_fps, 62.5);
        assert_eq!(stats.max_fps, 62.5);
        assert_eq!(stats.low_1pct_fps, 62.5);
        assert_eq!(stats.low_0_1pct_fps, 62.5);
        assert_eq!(stats.frame_ms_p50, frame_ms);
        assert_eq!(stats.frame_ms_p95, frame_ms);
        assert_eq!(stats.frame_ms_p99, frame_ms);
    }

    /// Avg FPS is the harmonic mean of per-frame rates, not the arithmetic
    /// one: frames [100, 100, 33.3] fps (10, 10, 30 ms) average 77.8 fps
    /// arithmetically but only 60 fps by total-frames-over-total-time.
    /// The arithmetic mean would overstate the rate by ~25% here.
    #[test]
    fn avg_fps_is_harmonic_not_arithmetic_mean() {
        let samples = [
            snapshot(0, 100.0, 10.0),
            snapshot(10, 100.0, 10.0),
            snapshot(20, 33.333_333_333_333_33, 30.0),
        ];
        let stats = Stats::compute(&samples, &[]);
        // 1000 · 3 / (10 + 10 + 30) = 60.0 exactly.
        assert_eq!(stats.avg_fps, 60.0);
    }

    /// `duration_s` spans first→last sample timestamps in seconds — pinned
    /// so the unwrap-free rewrite keeps the exact previous behavior.
    #[test]
    fn stats_duration_spans_first_to_last_sample() {
        let samples = [
            snapshot(1000, 60.0, 16.6),
            snapshot(1500, 60.0, 16.6),
            snapshot(2500, 60.0, 16.6),
        ];
        let stats = Stats::compute(&samples, &[]);
        assert_eq!(stats.duration_s, 1.5);
    }

    /// A run with no real VRAM readings at all — the monitor down, or every
    /// poll failed — must be stamped unavailable: its 0.0 VRAM fields are then
    /// marked meaningless, not persisted as real readings. Pre-fix there was
    /// no flag at all, so the 0.0 sailed into `run.json` as if measured. Both
    /// the main path and the empty-samples early return stamp the flag.
    #[test]
    fn stats_mark_vram_unavailable_when_no_reading_is_real() {
        let failed = Snapshot {
            vram_valid: false,
            gpu: crate::gpu_telemetry::GpuTelemetry::default(),
            ..snapshot(0, 60.0, 16.6)
        };
        let stats = Stats::compute(&[failed], &[]);
        assert!(!stats.vram_available);
        let empty = Stats::compute(&[], &[]);
        assert!(!empty.vram_available);
    }

    /// A poll that fails mid-run must not drag the VRAM stats down: the
    /// failed ticks carry a degraded 0.0, and averaging those in would
    /// persist a misleading average. Only the real readings count, and one
    /// real reading still stamps the run available.
    #[test]
    fn vram_stats_ignore_failed_polls_but_stay_available() {
        let good = Snapshot {
            vram_used_mb: 8000.0,
            vram_budget_mb: 8000.0,
            ..snapshot(0, 60.0, 16.6)
        };
        let failed = Snapshot {
            vram_used_mb: 0.0,
            vram_budget_mb: 0.0,
            vram_valid: false,
            gpu: crate::gpu_telemetry::GpuTelemetry::default(),
            ..snapshot(1000, 60.0, 16.6)
        };
        let stats = Stats::compute(&[good, failed], &[]);
        assert!(stats.vram_available);
        // The average is over the real reading only — not (8000 + 0) / 2.
        assert_eq!(stats.avg_vram_mb, 8000.0);
        assert_eq!(stats.peak_vram_mb, 8000.0);
        // The failed tick still counts as a sample (its FPS/frame data is real).
        assert_eq!(stats.sample_count, 2);
    }

    /// The budget is reported from the latest *valid* reading, not simply the
    /// last sample in the run — a failed poll at the very end (degraded to
    /// 0.0) must not overwrite the real budget an earlier tick reported.
    #[test]
    fn vram_budget_is_the_latest_valid_reading() {
        let good = Snapshot {
            vram_used_mb: 8000.0,
            vram_budget_mb: 12000.0,
            ..snapshot(0, 60.0, 16.6)
        };
        let failed = Snapshot {
            vram_used_mb: 0.0,
            vram_budget_mb: 0.0,
            vram_valid: false,
            gpu: crate::gpu_telemetry::GpuTelemetry::default(),
            ..snapshot(1000, 60.0, 16.6)
        };
        let stats = Stats::compute(&[good, failed], &[]);
        assert_eq!(stats.vram_budget_mb, Some(12000.0));
    }

    /// Old `run.json` files predate the flag; they must deserialize as
    /// available (they were written when VRAM monitoring was assumed healthy)
    /// rather than failing to parse or silently claiming unavailable.
    #[test]
    fn stats_without_the_flag_deserialize_as_available() {
        let json = r#"{
            "sample_count": 0, "duration_s": 0.0, "avg_fps": 0.0, "min_fps": 0.0,
            "max_fps": 0.0, "low_1pct_fps": 0.0, "low_0_1pct_fps": 0.0,
            "frame_ms_p50": 0.0, "frame_ms_p95": 0.0, "frame_ms_p99": 0.0,
            "avg_cpu_process_percent": 0.0, "peak_cpu_process_percent": 0.0,
            "avg_cpu_system_percent": 0.0, "avg_vram_mb": 0.0, "peak_vram_mb": 0.0,
            "avg_ram_process_mb": 0.0, "peak_ram_process_mb": 0.0,
            "hitch_count": 0, "hitch_total_extra_ms": 0.0, "worst_hitch_ms": 0.0
        }"#;
        let stats: Stats = serde_json::from_str(json).unwrap();
        assert!(
            stats.vram_available,
            "a pre-flag record must default to available"
        );
    }

    /// An empty sample series segments into nothing — there is no run to
    /// split, and the detail view must not show phantom segments.
    #[test]
    fn compute_segments_of_no_samples_is_empty() {
        assert!(compute_segments(&[], &[]).is_empty());
    }

    /// A run split into four equal-duration segments: each segment holds the
    /// samples whose timestamp falls in its quarter, the last segment closes
    /// at the run's end, and the frame shares sum to 100%.
    #[test]
    fn compute_segments_splits_by_quartiles_and_closes_at_the_end() {
        // 8 samples over 0–700 ms: quartile boundaries at 0, 175, 350, 525, 700.
        let samples: Vec<Snapshot> = (0..8).map(|i| snapshot(i * 100, 60.0, 16.0)).collect();
        let segments = compute_segments(&samples, &[]);
        assert_eq!(segments.len(), SEGMENT_COUNT);
        // Segment 0: t in [0, 175) → samples at 0, 100.
        assert_eq!(segments[0].stats.sample_count, 2);
        // Segment 1: t in [175, 350) → samples at 200, 300.
        assert_eq!(segments[1].stats.sample_count, 2);
        // Segment 2: t in [350, 525) → samples at 400, 500.
        assert_eq!(segments[2].stats.sample_count, 2);
        // Segment 3: t in [525, 700] → samples at 600, 700 (end inclusive).
        assert_eq!(segments[3].stats.sample_count, 2);
        // Frame shares sum to 100% (each segment has 2 × 16 ms of 8 × 16 ms).
        let share_sum: f64 = segments.iter().map(|s| s.frame_share_percent).sum();
        assert!((share_sum - 100.0).abs() < 1e-9);
        for (i, seg) in segments.iter().enumerate() {
            assert_eq!(seg.index, i);
            assert!((seg.frame_share_percent - 25.0).abs() < 1e-9);
        }
    }

    /// Hitches are attributed to the segment containing their timestamp, so
    /// the per-segment hitch stats line up with the per-segment samples.
    #[test]
    fn compute_segments_attributes_hitches_to_their_segment() {
        let samples: Vec<Snapshot> = (0..8).map(|i| snapshot(i * 100, 60.0, 16.0)).collect();
        // One hitch at t=200 (segment 1) and one at t=600 (segment 3).
        let hitches = [
            Hitch {
                t_ms: 200,
                frame_ms: 50.0,
                over_baseline_ms: 34.0,
            },
            Hitch {
                t_ms: 600,
                frame_ms: 60.0,
                over_baseline_ms: 44.0,
            },
        ];
        let segments = compute_segments(&samples, &hitches);
        assert_eq!(segments[0].stats.hitch_count, 0);
        assert_eq!(segments[1].stats.hitch_count, 1);
        assert_eq!(segments[2].stats.hitch_count, 0);
        assert_eq!(segments[3].stats.hitch_count, 1);
        assert_eq!(segments[3].stats.worst_hitch_ms, 60.0);
    }

    /// A single-sample run still segments into four segments — three empty
    /// (zero samples, zero stats) and one holding the sample. With a zero
    /// duration every boundary collapses onto the sample's timestamp, so the
    /// sample lands in the LAST segment (its range closes at the run's end and
    /// includes the endpoint); the empty segments must not panic and must
    /// report zero stats.
    #[test]
    fn compute_segments_of_one_sample_collapse_to_the_last_segment() {
        let samples = [snapshot(1000, 62.5, 16.0)];
        let segments = compute_segments(&samples, &[]);
        assert_eq!(segments.len(), SEGMENT_COUNT);
        // Zero-duration run: all quartile boundaries are t=1000, so only the
        // last segment's [start, end] range contains the sample.
        assert_eq!(segments[0].stats.sample_count, 0);
        assert_eq!(segments[1].stats.sample_count, 0);
        assert_eq!(segments[2].stats.sample_count, 0);
        assert_eq!(segments[3].stats.sample_count, 1);
    }

    /// A [`Snapshot`] with only the two fields [`crate::bottleneck::classify_tick`]
    /// reads set to known values, so `BottleneckSummary::compute`'s windowed
    /// classification is easy to check by hand.
    fn bottleneck_snapshot(
        t_ms: u64,
        cpu_process_percent: f32,
        gpu_util_percent: Option<f32>,
    ) -> Snapshot {
        Snapshot {
            t_ms,
            fps: 60.0,
            frame_ms: 16.6,
            cpu_process_percent,
            cpu_system_percent: 0.0,
            ram_process_mb: 0.0,
            ram_system_used_mb: 0.0,
            vram_used_mb: 0.0,
            vram_budget_mb: 0.0,
            vram_valid: true,
            gpu: crate::gpu_telemetry::GpuTelemetry {
                util_percent: gpu_util_percent,
                ..Default::default()
            },
        }
    }

    /// No GPU telemetry at all across the whole run (AMD/Intel, or NVML never
    /// came up): every field must be `None`, not a guess from CPU alone.
    #[test]
    fn bottleneck_summary_is_none_when_gpu_util_is_never_available() {
        let samples: Vec<Snapshot> = (0..40)
            .map(|i| bottleneck_snapshot(i * 50, 90.0, None))
            .collect();
        assert_eq!(
            Stats::compute(&samples, &[]).bottleneck,
            BottleneckSummary::default()
        );
    }

    /// A run entirely GPU-bound (every tick >= 95% GPU util) reports 100%
    /// gpu_bound_percent and 0% for the other two.
    #[test]
    fn bottleneck_summary_all_gpu_bound() {
        let samples: Vec<Snapshot> = (0..40)
            .map(|i| bottleneck_snapshot(i * 50, 20.0, Some(99.0)))
            .collect();
        let summary = Stats::compute(&samples, &[]).bottleneck;
        assert_eq!(summary.gpu_bound_percent, Some(100.0));
        assert_eq!(summary.cpu_bound_percent, Some(0.0));
        assert_eq!(summary.balanced_percent, Some(0.0));
    }

    /// A mix of two full ~1s windows (20 ticks each, matching `WINDOW_TICKS`):
    /// one entirely GpuBound, one entirely CpuBound — 50/50 by windowed
    /// majority.
    #[test]
    fn bottleneck_summary_mixed_windows_split_evenly() {
        let mut samples = Vec::new();
        for i in 0..20 {
            samples.push(bottleneck_snapshot(i * 50, 10.0, Some(99.0))); // GpuBound
        }
        for i in 20..40 {
            samples.push(bottleneck_snapshot(i * 50, 95.0, Some(10.0))); // CpuBound
        }
        let summary = Stats::compute(&samples, &[]).bottleneck;
        assert_eq!(summary.gpu_bound_percent, Some(50.0));
        assert_eq!(summary.cpu_bound_percent, Some(50.0));
        assert_eq!(summary.balanced_percent, Some(0.0));
    }

    /// Windows whose majority is `Unknown` (GPU telemetry degraded for that
    /// stretch) are excluded from the percentage base — only windows with a
    /// real verdict count, per `BottleneckSummary::compute`'s doc comment.
    #[test]
    fn bottleneck_summary_excludes_unknown_windows_from_the_percentage_base() {
        let mut samples = Vec::new();
        // One full window (20 ticks) GpuBound.
        for i in 0..20 {
            samples.push(bottleneck_snapshot(i * 50, 10.0, Some(99.0)));
        }
        // One full window (20 ticks) with no GPU data at all (Unknown).
        for i in 20..40 {
            samples.push(bottleneck_snapshot(i * 50, 10.0, None));
        }
        let summary = Stats::compute(&samples, &[]).bottleneck;
        // Only the GpuBound window counts toward the base: 100%, not 50%.
        assert_eq!(summary.gpu_bound_percent, Some(100.0));
        assert_eq!(summary.cpu_bound_percent, Some(0.0));
        assert_eq!(summary.balanced_percent, Some(0.0));
    }

    /// An empty sample set has no bottleneck verdict either.
    #[test]
    fn bottleneck_summary_of_an_empty_run_is_none() {
        assert_eq!(
            Stats::compute(&[], &[]).bottleneck,
            BottleneckSummary::default()
        );
    }
}
