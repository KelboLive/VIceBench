//! Run-to-run repeatability — the empirical foundation for trusting the
//! benchmark's numbers.
//!
//! Every comparison this tool makes rests on one empirical claim: that
//! replaying the same recording on the same machine lands in roughly the same
//! place every time. This module measures that claim instead of assuming it.
//! [`metric_variance`] is wired up today — the A/B noise band in
//! [`crate::ab_test`] is built from its `std_dev` — but the higher-level
//! aggregation here ([`assess_repeatability`]/[`RepeatabilityReport`]/
//! [`SceneRepeatability`], which groups every run by the scene it replayed
//! and reports per-scene variance across every metric) is an internal,
//! future-facing measurement API: it has no `#[tauri::command]` and no
//! frontend consumer yet. There is no "Repeated-runs panel" in the UI today;
//! when one exists, this is what it would read from.
//!
//! It groups every run by the scene it replayed — name + content hash, plus
//! the full scene fingerprint when the run carries one — and for every scene
//! run two or more times reports how much the headline metrics move run to
//! run: mean, median, min/max spread, sample standard deviation (the A/B
//! noise band is built from it), and the coefficient of variation. A low CV
//! means the methodology is repeatable and a delta between builds or settings
//! means something; a high CV means run-to-run noise is large enough that the
//! noise-band call can't be trusted yet.
//!
//! This is deliberately a measurement, not a verdict. It reports the observed
//! noise floor and leaves the "is this repeatable enough?" call to whoever is
//! looking at the real data. A pass/fail threshold is intentionally NOT
//! hardcoded here — calibrating one is the whole point of collecting the real
//! paired game runs this harness is waiting on.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::run_record::RunRecord;

/// How much one metric moves across a scene's repeated runs.
#[derive(Clone, Debug, Serialize)]
pub struct MetricVariance {
    pub run_count: usize,
    pub mean: f64,
    pub median: f64,
    pub min: f64,
    pub max: f64,
    /// `max - min` — descriptive observed range; the A/B noise band uses
    /// `std_dev`, not this (a range grows with run count, a std dev doesn't).
    pub spread: f64,
    /// Sample standard deviation (Bessel-corrected: divides by `n - 1`).
    pub std_dev: f64,
    /// `std_dev / mean`, or `0.0` when the mean is `0` (undefined).
    pub cv: f64,
}

/// One scene's repeated-run group, with its per-metric variance.
#[derive(Clone, Debug, Serialize)]
pub struct SceneRepeatability {
    pub scene_name: String,
    pub scene_macro_hash: String,
    pub run_count: usize,
    pub avg_fps: MetricVariance,
    pub low_1pct_fps: MetricVariance,
    pub hitch_count: MetricVariance,
    /// True when the group's runs were taken on more than one machine (CPU or
    /// GPU name differs). The variance then mixes a hardware change with
    /// run-to-run noise, so it overstates the noise floor.
    pub mixed_hardware: bool,
}

/// The repeatability picture for a whole run history.
#[derive(Clone, Debug, Serialize)]
pub struct RepeatabilityReport {
    /// Scenes run 2+ times, each with its per-metric variance, ordered by
    /// scene name then content hash.
    pub groups: Vec<SceneRepeatability>,
    /// Scenes run exactly once — no noise floor is measurable from them yet.
    pub single_run_scenes: usize,
    /// Median avg-FPS CV across every multi-run group: the headline "how noisy
    /// is this methodology" number. `None` when nothing has been run twice.
    pub avg_fps_cv_median: Option<f64>,
}

/// Median of a slice (even lengths average the middle two). Empty -> 0.0.
fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// Variance of one metric's values across a scene's runs. Only ever called with
/// 2+ values (a single run has no spread to measure); the `n == 0` / `n == 1`
/// guards keep it panic-free and NaN-free if that ever changes. `pub(crate)`
/// so the A/B verdict ([`crate::ab_test`]) builds its noise band from the same
/// Bessel-corrected std dev instead of a second copy of the formula.
pub(crate) fn metric_variance(values: &[f64]) -> MetricVariance {
    let n = values.len();
    if n == 0 {
        return MetricVariance {
            run_count: 0,
            mean: 0.0,
            median: 0.0,
            min: 0.0,
            max: 0.0,
            spread: 0.0,
            std_dev: 0.0,
            cv: 0.0,
        };
    }
    let mean = values.iter().sum::<f64>() / n as f64;
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let min = sorted[0];
    let max = sorted[n - 1];
    // Sample standard deviation: squared deviations over (n - 1). A single
    // value has no sample spread, so std_dev stays 0 rather than NaN.
    let std_dev = if n >= 2 {
        let variance = values.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / (n - 1) as f64;
        variance.sqrt()
    } else {
        0.0
    };
    let cv = if mean != 0.0 { std_dev / mean } else { 0.0 };
    MetricVariance {
        run_count: n,
        mean,
        median: median(values),
        min,
        max,
        spread: max - min,
        std_dev,
        cv,
    }
}

