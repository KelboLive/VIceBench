//! Per-tick CPU/GPU-bound classification, on a rolling window so a single
//! noisy tick can't toggle a verdict. Shared by [`crate::run_record::Stats`]'s
//! per-run `BottleneckSummary` (the whole sample array, no hysteresis — see
//! [`windowed_majorities`]) and the dashboard's live badge (computed
//! frontend-side in `frontend/src/lib/bottleneck.ts`, which re-implements
//! [`classify_tick`]/[`windowed_majorities`] in TypeScript rather than adding
//! a wire field, plus its own flip-after-3-windows hysteresis for the live
//! display — see that file's doc comment).
//!
//! Only meaningful when `gpu.util_percent` has real data (NVIDIA + NVML +
//! correctly PCI-reconciled GPU, see [`crate::gpu_telemetry`]). On AMD/Intel,
//! or if GPU telemetry degrades mid-run, a tick classifies as [`TickClass::Unknown`]
//! rather than guessing a verdict from the CPU percentage alone.

use crate::metrics::Snapshot;

/// [`Monitor::poll`](crate::metrics::Monitor::poll) is throttled to ~20 Hz
/// (`min_interval` is 50 ms) — one window's worth of ticks for an ~1 s
/// bucket, matching the design's "bucket into ~1s windows" (see module doc).
pub const TICK_HZ: f64 = 20.0;

/// Ticks per ~1 s classification window, derived from [`TICK_HZ`].
pub const WINDOW_TICKS: usize = TICK_HZ as usize;

/// How many consecutive majority-matching windows (~3 s at [`WINDOW_TICKS`])
/// it takes to flip the LIVE verdict — read and applied by the frontend's
/// hysteresis, not used in the per-run summary (which has no "previous
/// verdict" to flip from). Exported from here anyway so the one number that
/// defines "spike-resistant" lives in one place conceptually, even though
/// Rust and TypeScript can't literally share a constant across the wire.
pub const CONSECUTIVE_WINDOWS_TO_FLIP: usize = 3;

/// One tick's (or one window's majority) classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickClass {
    /// `gpu.util_percent >= 95.0`.
    GpuBound,
    /// `gpu.util_percent` is `Some(v)` with `v < 70.0` AND
    /// `cpu_process_percent >= 80.0`.
    CpuBound,
    /// GPU data present, but neither of the above — the common case.
    Balanced,
    /// `gpu.util_percent` is `None` for this tick: no GPU telemetry to judge
    /// a bottleneck from (non-NVIDIA GPU, no NVML, or this tick's query
    /// failed).
    Unknown,
}

/// Classifies one tick from its two already-sampled numbers. See
/// [`TickClass`]'s variants for the exact thresholds.
pub fn classify_tick(cpu_process_percent: f32, gpu_util_percent: Option<f32>) -> TickClass {
    match gpu_util_percent {
        None => TickClass::Unknown,
        Some(util) if util >= 95.0 => TickClass::GpuBound,
        Some(util) if util < 70.0 && cpu_process_percent >= 80.0 => TickClass::CpuBound,
        Some(_) => TickClass::Balanced,
    }
}

/// The majority classification of one bucket of ticks. `Unknown` is
/// deliberately lowest priority: it only wins when there isn't a single
/// real-class (`GpuBound`/`CpuBound`/`Balanced`) tick in the bucket at all —
/// even a 1-tick real-class count beats any number of `Unknown` ticks — so a
/// bucket with a slight real-class majority over a few dropped-telemetry
/// ticks still reports that class rather than giving up. Among the real
/// classes themselves, ties are broken by a fixed priority — `GpuBound` >
/// `CpuBound` > `Balanced` — so the result is deterministic (a genuine tie
/// between two real classes is rare over ~20 ticks, so which side wins
/// doesn't matter much in practice).
fn majority(classes: &[TickClass]) -> TickClass {
    let mut gpu_bound = 0usize;
    let mut cpu_bound = 0usize;
    let mut balanced = 0usize;
    for class in classes {
        match class {
            TickClass::GpuBound => gpu_bound += 1,
            TickClass::CpuBound => cpu_bound += 1,
            TickClass::Balanced => balanced += 1,
            TickClass::Unknown => {}
        }
    }
    let mut best = TickClass::Unknown;
    let mut best_count = 0usize;
    for (class, count) in [
        (TickClass::GpuBound, gpu_bound),
        (TickClass::CpuBound, cpu_bound),
        (TickClass::Balanced, balanced),
    ] {
        if count > best_count {
            best = class;
            best_count = count;
        }
    }
    best
}

/// Buckets `classes` into fixed `window_ticks`-wide windows (the last window
/// may be shorter) and returns each window's own majority classification —
/// the rolling-window smoothing that keeps a one-off spike from toggling a
/// verdict. Empty input yields an empty output.
pub fn windowed_majorities(classes: &[TickClass], window_ticks: usize) -> Vec<TickClass> {
    if window_ticks == 0 {
        return Vec::new();
    }
    classes.chunks(window_ticks).map(majority).collect()
}

