//! Collector contract: the `metrics/*.jsonl` side-channel a third-party probe
//! writes into a run's metrics directory (Phase 5 of the port-agnostic plan,
//! VIrage's extensibility model).
//!
//! A **collector** is any program, in any language, writing one JSON object per
//! line into `<run>/metrics/<name>.jsonl`:
//!
//! ```json
//! {"metric": "gpu_temp_c", "value": 61.5, "qpc_ns": 1734720000000}
//! ```
//!
//! - `metric` — a producer-defined, non-empty name.
//! - `value`  — a finite f64 (NaN / infinity are rejected).
//! - `qpc_ns` — a monotonic nanosecond timestamp (u64); the probe's own clock.
//!
//! ViceBench does **not** produce these metrics — a probe does. ViceBench's job
//! is to provide the directory, validate the contract on read, and surface the
//! result. A malformed line is skipped (not fatal), so a buggy probe can't
//! poison the whole run; the skipped count is surfaced so the author knows.
//!
//! ## The staging-directory problem
//!
//! The run folder (`<store>/<run-id>/`) is created at **save** time, with a
//! generated id — so a probe can't write into the final folder during the run.
//! ViceBench therefore creates a **staging** metrics directory at run start
//! (`<store>/.collector-staging/<temp-key>/metrics/`), exposes it via
//! [`collector_staging_dir`], and merges the validated `*.jsonl` files into the
//! final run folder's `metrics/` subdirectory at save.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// One line of a collector's `*.jsonl` file: the contract a probe must satisfy.
/// `metric` is the producer-defined name, `value` the finite reading, `qpc_ns`
/// the probe's monotonic nanosecond timestamp.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct CollectorLine {
    pub metric: String,
    pub value: f64,
    pub qpc_ns: u64,
}

/// The outcome of reading one `*.jsonl` file: the valid lines, plus how many
/// were skipped (malformed JSON, a missing/empty `metric`, or a non-finite
/// `value`). Surfaced so a probe author can tell their file had bad lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CollectorFile {
    /// The metric name (derived from the file name, minus `.jsonl`).
    pub metric: String,
    /// Valid lines, in file order.
    pub lines: Vec<CollectorLine>,
    /// Lines that failed validation (skipped, not fatal).
    pub skipped: usize,
}

/// A metric's summary over its collected lines: the count, min/max/avg value,
/// and the qpc time span. Surfaced in the run detail panel.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct MetricSummary {
    /// The producer-defined metric name.
    pub metric: String,
    /// How many valid samples were collected.
    pub sample_count: usize,
    /// Smallest value.
    pub min: f64,
    /// Largest value.
    pub max: f64,
    /// Mean value.
    pub avg: f64,
    /// First sample's qpc_ns (the span's start).
    pub first_ns: u64,
    /// Last sample's qpc_ns (the span's end).
    pub last_ns: u64,
}

/// Parse one `*.jsonl` file's bytes into a [`CollectorFile`]. A line that fails
/// validation (bad JSON, empty `metric`, non-finite `value`) is skipped and
/// counted — it never fails the whole file. The metric name comes from the file
/// name (minus `.jsonl`), so a probe can name its file after its metric.
fn parse_collector_file(metric: &str, bytes: &[u8]) -> CollectorFile {
    let mut file = CollectorFile {
        metric: metric.to_string(),
        lines: Vec::new(),
        skipped: 0,
    };
    let text = String::from_utf8_lossy(bytes);
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match serde_json::from_str::<CollectorLine>(trimmed) {
            Ok(parsed) if !parsed.metric.trim().is_empty() && parsed.value.is_finite() => {
                file.lines.push(parsed);
            }
            // Bad JSON, empty metric, or non-finite value: skip, don't fail.
            Ok(_) | Err(_) => file.skipped += 1,
        }
    }
    file
}

/// Summarize a [`CollectorFile`]'s lines into a [`MetricSummary`]. An empty
/// file (no valid lines) produces a zeroed summary with `sample_count: 0`.
pub fn summarize(file: &CollectorFile) -> Option<MetricSummary> {
    if file.lines.is_empty() {
        return None;
    }
    let mut min = f64::MAX;
    let mut max = f64::MIN;
    let mut sum = 0.0;
    let mut first_ns = u64::MAX;
    let mut last_ns = 0;
    for line in &file.lines {
        min = min.min(line.value);
        max = max.max(line.value);
        sum += line.value;
        first_ns = first_ns.min(line.qpc_ns);
        last_ns = last_ns.max(line.qpc_ns);
    }
    Some(MetricSummary {
        metric: file.metric.clone(),
        sample_count: file.lines.len(),
        min,
        max,
        avg: sum / file.lines.len() as f64,
        first_ns,
        last_ns,
    })
}