/// Groups a run history by scene and measures run-to-run variance for every
/// scene run two or more times. Pure: no I/O, no game, no state — unit-tested
/// below on synthetic paired runs.
pub fn assess_repeatability(runs: &[RunRecord]) -> RepeatabilityReport {
    // Group by scene identity: name + content hash, plus the full scene
    // fingerprint when the run carries one. Two runs with the same
    // fingerprint are definitely the same scene; two runs with the same
    // name+hash but different fingerprints are NOT (different start state or
    // route), so they land in separate groups. Legacy runs (empty
    // fingerprint — recorded before fingerprints existed) group by name+hash
    // alone, exactly the old behavior.
    let mut groups: BTreeMap<(String, String, String), Vec<&RunRecord>> = BTreeMap::new();
    for r in runs {
        groups
            .entry((
                r.scene_name.clone(),
                r.scene_macro_hash.clone(),
                r.scene_fingerprint.clone(),
            ))
            .or_default()
            .push(r);
    }

    let mut single_run_scenes = 0usize;
    let mut report_groups: Vec<SceneRepeatability> = Vec::new();
    let mut avg_cvs: Vec<f64> = Vec::new();

    for ((scene_name, scene_macro_hash, _fingerprint), members) in &groups {
        if members.len() < 2 {
            single_run_scenes += 1;
            continue;
        }

        let avg: Vec<f64> = members.iter().map(|r| r.stats.avg_fps).collect();
        let low: Vec<f64> = members.iter().map(|r| r.stats.low_1pct_fps).collect();
        let hitches: Vec<f64> = members.iter().map(|r| r.stats.hitch_count as f64).collect();

        // Any adjacent pair on different hardware means the group spans more
        // than one machine (windows(2) over a 2+ slice visits every pair).
        let mixed_hardware = members.windows(2).any(|w| {
            w[0].hardware.cpu_name != w[1].hardware.cpu_name
                || w[0].hardware.gpu_name != w[1].hardware.gpu_name
        });

        let avg_var = metric_variance(&avg);
        avg_cvs.push(avg_var.cv);
        report_groups.push(SceneRepeatability {
            scene_name: scene_name.clone(),
            scene_macro_hash: scene_macro_hash.clone(),
            run_count: members.len(),
            avg_fps: avg_var,
            low_1pct_fps: metric_variance(&low),
            hitch_count: metric_variance(&hitches),
            mixed_hardware,
        });
    }

    RepeatabilityReport {
        groups: report_groups,
        single_run_scenes,
        avg_fps_cv_median: if avg_cvs.is_empty() {
            None
        } else {
            Some(median(&avg_cvs))
        },
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::{assess_repeatability, metric_variance};
    use crate::build_identity::BuildIdentity;
    use crate::hardware::HardwareInfo;
    use crate::metrics::FrameSourceKind;
    use crate::run_record::{RunRecord, Stats};
    use crate::runner::LayerId;

    /// Small tolerance: the expected values are computed with the identical
    /// double arithmetic, so this only absorbs literal round-tripping.
    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    fn hardware(cpu: &str, gpu: &str) -> HardwareInfo {
        HardwareInfo {
            cpu_name: cpu.to_string(),
            logical_cores: 8,
            physical_cores: 4,
            ram_total_mb: 16384.0,
            os: "Windows 11".to_string(),
            gpu_name: gpu.to_string(),
            gpu_vram_total_mb: 8192.0,
            tool_version: "1.0".to_string(),
        }
    }

    /// A run that replayed scene `hash` on `cpu`/`gpu` with the given headline
    /// metrics; every other stat is zero. Ids are irrelevant to the check, so
    /// they just carry the hash.
    fn run(
        scene: &str,
        hash: &str,
        cpu: &str,
        gpu: &str,
        avg_fps: f64,
        low_1pct: f64,
        hitches: usize,
    ) -> RunRecord {
        RunRecord {
            id: format!("2026-12-18_120000_{hash}"),
            scene_name: scene.to_string(),
            scene_starting_checkpoint: String::new(),
            scene_requires_mods: Vec::new(),
            scene_macro_hash: hash.to_string(),
            // Empty: legacy run, so the grouping tests exercise the
            // name+hash grouping unchanged. The strict fingerprint path gets
            // its own test below.
            scene_fingerprint: String::new(),
            runner: Some(LayerId::VODKA),
            started_at: "2026-12-18T12:00:00-05:00".to_string(),
            duration_s: 60.0,
            frame_source: Some(FrameSourceKind::PresentMon),
            target_exe: "game_scarlett_master.exe".to_string(),
            build: BuildIdentity {
                git_describe: None,
                git_commit: None,
                git_dirty: false,
                exe_blake3: None,
                exe_size_bytes: None,
                exe_modified: None,
                label: None,
            },
            hardware: hardware(cpu, gpu),
            driver_version: None,
            settings_snapshot: Default::default(),
            effective_settings: None,
            ran_with_creator_settings: false,
            launch_summary: None,
            ab_test_id: None,
            arm_id: None,
            stats: Stats {
                sample_count: 600,
                duration_s: 60.0,
                avg_fps,
                min_fps: 0.0,
                max_fps: 0.0,
                low_1pct_fps: low_1pct,
                low_0_1pct_fps: 0.0,
                frame_ms_p50: 0.0,
                frame_ms_p95: 0.0,
                frame_ms_p99: 0.0,
                avg_cpu_process_percent: 0.0,
                peak_cpu_process_percent: 0.0,
                avg_cpu_system_percent: 0.0,
                avg_vram_mb: 0.0,
                peak_vram_mb: 0.0,
                vram_available: true,
                avg_ram_process_mb: 0.0,
                peak_ram_process_mb: 0.0,
                hitch_count: hitches,
                hitch_total_extra_ms: 0.0,
                worst_hitch_ms: 0.0,
            },
            contaminated: false,
            background_stats: None,
        }
    }

    #[test]
    fn metric_variance_matches_hand_computed_values() {
        // [60, 62, 64]: mean 62, spread 4, sample std_dev 2, cv 2/62.
        let v = metric_variance(&[60.0, 62.0, 64.0]);
        assert_eq!(v.run_count, 3);
        assert!(near(v.mean, 62.0));
        assert!(near(v.median, 62.0));
        assert!(near(v.min, 60.0));
        assert!(near(v.max, 64.0));
        assert!(near(v.spread, 4.0));
        assert!(near(v.std_dev, 2.0));
        assert!(near(v.cv, 2.0 / 62.0));
    }

    #[test]
    fn identical_runs_have_zero_spread_and_cv() {
        let v = metric_variance(&[60.0, 60.0, 60.0]);
        assert!(near(v.mean, 60.0));
        assert!(near(v.spread, 0.0));
        assert!(near(v.std_dev, 0.0));
        assert!(near(v.cv, 0.0));
    }

    #[test]
    fn two_runs_give_the_pairwise_sample_std_dev() {
        // [60, 64]: mean 62, sample variance (4 + 4) / 1 = 8, std_dev sqrt(8).
        let v = metric_variance(&[60.0, 64.0]);
        assert!(near(v.mean, 62.0));
        assert!(near(v.spread, 4.0));
        assert!(near(v.std_dev, 8.0f64.sqrt()));
    }

    #[test]
    fn zero_mean_leaves_cv_at_zero_not_nan() {
        let v = metric_variance(&[0.0, 0.0]);
        assert!(near(v.mean, 0.0));
        assert!(near(v.cv, 0.0));
        assert!(v.cv.is_finite());
    }

    #[test]
    fn empty_history_produces_an_empty_report() {
        let report = assess_repeatability(&[]);
        assert!(report.groups.is_empty());
        assert_eq!(report.single_run_scenes, 0);
        assert!(report.avg_fps_cv_median.is_none());
    }

    #[test]
    fn groups_runs_by_scene_and_measures_the_noise_floor() {
        let runs = vec![
            run("Highway", "h1", "cpu", "gpu", 60.0, 42.0, 2),
            run("Highway", "h1", "cpu", "gpu", 64.0, 45.0, 4),
            run("Downtown", "d1", "cpu", "gpu", 90.0, 70.0, 0),
        ];
        let report = assess_repeatability(&runs);
        assert_eq!(report.groups.len(), 1);
        assert_eq!(report.single_run_scenes, 1);
        let g = &report.groups[0];
        assert_eq!(g.scene_name, "Highway");
        assert_eq!(g.scene_macro_hash, "h1");
        assert_eq!(g.run_count, 2);
        assert!(near(g.avg_fps.mean, 62.0));
        assert!(near(g.avg_fps.spread, 4.0));
        assert!(near(g.low_1pct_fps.mean, 43.5));
        assert!(near(g.hitch_count.mean, 3.0));
        assert!(!g.mixed_hardware);
    }

    #[test]
    fn a_single_run_scene_is_counted_not_grouped() {
        let runs = vec![run("Highway", "h1", "cpu", "gpu", 60.0, 42.0, 2)];
        let report = assess_repeatability(&runs);
        assert!(report.groups.is_empty());
        assert_eq!(report.single_run_scenes, 1);
        assert!(report.avg_fps_cv_median.is_none());
    }

    #[test]
    fn grouping_keys_on_both_name_and_hash() {
        // Same display name, different recordings (hashes) -> two separate
        // groups. This is the "same scene name, different take" trap the doc
        // warns about; the macro hash must keep them apart.
        let runs = vec![
            run("Highway", "h1", "cpu", "gpu", 60.0, 0.0, 0),
            run("Highway", "h1", "cpu", "gpu", 62.0, 0.0, 0),
            run("Highway", "h2", "cpu", "gpu", 70.0, 0.0, 0),
            run("Highway", "h2", "cpu", "gpu", 72.0, 0.0, 0),
        ];
        let report = assess_repeatability(&runs);
        assert_eq!(report.groups.len(), 2);
        assert_eq!(report.single_run_scenes, 0);
    }

    #[test]
    fn grouping_separates_same_input_with_different_start_state() {
        // Same name AND same hash, but two different start states (once both
        // runs carry a fingerprint they're NOT the same scene): they must not
        // be mixed into one noise-floor group. Legacy runs (empty fingerprint)
        // keep grouping by name+hash alone — covered by the tests above.
        let mut a1 = run("Highway", "h1", "cpu", "gpu", 60.0, 0.0, 0);
        a1.scene_fingerprint = "fp-a".to_string();
        let mut a2 = run("Highway", "h1", "cpu", "gpu", 62.0, 0.0, 0);
        a2.scene_fingerprint = "fp-a".to_string();
        let mut b1 = run("Highway", "h1", "cpu", "gpu", 70.0, 0.0, 0);
        b1.scene_fingerprint = "fp-b".to_string();
        let mut b2 = run("Highway", "h1", "cpu", "gpu", 72.0, 0.0, 0);
        b2.scene_fingerprint = "fp-b".to_string();
        let report = assess_repeatability(&[a1, a2, b1, b2]);
        assert_eq!(report.groups.len(), 2);
        assert_eq!(report.single_run_scenes, 0);
    }

    #[test]
    fn mixed_hardware_is_flagged_so_variance_is_not_misread() {
        let same = vec![
            run("Highway", "h1", "cpu", "gpu-a", 60.0, 42.0, 2),
            run("Highway", "h1", "cpu", "gpu-a", 62.0, 43.0, 2),
        ];
        assert!(!assess_repeatability(&same).groups[0].mixed_hardware);

        let mixed = vec![
            run("Highway", "h1", "cpu", "gpu-a", 60.0, 42.0, 2),
            run("Highway", "h1", "cpu", "gpu-b", 62.0, 43.0, 2),
        ];
        assert!(assess_repeatability(&mixed).groups[0].mixed_hardware);
    }

    #[test]
    fn headline_cv_median_is_the_median_across_groups() {
        // Group A avg [60, 64]:  cv = sqrt(8) / 62.
        // Group B avg [100, 102]: cv = sqrt(2) / 101  <- the median of the three.
        // Group C avg [50, 50]:  cv = 0.
        let runs = vec![
            run("A", "a", "cpu", "gpu", 60.0, 0.0, 0),
            run("A", "a", "cpu", "gpu", 64.0, 0.0, 0),
            run("B", "b", "cpu", "gpu", 100.0, 0.0, 0),
            run("B", "b", "cpu", "gpu", 102.0, 0.0, 0),
            run("C", "c", "cpu", "gpu", 50.0, 0.0, 0),
            run("C", "c", "cpu", "gpu", 50.0, 0.0, 0),
        ];
        let report = assess_repeatability(&runs);
        assert_eq!(report.groups.len(), 3);
        let expected = 2.0f64.sqrt() / 101.0;
        assert!(near(report.avg_fps_cv_median.unwrap(), expected));
    }
}