/// `classify_tick` applied to a whole sample series, in order.
pub fn classify_samples(samples: &[Snapshot]) -> Vec<TickClass> {
    samples
        .iter()
        .map(|s| classify_tick(s.cpu_process_percent, s.gpu.util_percent))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{TickClass, classify_tick, majority, windowed_majorities};

    #[test]
    fn classifies_gpu_bound_at_or_above_the_95_percent_threshold() {
        assert_eq!(classify_tick(10.0, Some(95.0)), TickClass::GpuBound);
        assert_eq!(classify_tick(10.0, Some(99.9)), TickClass::GpuBound);
    }

    #[test]
    fn classifies_cpu_bound_when_gpu_is_low_and_cpu_is_high() {
        assert_eq!(classify_tick(80.0, Some(69.9)), TickClass::CpuBound);
        assert_eq!(classify_tick(100.0, Some(0.0)), TickClass::CpuBound);
    }

    #[test]
    fn a_low_gpu_reading_alone_is_not_enough_for_cpu_bound() {
        // GPU is under 70%, but CPU is also under 80% — neither side is
        // clearly pegged, so this is Balanced, not CpuBound.
        assert_eq!(classify_tick(50.0, Some(40.0)), TickClass::Balanced);
    }

    #[test]
    fn classifies_balanced_for_everything_else_with_gpu_data() {
        assert_eq!(classify_tick(50.0, Some(80.0)), TickClass::Balanced);
        assert_eq!(classify_tick(0.0, Some(94.9)), TickClass::Balanced);
    }

    #[test]
    fn classifies_unknown_when_gpu_util_is_absent() {
        assert_eq!(classify_tick(99.0, None), TickClass::Unknown);
    }

    #[test]
    fn the_95_and_70_80_boundaries_are_exact() {
        // Exactly at 95.0 is GpuBound (>=), exactly at 70.0 is not CpuBound
        // (< 70.0 required), exactly at 80.0 IS enough CPU (>= 80.0).
        assert_eq!(classify_tick(0.0, Some(95.0)), TickClass::GpuBound);
        assert_eq!(classify_tick(100.0, Some(70.0)), TickClass::Balanced);
        assert_eq!(classify_tick(80.0, Some(69.0)), TickClass::CpuBound);
        assert_eq!(classify_tick(79.9, Some(69.0)), TickClass::Balanced);
    }

    #[test]
    fn majority_picks_the_most_common_class_in_a_bucket() {
        let bucket = [
            TickClass::GpuBound,
            TickClass::GpuBound,
            TickClass::Balanced,
        ];
        assert_eq!(majority(&bucket), TickClass::GpuBound);
    }

    #[test]
    fn majority_of_an_empty_bucket_is_unknown() {
        assert_eq!(majority(&[]), TickClass::Unknown);
    }

    #[test]
    fn majority_breaks_ties_in_favor_of_a_real_class_over_unknown() {
        let bucket = [TickClass::CpuBound, TickClass::Unknown];
        assert_eq!(majority(&bucket), TickClass::CpuBound);
    }

    #[test]
    fn majority_breaks_ties_among_real_classes_by_fixed_priority() {
        // Equal GpuBound/CpuBound counts: GpuBound wins by priority.
        let bucket = [TickClass::GpuBound, TickClass::CpuBound];
        assert_eq!(majority(&bucket), TickClass::GpuBound);
    }

    #[test]
    fn windowed_majorities_buckets_ticks_into_fixed_size_windows() {
        // Two windows of 3: first all GpuBound, second all CpuBound.
        let classes = [
            TickClass::GpuBound,
            TickClass::GpuBound,
            TickClass::GpuBound,
            TickClass::CpuBound,
            TickClass::CpuBound,
            TickClass::CpuBound,
        ];
        assert_eq!(
            windowed_majorities(&classes, 3),
            vec![TickClass::GpuBound, TickClass::CpuBound]
        );
    }

    #[test]
    fn windowed_majorities_keeps_a_short_trailing_window() {
        let classes = [
            TickClass::GpuBound,
            TickClass::GpuBound,
            TickClass::CpuBound,
        ];
        // Window size 2: first window [GpuBound, GpuBound] -> GpuBound;
        // trailing short window [CpuBound] -> CpuBound.
        assert_eq!(
            windowed_majorities(&classes, 2),
            vec![TickClass::GpuBound, TickClass::CpuBound]
        );
    }

    #[test]
    fn windowed_majorities_smooths_a_single_spike_within_one_window() {
        // 19 GpuBound ticks and 1 spurious CpuBound tick in one 20-tick
        // window: the window's majority is still GpuBound, so a one-off
        // dip doesn't flip the verdict — the whole point of windowing
        // before the per-run/live verdict is derived.
        let mut classes = vec![TickClass::GpuBound; 19];
        classes.push(TickClass::CpuBound);
        assert_eq!(windowed_majorities(&classes, 20), vec![TickClass::GpuBound]);
    }

    #[test]
    fn windowed_majorities_of_empty_input_is_empty() {
        assert!(windowed_majorities(&[], 20).is_empty());
    }

    #[test]
    fn windowed_majorities_with_a_zero_window_size_is_empty() {
        assert!(windowed_majorities(&[TickClass::GpuBound], 0).is_empty());
    }
}