/// Read every `*.jsonl` file in `dir`, validating each against the contract.
/// Returns one [`CollectorFile`] per file (sorted by metric name for a stable
/// order), plus the total skipped-line count across all files. A missing or
/// unreadable `dir` yields an empty result (no metrics, nothing skipped) — the
/// probe simply never wrote anything.
pub fn read_collector_dir(dir: &Path) -> (Vec<CollectorFile>, usize) {
    let mut files = Vec::new();
    let mut total_skipped = 0;
    let Ok(entries) = fs::read_dir(dir) else {
        return (files, total_skipped);
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        // Only `*.jsonl` files are collector output; anything else is ignored.
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let file = parse_collector_file(stem, &bytes);
        total_skipped += file.skipped;
        files.push(file);
    }
    files.sort_by(|a, b| a.metric.cmp(&b.metric));
    (files, total_skipped)
}

/// The staging metrics directory for an active run: `<store>/.collector-staging/
/// <temp-key>/metrics/`. Created at run start so a probe has a known place to
/// write `*.jsonl` while the run is in flight (the final run folder doesn't
/// exist until save). `temp_key` is a timestamp-based id unique to this run.
pub fn staging_metrics_dir(store_root: &Path, temp_key: &str) -> PathBuf {
    store_root
        .join(".collector-staging")
        .join(temp_key)
        .join("metrics")
}

/// Startup sweep for collector staging dirs a crashed/killed/power-cut
/// ViceBench left behind under `<store>/.collector-staging/`. A run's staging
/// dir is merged into its run folder at save (and removed), or removed on the
/// discard/save-failure paths — but none of those run if the process dies
/// mid-run, leaving a timestamped dir forever. Called once at startup
/// ([`crate::app::App::new`]): no run is active before the first benchmark
/// starts, so EVERY staging dir present at startup belongs to a previous
/// session and is safe to remove. Returns every dir actually removed, for
/// logging/testing.
pub fn sweep_orphaned_collector_staging(store_root: &Path) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    let staging_root = store_root.join(".collector-staging");
    let Ok(entries) = fs::read_dir(&staging_root) else {
        return removed;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        if fs::remove_dir_all(&path).is_ok() {
            removed.push(path);
        }
    }
    removed
}

