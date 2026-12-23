//! Regression watch: pin a baseline run per scene so later runs of the same
//! scene can be compared against it for performance drift. A watch is one
//! scene (name + content hash) plus the run it pins as the baseline;
//! re-pinning a scene replaces its watch (no history of old baselines). The
//! drift verdict (baseline vs the scene's later runs, noise-banded with the
//! same math as the A/B verdict) is computed here so it's unit-testable
//! without a running game; the frontend only renders it.

use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::{
    ab_test::{MIN_RUNS_PER_ARM, noise_band},
    repeatability::metric_variance,
    run_record::{self, RunRecord},
    store_util::{list_json, write_atomic},
};

// ── Watch ────────────────────────────────────────────────────────────────

/// A persisted regression watch: one per scene, pinning a baseline run.
/// Everything comparison-relevant is stamped at pin time from the run
/// record itself (name + content hash), so the watch is self-documenting
/// even if the scene is re-recorded later — a re-recorded scene has a
/// different hash and simply stops matching.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Watch {
    pub id: String,
    pub scene_name: String,
    /// `Macro::content_hash()` of the scene the baseline run played — the
    /// same identity the run record carries, so two runs can share a name
    /// while this differs (and then they're not the same scene).
    pub scene_macro_hash: String,
    /// `Macro::scene_fingerprint()` of the scene the baseline run played —
    /// the full comparability identity (input + route + start state), stamped
    /// from the baseline run record at pin time alongside `scene_macro_hash`.
    /// Empty for watches pinned before this field existed; drift comparisons
    /// fall back to the macro hash for those (see
    /// [`crate::run_record::scene_identities_match`]).
    #[serde(default)]
    pub scene_fingerprint: String,
    /// The run pinned as the baseline. Must still exist in the history for
    /// a verdict to be computed; if it's deleted the verdict reports
    /// `BaselineMissing` instead of silently comparing against nothing.
    pub baseline_run_id: String,
    pub created_at: String,
    /// Free-text note from the person who pinned it ("after driver 566.36",
    /// …). `None` when pinned without one.
    #[serde(default)]
    pub note: Option<String>,
}

/// A filesystem- and sort-friendly watch id: `2026-12-17_140512_downtown-drive`.
/// Same shape as [`crate::ab_test::make_ab_id`] — the slug and the stamp/slug
/// join are the shared seams in `run_record`, pinned by
/// frontend/src/test-vectors/demo-vectors.json.
pub fn make_watch_id(scene_name: &str) -> String {
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H%M%S").to_string();
    run_record::build_run_id(&stamp, &run_record::run_id_slug(scene_name))
}

// ── Store ────────────────────────────────────────────────────────────────

/// One watch per folder, holding its `watch.json` — same layout discipline
/// as [`crate::ab_test::AbTestStore`]: ids go through the same validation
/// chokepoint ([`run_record::validate_run_id`]), so a crafted id can't
/// escape the store root on load or delete.
#[derive(Clone)]
pub struct WatchStore {
    root: PathBuf,
}

impl WatchStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// The folder for one watch, refusing an id that could escape the store
    /// root. This is the single path-building chokepoint every load/save/
    /// delete goes through.
    fn watch_dir(&self, id: &str) -> Result<PathBuf> {
        run_record::validate_run_id(id).map_err(anyhow::Error::msg)?;
        Ok(self.root.join(id))
    }

    pub fn save(&self, watch: &Watch) -> Result<PathBuf> {
        let dir = self.watch_dir(&watch.id)?;
        std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        write_atomic(
            &dir.join("watch.json"),
            serde_json::to_string_pretty(watch)?.as_bytes(),
        )?;
        Ok(dir)
    }

    /// Every watch, newest first. Cheap: reads only `watch.json` per folder.
    /// Equivalent to [`Self::list_with_failures`] without the failure count,
    /// for callers that don't need to report it. Test-only convenience: the
    /// production list command uses [`Self::list_with_failures`] directly.
    #[cfg(test)]
    pub fn list(&self) -> Vec<Watch> {
        self.list_with_failures().0
    }

    /// Like [`Self::list`], but also reports how many watch folders exist
    /// with a `watch.json` that couldn't be read or parsed — a crash mid-write
    /// before `save` used [`write_atomic`], or a hand-edited file. A folder
    /// with no `watch.json` at all is not a failure (the store root may hold
    /// stray folders); only one that exists and is unreadable/unparseable
    /// counts, so a caller can tell "no watches yet" apart from "something
    /// is corrupt and needs attention".
    pub fn list_with_failures(&self) -> (Vec<Watch>, usize) {
        let (mut watches, failed) = list_json::<Watch>(&self.root, "watch.json");
        watches.sort_by(|a: &Watch, b: &Watch| b.created_at.cmp(&a.created_at));
        (watches, failed)
    }

    /// Like [`Self::load`], but tells the failures apart: `Ok(None)` means
    /// there is no watch (folder or `watch.json` absent — deleted or never
    /// created), `Err(_)` means the watch exists but its `watch.json` can't
    /// be read or parsed. Callers that would report "doesn't exist" use this
    /// so corruption isn't misreported as absence. Test-only: production
    /// watches surface corruption through the aggregate `watches_unreadable`
    /// count instead (unlike A/B sessions, which load per-session).
    #[cfg(test)]
    pub fn load_result(&self, id: &str) -> Result<Option<Watch>, String> {
        let dir = self
            .watch_dir(id)
            .map_err(|e| format!("Watch {id} can't be located: {e:#}"))?;
        let path = dir.join("watch.json");
        if !path.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("Watch {id}'s watch.json can't be read: {e}"))?;
        serde_json::from_str(&text)
            .map(Some)
            .map_err(|e| format!("Watch {id}'s watch.json is corrupt: {e}"))
    }

    /// Test-only convenience: the watch, or `None` if absent or corrupt.
    #[cfg(test)]
    pub fn load(&self, id: &str) -> Option<Watch> {
        self.load_result(id).ok().flatten()
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        std::fs::remove_dir_all(self.watch_dir(id)?).context("deleting watch folder")
    }
}

// ── Drift verdict ────────────────────────────────────────────────────────

/// The noise-band call for one watch's scene: baseline run vs the scene's
/// later runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum DriftCall {
    /// The baseline run is no longer in the history (deleted, or from a
    /// different machine's export) — the watch can't call anything until
    /// it's re-pinned.
    BaselineMissing,
    /// No runs of this scene recorded since the baseline — nothing to
    /// compare against yet.
    NoComparison,
    /// Fewer comparison runs than the minimum a noise-band call needs —
    /// no call is possible yet.
    InsufficientData,
    /// The scene's median avg-FPS differs from the baseline's by no more
    /// than the run-to-run noise band: the difference is within noise.
    WithinNoise,
    /// The difference exceeds the noise band — likely real, not run-to-run
    /// noise (a drop is a regression, a gain an improvement; the summary
    /// says which).
    LikelyReal,
}

/// Everything the watch card renders, computed from the watch and the run
/// history. Pure: no game, no I/O — unit-tested below.
#[derive(Clone, Debug, Serialize)]
pub struct DriftVerdict {
    pub watch_id: String,
    pub scene_name: String,
    pub scene_macro_hash: String,
    pub baseline_run_id: String,
    /// The baseline run's avg-FPS — the reference point. `0.0` when the
    /// baseline run is missing (nothing to reference).
    pub baseline_avg_fps: f64,
    /// Runs of this scene (name + hash) in the history, excluding the
    /// baseline run itself and any contaminated run. A real count even when
    /// no call is possible.
    pub comparison_run_count: usize,
    /// Comparison runs excluded because they were flagged as contaminated by
    /// background load — measured while the game competed for resources, so
    /// their stats are unreliable. Surfaced in the summary when non-zero.
    pub excluded_contaminated: usize,
    /// Median avg-FPS across the comparison runs — the headline number.
    /// `0.0` when no call is possible.
    pub comparison_avg_fps_median: f64,
    /// Comparison median − baseline avg-FPS. `0.0` when no call is possible.
    pub avg_fps_delta: f64,
    /// The delta as a percentage of the baseline (`0` when the baseline is
    /// `0` — there's nothing to divide by). `0.0` when no call is possible.
    pub avg_fps_delta_pct: f64,
    /// The decision band: the comparison set's run-to-run std dev. The
    /// baseline is a single run, so its own spread is unmeasurable and
    /// contributes `0` to the quadrature — the same [`noise_band`] shape as
    /// the A/B verdict with one arm pinned.
    pub noise_band: f64,
    pub call: DriftCall,
    /// A one-line, shareable summary of the call.
    pub summary: String,
}