/// Merge a staging `metrics/` dir into a run folder's `metrics/` subdirectory:
/// copies every `*.jsonl` file over (atomic write, matching the run store's
/// save discipline), then removes the staging dir. Returns the validated files
/// and the total skipped count so the caller can surface them. Best-effort: a
/// failure to copy one file doesn't abort the rest.
pub fn merge_staging_metrics(staging_dir: &Path, run_dir: &Path) -> (Vec<CollectorFile>, usize) {
    let (files, skipped) = read_collector_dir(staging_dir);
    let metrics_dir = run_dir.join("metrics");
    if fs::create_dir_all(&metrics_dir).is_ok() {
        for file in &files {
            // Re-serialize the valid lines (dropping the skipped ones) so the
            // run folder holds only contract-satisfying output.
            let mut buf = Vec::new();
            for line in &file.lines {
                if let Ok(json) = serde_json::to_string(line) {
                    buf.extend_from_slice(json.as_bytes());
                    buf.push(b'\n');
                }
            }
            let _ = crate::store_util::write_atomic(
                &metrics_dir.join(format!("{}.jsonl", file.metric)),
                &buf,
            );
        }
    }
    // Remove the staging dir (best-effort). Orphans are prevented at the
    // discard/save-failure paths and swept at startup (see
    // `sweep_orphaned_collector_staging`), so a leftover here would only come
    // from a crash mid-merge.
    let _ = fs::remove_dir_all(staging_dir.parent().unwrap_or(staging_dir));
    (files, skipped)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Build a `*.jsonl` payload from one JSON object per line, so the tests
    /// don't fight raw-string delimiters over the embedded quotes.
    fn jsonl(lines: &[&str]) -> Vec<u8> {
        let mut buf = Vec::new();
        for line in lines {
            buf.extend_from_slice(line.as_bytes());
            buf.push(b'\n');
        }
        buf
    }

    #[test]
    fn parse_accepts_valid_lines_and_skips_bad_ones() {
        let bytes = jsonl(&[
            r#"{"metric":"gpu_temp_c","value":61.5,"qpc_ns":1734720000000}"#,
            r#"{"metric":"gpu_temp_c","value":62.0,"qpc_ns":1734720100000}"#,
            "not json at all",
            r#"{"metric":"","value":1.0,"qpc_ns":5}"#,
            r#"{"metric":"x","value":1e999,"qpc_ns":7}"#,
        ]);
        let file = parse_collector_file("gpu_temp_c", &bytes);
        assert_eq!(file.metric, "gpu_temp_c");
        assert_eq!(file.lines.len(), 2);
        assert_eq!(file.skipped, 3);
        assert_eq!(file.lines[0].value, 61.5);
        assert_eq!(file.lines[1].qpc_ns, 1734720100000);
    }

    #[test]
    fn parse_rejects_non_finite_values() {
        // `1e999` parses to infinity in f64 — a non-finite value must be
        // skipped, not accepted.
        let bytes = jsonl(&[
            r#"{"metric":"m","value":1e999,"qpc_ns":1}"#,
            r#"{"metric":"m","value":1.0,"qpc_ns":2}"#,
        ]);
        let file = parse_collector_file("m", &bytes);
        assert_eq!(file.lines.len(), 1);
        assert_eq!(file.skipped, 1);
    }

    #[test]
    fn parse_skips_blank_lines_without_counting_them() {
        let bytes = jsonl(&[
            r#"{"metric":"m","value":1.0,"qpc_ns":1}"#,
            "",
            r#"{"metric":"m","value":2.0,"qpc_ns":2}"#,
        ]);
        let file = parse_collector_file("m", &bytes);
        assert_eq!(file.lines.len(), 2);
        assert_eq!(file.skipped, 0);
    }

    #[test]
    fn summarize_computes_min_max_avg_and_span() {
        let file = CollectorFile {
            metric: "m".into(),
            lines: vec![
                CollectorLine {
                    metric: "m".into(),
                    value: 10.0,
                    qpc_ns: 100,
                },
                CollectorLine {
                    metric: "m".into(),
                    value: 20.0,
                    qpc_ns: 200,
                },
                CollectorLine {
                    metric: "m".into(),
                    value: 30.0,
                    qpc_ns: 300,
                },
            ],
            skipped: 0,
        };
        let summary = summarize(&file).expect("non-empty file summarizes");
        assert_eq!(summary.sample_count, 3);
        assert_eq!(summary.min, 10.0);
        assert_eq!(summary.max, 30.0);
        assert_eq!(summary.avg, 20.0);
        assert_eq!(summary.first_ns, 100);
        assert_eq!(summary.last_ns, 300);
    }

    #[test]
    fn summarize_of_empty_file_is_none() {
        let file = CollectorFile {
            metric: "m".into(),
            lines: vec![],
            skipped: 3,
        };
        assert!(summarize(&file).is_none());
    }

    #[test]
    fn read_collector_dir_ignores_non_jsonl_and_missing_dir() {
        let dir = std::env::temp_dir().join(format!("vb-collector-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("notes.txt"), "ignored").unwrap();
        fs::write(
            dir.join("gpu.jsonl"),
            jsonl(&[r#"{"metric":"gpu","value":1.0,"qpc_ns":1}"#]),
        )
        .unwrap();
        let (files, skipped) = read_collector_dir(&dir);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].metric, "gpu");
        assert_eq!(skipped, 0);
        let _ = fs::remove_dir_all(&dir);

        // A missing dir is not an error — the probe never wrote anything.
        let (empty, _) = read_collector_dir(&dir.join("nope"));
        assert!(empty.is_empty());
    }

    #[test]
    fn staging_metrics_dir_is_under_collector_staging() {
        let root = Path::new("/store");
        let dir = staging_metrics_dir(root, "2026-12-20_221500_staging");
        assert_eq!(
            dir,
            Path::new("/store/.collector-staging/2026-12-20_221500_staging/metrics")
        );
    }
}