/// Computes the drift verdict for one watch from all known runs: the
/// baseline run vs every other run of the same scene (name + macro hash).
/// Contaminated runs are excluded from the comparison set (their stats were
/// measured under background-load contention) and the exclusion count is
/// surfaced in the summary. Reuses [`metric_variance`] for the comparison
/// set's spread and the A/B verdict's [`noise_band`] shape for the decision
/// band — no new math.
pub fn compute_drift(watch: &Watch, runs: &[RunRecord]) -> DriftVerdict {
    let mut verdict = DriftVerdict {
        watch_id: watch.id.clone(),
        scene_name: watch.scene_name.clone(),
        scene_macro_hash: watch.scene_macro_hash.clone(),
        baseline_run_id: watch.baseline_run_id.clone(),
        baseline_avg_fps: 0.0,
        comparison_run_count: 0,
        excluded_contaminated: 0,
        comparison_avg_fps_median: 0.0,
        avg_fps_delta: 0.0,
        avg_fps_delta_pct: 0.0,
        noise_band: 0.0,
        call: DriftCall::BaselineMissing,
        summary: String::new(),
    };

    // The comparison set: runs of this exact scene (name + identity),
    // excluding the baseline run itself. A re-recorded scene (different
    // input, route or start state) doesn't count — same identity rule the
    // A/B verdict uses. Contaminated runs are excluded too: they were
    // measured while background load competed for resources, so their stats
    // are unreliable — the exclusion count is surfaced in the summary below.
    let scene_runs: Vec<&RunRecord> = runs
        .iter()
        .filter(|r| {
            r.scene_name == watch.scene_name
                && run_record::scene_identities_match(
                    &r.scene_macro_hash,
                    &r.scene_fingerprint,
                    &watch.scene_macro_hash,
                    &watch.scene_fingerprint,
                )
                && r.id != watch.baseline_run_id
        })
        .collect();
    let comparison: Vec<f64> = scene_runs
        .iter()
        .filter(|r| !r.contaminated)
        .map(|r| r.stats.avg_fps)
        .collect();
    verdict.excluded_contaminated = scene_runs.len() - comparison.len();
    verdict.comparison_run_count = comparison.len();

    // The exclusion note, appended to every summary when non-zero: a
    // comparison set that silently lost runs is exactly what the reader
    // needs to know before trusting the call.
    let excluded_note = if verdict.excluded_contaminated > 0 {
        format!(
            " {} contaminated run(s) were excluded from the comparison.",
            verdict.excluded_contaminated
        )
    } else {
        String::new()
    };

    // The baseline run must still be in the history — if it was deleted (or
    // never exported to this machine), say so instead of comparing against
    // nothing.
    let Some(baseline) = runs.iter().find(|r| r.id == watch.baseline_run_id) else {
        verdict.summary = format!(
            "The baseline run {} is no longer in the history — re-pin the watch to restore it.{}",
            watch.baseline_run_id, excluded_note
        );
        return verdict;
    };
    verdict.baseline_avg_fps = baseline.stats.avg_fps;

    if comparison.is_empty() {
        verdict.call = DriftCall::NoComparison;
        verdict.summary = format!(
            "No runs of \"{}\" recorded since the baseline — nothing to compare yet.{}",
            watch.scene_name, excluded_note
        );
        return verdict;
    }

    let variance = metric_variance(&comparison);
    verdict.comparison_avg_fps_median = variance.median;

    // Same minimum as the A/B verdict: a Bessel-corrected std dev from fewer
    // than three runs is too noisy to justify a LikelyReal/WithinNoise call.
    if comparison.len() < MIN_RUNS_PER_ARM {
        verdict.call = DriftCall::InsufficientData;
        verdict.summary = format!(
            "Only {} of {} comparison runs collected — keep running before a call.{}",
            comparison.len(),
            MIN_RUNS_PER_ARM,
            excluded_note
        );
        return verdict;
    }

    // Decision band: the comparison set's own run-to-run std dev. The
    // baseline is a single run, so its spread is unmeasurable and enters the
    // quadrature as 0 — the band is the noise the comparison set itself shows.
    let band = noise_band(0.0, variance.std_dev);
    let delta = variance.median - verdict.baseline_avg_fps;
    let pct = if verdict.baseline_avg_fps != 0.0 {
        delta / verdict.baseline_avg_fps * 100.0
    } else {
        0.0
    };
    verdict.noise_band = band;
    verdict.avg_fps_delta = delta;
    verdict.avg_fps_delta_pct = pct;

    if delta.abs() > band {
        verdict.call = DriftCall::LikelyReal;
        verdict.summary = if delta < 0.0 {
            format!(
                "avg-FPS dropped {:.1}% vs the baseline — beyond the run-to-run noise band, likely a real regression.{}",
                pct.abs(),
                excluded_note
            )
        } else {
            format!(
                "avg-FPS gained {:.1}% vs the baseline — beyond the run-to-run noise band, likely a real improvement.{}",
                pct, excluded_note
            )
        };
    } else {
        verdict.call = DriftCall::WithinNoise;
        verdict.summary = format!(
            "avg-FPS held within the run-to-run noise band of the baseline ({:+.1}% vs baseline).{}",
            pct, excluded_note
        );
    }
    verdict
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::{Watch, WatchStore, compute_drift, make_watch_id};
    use crate::build_identity::BuildIdentity;
    use crate::hardware::HardwareInfo;
    use crate::metrics::FrameSourceKind;
    use crate::run_record::{RunRecord, Stats};
    use crate::runner::LayerId;

    fn hardware() -> HardwareInfo {
        HardwareInfo {
            cpu_name: "Test CPU".to_string(),
            logical_cores: 16,
            physical_cores: 8,
            ram_total_mb: 32768.0,
            os: "Windows 11".to_string(),
            gpu_name: "Test GPU".to_string(),
            gpu_vram_total_mb: 16384.0,
            tool_version: "1.0".to_string(),
        }
    }

    /// An ordinary run (no A/B tag) of the given scene, with the given
    /// avg-FPS. Built field-by-field like `ab_test.rs`'s `tagged_run` —
    /// `RunRecord` has no `Default`.
    fn run(id: &str, scene_name: &str, scene_macro_hash: &str, avg_fps: f64) -> RunRecord {
        RunRecord {
            id: id.to_string(),
            scene_name: scene_name.to_string(),
            scene_starting_checkpoint: "Downtown bookmark".to_string(),
            scene_requires_mods: Vec::new(),
            scene_macro_hash: scene_macro_hash.to_string(),
            // Empty: legacy run, so the drift tests exercise the
            // content-hash fallback. The strict fingerprint path gets its
            // own test below.
            scene_fingerprint: String::new(),
            runner: Some(LayerId::VODKA),
            started_at: "2026-12-17T12:00:00-05:00".to_string(),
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
            hardware: hardware(),
            driver_version: None,
            settings_snapshot: std::collections::BTreeMap::new(),
            effective_settings: None,
            ran_with_creator_settings: false,
            launch_summary: None,
            stats: Stats {
                sample_count: 600,
                duration_s: 60.0,
                avg_fps,
                min_fps: avg_fps * 0.9,
                max_fps: avg_fps * 1.1,
                low_1pct_fps: avg_fps * 0.7,
                low_0_1pct_fps: avg_fps * 0.6,
                frame_ms_p50: 1000.0 / avg_fps,
                frame_ms_p95: 1000.0 / avg_fps * 1.4,
                frame_ms_p99: 1000.0 / avg_fps * 1.6,
                avg_cpu_process_percent: 30.0,
                peak_cpu_process_percent: 55.0,
                avg_cpu_system_percent: 10.0,
                avg_vram_mb: 8000.0,
                peak_vram_mb: 9000.0,
                vram_budget_mb: Some(9000.0),
                vram_available: true,
                avg_ram_process_mb: 4000.0,
                peak_ram_process_mb: 5000.0,
                hitch_count: 2,
                hitch_total_extra_ms: 30.0,
                worst_hitch_ms: 15.0,
                gpu: crate::run_record::GpuStatsSummary::default(),
                bottleneck: crate::run_record::BottleneckSummary::default(),
            },
            ab_test_id: None,
            arm_id: None,
            matrix_weather: None,
            contaminated: false,
            background_stats: None,
            low_pct_history: Vec::new(),
        }
    }

    /// A watch pinning the baseline run `2026-12-17_120000_baseline` of
    /// "Downtown Drive" (`9f2c7ab1`).
    fn watch() -> Watch {
        Watch {
            id: "2026-12-17_120000_downtown-drive".to_string(),
            scene_name: "Downtown Drive".to_string(),
            scene_macro_hash: "9f2c7ab1".to_string(),
            // Empty: the watch helper predates fingerprints, so the drift
            // tests exercise the content-hash fallback path.
            scene_fingerprint: String::new(),
            baseline_run_id: "2026-12-17_120000_baseline".to_string(),
            created_at: "2026-12-17T12:00:00-05:00".to_string(),
            note: None,
        }
    }

    // ── Store ────────────────────────────────────────────────────────────

    #[test]
    fn store_round_trips_save_list_load_delete() {
        let dir = tempfile::tempdir().unwrap();
        let store = WatchStore::new(dir.path().to_path_buf());
        let w = watch();
        store.save(&w).unwrap();
        assert_eq!(store.list().len(), 1);
        let loaded = store.load(&w.id).unwrap();
        assert_eq!(loaded.id, w.id);
        assert_eq!(loaded.scene_name, "Downtown Drive");
        assert_eq!(loaded.baseline_run_id, "2026-12-17_120000_baseline");
        store.delete(&w.id).unwrap();
        assert!(store.list().is_empty());
        assert!(store.load(&w.id).is_none());
    }

    /// `load_result` must tell "no watch" (`Ok(None)`) apart from "the watch
    /// exists but its `watch.json` is unreadable" (`Err`). Before it, both
    /// looked like `load`'s `None` and callers reported a corrupt watch as if
    /// it had been deleted.
    #[test]
    fn load_result_tells_a_missing_watch_apart_from_a_corrupt_one() {
        let dir = tempfile::tempdir().unwrap();
        let store = WatchStore::new(dir.path().to_path_buf());

        // Missing: nothing was ever saved under this id.
        assert!(
            store
                .load_result("2026-12-19_120000_nope")
                .unwrap()
                .is_none()
        );

        // Corrupt: a saved watch whose `watch.json` is truncated.
        let w = watch();
        store.save(&w).unwrap();
        std::fs::write(
            dir.path().join(&w.id).join("watch.json"),
            r#"{"id":"2026-12-17_12"#,
        )
        .unwrap();
        let err = store.load_result(&w.id).unwrap_err();
        assert!(
            err.contains("corrupt"),
            "expected a corruption report, got: {err}"
        );

        // The old `load` still collapses both into None — callers that only
        // need the watch use it; callers that report use `load_result`.
        assert!(store.load(&w.id).is_none());
    }

    /// A corrupt `watch.json` must not just silently shrink the list: `list`
    /// drops it like before (for callers that don't care), but
    /// `list_with_failures` reports it instead of losing the signal that a
    /// watch is missing from the picture.
    #[test]
    fn list_with_failures_reports_unparseable_watches_separately() {
        let dir = tempfile::tempdir().unwrap();
        let store = WatchStore::new(dir.path().to_path_buf());
        let w = watch();
        store.save(&w).unwrap();

        // A second, corrupt watch folder: a truncated `watch.json`, as a
        // crash mid-write (before `save` used an atomic tmp+rename) would
        // leave behind.
        let corrupt_dir = dir.path().join("2026-12-17_130000_corrupt");
        std::fs::create_dir_all(&corrupt_dir).unwrap();
        std::fs::write(
            corrupt_dir.join("watch.json"),
            r#"{"id":"2026-12-17_130000_cor"#,
        )
        .unwrap();

        // `list` keeps its old shape: just the readable watches.
        assert_eq!(store.list().len(), 1);

        // `list_with_failures` surfaces the corrupt one as a count instead
        // of letting it vanish with no signal.
        let (watches, failed) = store.list_with_failures();
        assert_eq!(watches.len(), 1);
        assert_eq!(
            failed, 1,
            "the truncated watch.json must count as a failure"
        );
    }

    /// `save` must land `watch.json` via temp-then-rename: a blocked temp
    /// write fails without touching the watch already on disk, and a
    /// successful save (including an overwrite) leaves no `.tmp` sibling
    /// behind.
    #[test]
    fn store_save_is_atomic_and_preserves_the_previous_watch_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let store = WatchStore::new(dir.path().to_path_buf());
        let w = watch();
        store.save(&w).unwrap();

        let watch_json = dir.path().join(&w.id).join("watch.json");
        assert!(watch_json.is_file());
        assert!(
            !dir.path().join(&w.id).join("watch.json.tmp").exists(),
            "successful save must not leave a temp file"
        );

        // Block the sibling temp path with a directory so staging fails.
        let tmp_blocker = dir.path().join(&w.id).join("watch.json.tmp");
        std::fs::create_dir_all(&tmp_blocker).unwrap();

        let mut changed = w.clone();
        changed.note = Some("re-pinned".to_string());
        assert!(
            store.save(&changed).is_err(),
            "save must fail when its temp file can't be written"
        );
        let after = store.load(&w.id).expect("old watch must survive");
        assert!(
            after.note.is_none(),
            "failed save must not touch watch.json"
        );

        // Remove the blocker: an overwrite still works via rename and leaves
        // no temp sibling.
        std::fs::remove_dir_all(&tmp_blocker).unwrap();
        store.save(&changed).unwrap();
        assert_eq!(
            store.load(&w.id).unwrap().note.as_deref(),
            Some("re-pinned")
        );
        assert!(!tmp_blocker.exists(), "rename must consume the temp file");
    }

    #[test]
    fn store_rejects_ids_that_could_escape_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let store = WatchStore::new(dir.path().to_path_buf());
        for bad in ["", "..", "a..b", "../x", "C:\\Windows", "a\\b"] {
            assert!(store.load(bad).is_none(), "id {bad:?} must not load");
            assert!(store.delete(bad).is_err(), "id {bad:?} must not delete");
        }
    }

    #[test]
    fn make_watch_id_output_is_always_valid() {
        for name in ["Downtown Drive", "RT off", "!!!", "a"] {
            let id = make_watch_id(name);
            assert!(
                crate::run_record::validate_run_id(&id).is_ok(),
                "id {id:?} should be valid"
            );
        }
    }

    // ── Drift verdict ────────────────────────────────────────────────────

    #[test]
    fn drift_calls_baseline_missing_when_the_baseline_run_is_gone() {
        let w = watch();
        // Only later runs exist; the baseline itself was deleted.
        let runs = vec![
            run("2026-12-18_120000_a", "Downtown Drive", "9f2c7ab1", 58.0),
            run("2026-12-18_120000_b", "Downtown Drive", "9f2c7ab1", 60.0),
            run("2026-12-18_120000_c", "Downtown Drive", "9f2c7ab1", 62.0),
        ];
        let verdict = compute_drift(&w, &runs);
        assert_eq!(verdict.call, super::DriftCall::BaselineMissing);
        assert_eq!(verdict.comparison_run_count, 3);
        assert!(verdict.summary.contains("no longer in the history"));
        assert!(verdict.summary.contains("re-pin"));
    }

    #[test]
    fn drift_calls_no_comparison_when_no_later_runs_exist() {
        let w = watch();
        // Only the baseline run itself.
        let runs = vec![run(
            "2026-12-17_120000_baseline",
            "Downtown Drive",
            "9f2c7ab1",
            60.0,
        )];
        let verdict = compute_drift(&w, &runs);
        assert_eq!(verdict.call, super::DriftCall::NoComparison);
        assert_eq!(verdict.comparison_run_count, 0);
        assert!(verdict.summary.contains("nothing to compare yet"));
    }

    /// A re-recorded scene (same name, different hash) must not count toward
    /// the comparison — the watch pins the hash, not just the name.
    #[test]
    fn drift_excludes_runs_of_a_different_scene_version() {
        let w = watch();
        let runs = vec![
            run(
                "2026-12-17_120000_baseline",
                "Downtown Drive",
                "9f2c7ab1",
                60.0,
            ),
            run("2026-12-18_120000_a", "Downtown Drive", "deadbeef", 40.0),
            run("2026-12-18_120000_b", "Downtown Drive", "deadbeef", 42.0),
            run("2026-12-18_120000_c", "Downtown Drive", "deadbeef", 44.0),
        ];
        let verdict = compute_drift(&w, &runs);
        assert_eq!(verdict.call, super::DriftCall::NoComparison);
        assert_eq!(verdict.comparison_run_count, 0);
    }

    /// Same name AND same content hash, but a different start state: once
    /// both sides carry a fingerprint, that run is NOT the same scene and
    /// doesn't count toward the comparison.
    #[test]
    fn drift_excludes_same_input_different_start_state() {
        let mut w = watch();
        w.scene_fingerprint = "fp-pinned".to_string();
        let mut same_state = run(
            "2026-12-17_120000_baseline",
            "Downtown Drive",
            "9f2c7ab1",
            60.0,
        );
        same_state.scene_fingerprint = "fp-pinned".to_string();
        let mut other_state = run("2026-12-18_120000_a", "Downtown Drive", "9f2c7ab1", 40.0);
        other_state.scene_fingerprint = "fp-different-start-state".to_string();
        let mut other_b = run("2026-12-18_120000_b", "Downtown Drive", "9f2c7ab1", 42.0);
        other_b.scene_fingerprint = "fp-different-start-state".to_string();
        let mut other_c = run("2026-12-18_120000_c", "Downtown Drive", "9f2c7ab1", 44.0);
        other_c.scene_fingerprint = "fp-different-start-state".to_string();
        let runs = vec![same_state, other_state, other_b, other_c];
        let verdict = compute_drift(&w, &runs);
        // The three same-input/different-start-state runs are excluded —
        // nothing to compare against.
        assert_eq!(verdict.call, super::DriftCall::NoComparison);
        assert_eq!(verdict.comparison_run_count, 0);
    }

    /// Runs flagged as contaminated were measured while background load
    /// competed for resources — excluded from the comparison set, with the
    /// exclusion count surfaced in the summary.
    #[test]
    fn drift_excludes_contaminated_runs_and_counts_the_exclusion() {
        let w = watch();
        let mut dirty = run("2026-12-18_120000_a", "Downtown Drive", "9f2c7ab1", 40.0);
        dirty.contaminated = true;
        let runs = vec![
            run(
                "2026-12-17_120000_baseline",
                "Downtown Drive",
                "9f2c7ab1",
                60.0,
            ),
            dirty,
            run("2026-12-18_120000_b", "Downtown Drive", "9f2c7ab1", 58.0),
            run("2026-12-18_120000_c", "Downtown Drive", "9f2c7ab1", 60.0),
        ];
        let verdict = compute_drift(&w, &runs);
        // The contaminated run is excluded from the comparison set, and the
        // exclusion is surfaced in the summary (2 clean runs → no call yet).
        assert_eq!(verdict.excluded_contaminated, 1);
        assert_eq!(verdict.comparison_run_count, 2);
        assert!(verdict.summary.contains("1 contaminated run(s)"));
        // The median covers the clean runs only: [58, 60] → 59.
        assert!((verdict.comparison_avg_fps_median - 59.0).abs() < 1e-6);

        // If every later run is contaminated, there's nothing to compare —
        // but the summary says why instead of pretending the scene was never
        // run again.
        let mut only_dirty = run("2026-12-18_120000_a", "Downtown Drive", "9f2c7ab1", 40.0);
        only_dirty.contaminated = true;
        let all_contaminated = vec![
            run(
                "2026-12-17_120000_baseline",
                "Downtown Drive",
                "9f2c7ab1",
                60.0,
            ),
            only_dirty,
        ];
        let verdict = compute_drift(&w, &all_contaminated);
        assert_eq!(verdict.call, super::DriftCall::NoComparison);
        assert_eq!(verdict.excluded_contaminated, 1);
        assert!(verdict.summary.contains("contaminated"));
    }

    #[test]
    fn drift_gates_calls_until_enough_comparison_runs() {
        let w = watch();
        // Two comparison runs with a delta that would exceed the noise band
        // (median 51 vs baseline 60) — still no call until the 3-run minimum
        // is met. This is the regression guard for calling a difference
        // LikelyReal on one or two samples.
        let runs = vec![
            run(
                "2026-12-17_120000_baseline",
                "Downtown Drive",
                "9f2c7ab1",
                60.0,
            ),
            run("2026-12-18_120000_a", "Downtown Drive", "9f2c7ab1", 50.0),
            run("2026-12-18_120000_b", "Downtown Drive", "9f2c7ab1", 52.0),
        ];
        let verdict = compute_drift(&w, &runs);
        assert_eq!(verdict.call, super::DriftCall::InsufficientData);
        assert_eq!(verdict.comparison_run_count, 2);
        assert!(verdict.summary.contains("2 of 3"));
        assert!(verdict.summary.contains("keep running"));
    }

    #[test]
    fn drift_calls_within_noise_band() {
        let w = watch();
        // Baseline 60; comparison [58, 60, 62] → median 60, std dev 2.
        // Band = 2; the 0 delta is inside it.
        let runs = vec![
            run(
                "2026-12-17_120000_baseline",
                "Downtown Drive",
                "9f2c7ab1",
                60.0,
            ),
            run("2026-12-18_120000_a", "Downtown Drive", "9f2c7ab1", 58.0),
            run("2026-12-18_120000_b", "Downtown Drive", "9f2c7ab1", 60.0),
            run("2026-12-18_120000_c", "Downtown Drive", "9f2c7ab1", 62.0),
        ];
        let verdict = compute_drift(&w, &runs);
        assert_eq!(verdict.call, super::DriftCall::WithinNoise);
        assert!((verdict.avg_fps_delta - 0.0).abs() < 0.01);
        assert!((verdict.noise_band - 2.0).abs() < 0.01);
        assert!(verdict.summary.contains("within the run-to-run noise band"));
    }

    #[test]
    fn drift_calls_likely_real_beyond_noise_band() {
        let w = watch();
        // Baseline 60; comparison [48, 50, 52] → median 50, std dev 2.
        // Band = 2; the -10 delta exceeds it — a real regression.
        let runs = vec![
            run(
                "2026-12-17_120000_baseline",
                "Downtown Drive",
                "9f2c7ab1",
                60.0,
            ),
            run("2026-12-18_120000_a", "Downtown Drive", "9f2c7ab1", 48.0),
            run("2026-12-18_120000_b", "Downtown Drive", "9f2c7ab1", 50.0),
            run("2026-12-18_120000_c", "Downtown Drive", "9f2c7ab1", 52.0),
        ];
        let verdict = compute_drift(&w, &runs);
        assert_eq!(verdict.call, super::DriftCall::LikelyReal);
        assert!((verdict.avg_fps_delta - -10.0).abs() < 0.01);
        assert!((verdict.avg_fps_delta_pct - -100.0 / 6.0).abs() < 0.01);
        assert!(verdict.summary.contains("dropped"));
        assert!(verdict.summary.contains("regression"));
        assert!(verdict.summary.contains("beyond the run-to-run noise band"));
    }

    #[test]
    fn drift_reports_a_gain_as_an_improvement() {
        let w = watch();
        // Baseline 60; comparison [72, 74, 76] → median 74, std dev 2.
        // Band = 2; the +14 delta exceeds it — a real improvement.
        let runs = vec![
            run(
                "2026-12-17_120000_baseline",
                "Downtown Drive",
                "9f2c7ab1",
                60.0,
            ),
            run("2026-12-18_120000_a", "Downtown Drive", "9f2c7ab1", 72.0),
            run("2026-12-18_120000_b", "Downtown Drive", "9f2c7ab1", 74.0),
            run("2026-12-18_120000_c", "Downtown Drive", "9f2c7ab1", 76.0),
        ];
        let verdict = compute_drift(&w, &runs);
        assert_eq!(verdict.call, super::DriftCall::LikelyReal);
        assert!((verdict.avg_fps_delta - 14.0).abs() < 0.01);
        assert!(verdict.summary.contains("gained"));
        assert!(verdict.summary.contains("improvement"));
    }

    /// A baseline run with a degenerate `avg_fps` of 0.0 (a corrupt/garbage
    /// stat, e.g. from a run that failed to sample anything) must not
    /// produce a NaN or infinite percentage delta — `pct` has an explicit
    /// `baseline_avg_fps != 0.0` guard specifically for this.
    #[test]
    fn drift_with_a_zero_baseline_avg_fps_does_not_produce_nan_or_infinity() {
        let w = watch();
        let runs = vec![
            run(
                "2026-12-17_120000_baseline",
                "Downtown Drive",
                "9f2c7ab1",
                0.0,
            ),
            run("2026-12-18_120000_a", "Downtown Drive", "9f2c7ab1", 58.0),
            run("2026-12-18_120000_b", "Downtown Drive", "9f2c7ab1", 60.0),
            run("2026-12-18_120000_c", "Downtown Drive", "9f2c7ab1", 62.0),
        ];
        let verdict = compute_drift(&w, &runs);
        assert!(verdict.avg_fps_delta_pct.is_finite());
        assert_eq!(verdict.avg_fps_delta_pct, 0.0);
    }

    /// Parity guard: the frontend's TypeScript port (`computeDrift` in
    /// frontend/src/lib/drift.ts) asserts the exact same shared vectors under
    /// vitest (frontend/src/lib/drift.test.ts). If this test and the frontend
    /// test ever disagree, one of the two implementations has drifted — that
    /// disagreement is the whole point of the shared fixture.
    #[test]
    fn drift_matches_shared_frontend_vectors() {
        use serde::Deserialize;

        #[derive(Deserialize)]
        struct Expected {
            call: String,
            comparison_run_count: usize,
            /// Contaminated comparison runs excluded from the set (every
            /// existing case is clean, so they all pin 0; the dedicated
            /// contamination case pins the exclusion).
            excluded_contaminated: usize,
            baseline_avg_fps: f64,
            comparison_avg_fps_median: f64,
            avg_fps_delta: f64,
            avg_fps_delta_pct: f64,
            noise_band: f64,
        }

        #[derive(Deserialize)]
        struct Case {
            name: String,
            input: CaseInput,
            expected: Expected,
        }

        #[derive(Deserialize)]
        struct CaseInput {
            watch: Watch,
            runs: Vec<crate::run_record::RunRecord>,
        }

        #[derive(Deserialize)]
        struct Vectors {
            cases: Vec<Case>,
        }

        fn call_name(call: &super::DriftCall) -> &'static str {
            match call {
                super::DriftCall::BaselineMissing => "BaselineMissing",
                super::DriftCall::NoComparison => "NoComparison",
                super::DriftCall::InsufficientData => "InsufficientData",
                super::DriftCall::WithinNoise => "WithinNoise",
                super::DriftCall::LikelyReal => "LikelyReal",
            }
        }

        /// Small tolerance: both implementations do identical double arithmetic,
        /// but the fixture round-trips through decimal literals.
        fn near(a: f64, b: f64) -> bool {
            (a - b).abs() < 1e-6
        }

        let raw = include_str!("../../frontend/src/test-vectors/drift-vectors.json");
        let vectors: Vectors = serde_json::from_str(raw).expect("shared drift vectors must parse");
        assert!(
            !vectors.cases.is_empty(),
            "the shared vector file must not be empty"
        );

        for case in &vectors.cases {
            let verdict = compute_drift(&case.input.watch, &case.input.runs);

            assert_eq!(
                call_name(&verdict.call),
                case.expected.call,
                "case {}: call token",
                case.name
            );
            assert_eq!(
                verdict.comparison_run_count, case.expected.comparison_run_count,
                "case {}: comparison_run_count",
                case.name
            );
            assert_eq!(
                verdict.excluded_contaminated, case.expected.excluded_contaminated,
                "case {}: excluded_contaminated",
                case.name
            );
            assert!(
                near(verdict.baseline_avg_fps, case.expected.baseline_avg_fps),
                "case {}: baseline_avg_fps: {} != {}",
                case.name,
                verdict.baseline_avg_fps,
                case.expected.baseline_avg_fps
            );
            assert!(
                near(
                    verdict.comparison_avg_fps_median,
                    case.expected.comparison_avg_fps_median
                ),
                "case {}: comparison_avg_fps_median: {} != {}",
                case.name,
                verdict.comparison_avg_fps_median,
                case.expected.comparison_avg_fps_median
            );
            assert!(
                near(verdict.avg_fps_delta, case.expected.avg_fps_delta),
                "case {}: avg_fps_delta: {} != {}",
                case.name,
                verdict.avg_fps_delta,
                case.expected.avg_fps_delta
            );
            assert!(
                near(verdict.avg_fps_delta_pct, case.expected.avg_fps_delta_pct),
                "case {}: avg_fps_delta_pct: {} != {}",
                case.name,
                verdict.avg_fps_delta_pct,
                case.expected.avg_fps_delta_pct
            );
            assert!(
                near(verdict.noise_band, case.expected.noise_band),
                "case {}: noise_band: {} != {}",
                case.name,
                verdict.noise_band,
                case.expected.noise_band
            );
        }
    }
}
