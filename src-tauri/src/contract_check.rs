//! Contract-drift diagnostic: probes the layer-in-effect's install folder
//! against the pinned contract constants in [`crate::runner::contracts`].
//!
//! WHY this exists: the contracts module pins every process name, caption
//! marker and file-path shape ViceBench expects from the layers it drives,
//! and the pin tests in [`crate::runner`] catch accidental edits. What they
//! can't catch is reality drifting: an upstream layer renaming a file or
//! moving its settings folder makes the app fail silently (a root never
//! recognised, a launch script never found, a settings file never resolved).
//! This module probes the configured install folder against those same
//! constants — the single source of truth, so nothing here can drift from
//! what the app actually uses — and reports each probe as a visible row
//! instead of a silent misbehaviour.
//!
//! Only the statically-checkable contracts are probed (install-folder
//! markers, launch entrypoints, settings-file layout). The runtime ones —
//! caption markers, process matching, launch behaviour — can only be
//! verified with the game running, and are deliberately not claimed here.
//!
//! Read-only: `is_file`/`read_dir` probing only, nothing written or
//! executed. Bounded probing, safe for a user-initiated command; never on
//! the telemetry tick.

use serde::Serialize;

use crate::app_config::AppConfig;
use crate::runner::{Runner, contracts};

/// One probe of a contract against the install folder on disk.
#[derive(Clone, Debug, Serialize)]
pub struct ContractCheckRow {
    /// What was checked — the card's row label.
    pub check: String,
    /// The pinned contract value it was checked against.
    pub expected: String,
    /// Whether the probe found what the contract expects.
    pub ok: bool,
    /// The path probed, plus where relevant whether it exists yet.
    pub detail: String,
}

/// The whole report the App-settings card renders.
#[derive(Clone, Debug, Serialize)]
pub struct ContractCheckReport {
    /// The layer in effect, if one could be resolved.
    pub runner: Option<Runner>,
    /// The install folder checked, if known.
    pub root: Option<String>,
    /// One row per probe.
    pub rows: Vec<ContractCheckRow>,
    /// True when every row is ok — the card's headline pill.
    pub all_ok: bool,
}

/// Probes the layer-in-effect's install folder against the pinned contracts.
///
/// The layer resolves the same way every other consumer sees it (manual
/// pick wins, else auto-detect — [`AppConfig::active_runner`]), so the
/// report always describes what a run would actually use. No layer or no
/// folder is itself reported as a failed row, not an `Err`: a missing
/// setup is exactly what the card exists to show.
pub fn check(config: &AppConfig) -> ContractCheckReport {
    let runner = config.active_runner();
    let root = config.active_root().map(std::path::Path::to_path_buf);
    let rows = match (runner, root.as_deref()) {
        (None, _) => vec![row(
            "Layer in effect",
            "a picked or auto-detected install folder",
            false,
            "No layer picked and none found — pick a layer and set its folder in Paths.",
        )],
        (Some(runner), None) => vec![row(
            "Install folder",
            runner.display_name(),
            false,
            "No folder set for this layer — browse for it in Paths.",
        )],
        (Some(runner), Some(root)) => layer_rows(runner, root),
    };
    let all_ok = !rows.is_empty() && rows.iter().all(|r| r.ok);
    ContractCheckReport {
        runner,
        root: root.map(|p| p.display().to_string()),
        rows,
        all_ok,
    }
}

/// The probes for one layer's install folder: the folder marker, the launch
/// entrypoint a run actually spawns, and where `settings.ini` resolves to.
fn layer_rows(runner: Runner, root: &std::path::Path) -> Vec<ContractCheckRow> {
    let mut rows = vec![row(
        "Install folder marker",
        marker_description(runner),
        runner.has_root_marker(root),
        root.display().to_string(),
    )];
    match runner {
        Runner::Vodka => {
            rows.push(path_row(
                "Launcher config",
                contracts::LAUNCHER_CONFIG_JSON,
                &root.join(contracts::LAUNCHER_CONFIG_JSON),
            ));
            // The marker accepts either executable, but a run spawns
            // `larp-launcher.exe` (see [`crate::launch::launch_command`]) —
            // a folder carrying only `vodka.exe` passes the marker yet
            // can't launch, so the launcher itself gets its own probe.
            rows.push(path_row(
                "Launcher executable",
                contracts::VODKA_LAUNCHER_EXE,
                &root.join(contracts::VODKA_LAUNCHER_EXE),
            ));
        }
        Runner::LarpMoreBetter | Runner::LarpCity => {
            rows.push(path_row(
                "Launch script",
                format!("{}/{}", contracts::BIN_DIR, contracts::LAUNCH_SCRIPT),
                &root.join(contracts::BIN_DIR).join(contracts::LAUNCH_SCRIPT),
            ));
        }
    }
    // Where settings.ini resolves — the layout contract the settings-apply
    // machinery reads through [`Runner::resolve_settings_ini`]. A larp
    // layer always resolves (the placeholder title id means saving creates
    // the file), so "not created yet" is a detail, not a failure; VODKA
    // needs a readable `launcher-config.json` with a `dataDir`, and failing
    // that is a real drift signal.
    match runner.resolve_settings_ini(root) {
        Some(path) => rows.push(row(
            "settings.ini location",
            "resolves under the install folder",
            true,
            format!(
                "{} — {}",
                path.display(),
                if path.is_file() {
                    "present"
                } else {
                    "not created yet — saving settings will create it"
                }
            ),
        )),
        None => rows.push(row(
            "settings.ini location",
            "resolves under the install folder",
            false,
            "Could not resolve — VODKA needs a readable launcher-config.json with a dataDir; set the override in Paths.",
        )),
    }
    rows
}

/// The marker contract in words, spelled from the pinned constants so the
/// description can't drift from what [`Runner::has_root_marker`] checks.
fn marker_description(runner: Runner) -> String {
    match runner {
        Runner::Vodka => format!(
            "{} + {} or {}",
            contracts::LAUNCHER_CONFIG_JSON,
            contracts::VODKA_EXE,
            contracts::VODKA_LAUNCHER_EXE,
        ),
        Runner::LarpMoreBetter => format!(
            "{}/{} + {}/{}",
            contracts::BIN_DIR,
            contracts::LARP_EXE,
            contracts::BIN_DIR,
            contracts::SETTINGS_TEMPLATE_INI,
        ),
        Runner::LarpCity => format!(
            "{}/{} without {}/{}",
            contracts::BIN_DIR,
            contracts::LARP_EXE,
            contracts::BIN_DIR,
            contracts::SETTINGS_TEMPLATE_INI,
        ),
    }
}

fn row(
    check: impl Into<String>,
    expected: impl Into<String>,
    ok: bool,
    detail: impl Into<String>,
) -> ContractCheckRow {
    ContractCheckRow {
        check: check.into(),
        expected: expected.into(),
        ok,
        detail: detail.into(),
    }
}

fn path_row(
    check: impl Into<String>,
    expected: impl Into<String>,
    path: &std::path::Path,
) -> ContractCheckRow {
    row(check, expected, path.is_file(), path.display().to_string())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::fs;

    use super::*;
    use crate::runner::set_localappdata_for_test;

    /// A config with `runner` picked and its root slot pointed at `root`.
    fn config_at(root: &std::path::Path, runner: Runner) -> AppConfig {
        match runner {
            Runner::Vodka => AppConfig {
                runner: Some(runner),
                vodka_root: Some(root.to_path_buf()),
                ..Default::default()
            },
            Runner::LarpMoreBetter => AppConfig {
                runner: Some(runner),
                larp_more_better_root: Some(root.to_path_buf()),
                ..Default::default()
            },
            Runner::LarpCity => AppConfig {
                runner: Some(runner),
                larp_root: Some(root.to_path_buf()),
                ..Default::default()
            },
        }
    }

    /// A VODKA-shaped folder: config JSON with a `dataDir`, both exes.
    fn make_vodka_root(dir: &std::path::Path) {
        // serde_json builds the config so the Windows path's backslashes are
        // escaped — a hand-rolled format! would emit invalid JSON.
        fs::write(
            dir.join(contracts::LAUNCHER_CONFIG_JSON),
            serde_json::json!({ "paths": { "dataDir": dir.join("data").display().to_string() } })
                .to_string(),
        )
        .unwrap();
        fs::write(dir.join(contracts::VODKA_EXE), b"").unwrap();
        fs::write(dir.join(contracts::VODKA_LAUNCHER_EXE), b"").unwrap();
    }

    #[test]
    fn vodka_folder_passes_every_probe() {
        let dir = tempfile::tempdir().unwrap();
        make_vodka_root(dir.path());
        let report = check(&config_at(dir.path(), Runner::Vodka));
        assert_eq!(report.runner, Some(Runner::Vodka));
        let expected_root = dir.path().display().to_string();
        assert_eq!(report.root.as_deref(), Some(expected_root.as_str()));
        assert!(report.all_ok, "rows: {:?}", report.rows);
        assert_eq!(report.rows.len(), 4);
        assert!(report.rows.iter().all(|r| r.ok));
    }

    #[test]
    fn vodka_folder_missing_launcher_fails_only_the_launcher_row() {
        let dir = tempfile::tempdir().unwrap();
        make_vodka_root(dir.path());
        fs::remove_file(dir.path().join(contracts::VODKA_LAUNCHER_EXE)).unwrap();
        let report = check(&config_at(dir.path(), Runner::Vodka));
        assert!(!report.all_ok);
        let failed: Vec<&str> = report
            .rows
            .iter()
            .filter(|r| !r.ok)
            .map(|r| r.check.as_str())
            .collect();
        // The marker still passes (vodka.exe carries it), only the launcher
        // a run spawns is missing — the drift the marker alone can't see.
        assert_eq!(failed, ["Launcher executable"]);
    }

    #[test]
    fn vodka_folder_without_readable_config_fails_settings_resolution() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(contracts::VODKA_EXE), b"").unwrap();
        fs::write(dir.path().join(contracts::VODKA_LAUNCHER_EXE), b"").unwrap();
        let report = check(&config_at(dir.path(), Runner::Vodka));
        assert!(!report.all_ok);
        let settings_row = report
            .rows
            .iter()
            .find(|r| r.check == "settings.ini location")
            .unwrap();
        assert!(!settings_row.ok);
    }

    #[test]
    fn larp_more_better_folder_passes_with_template_and_script() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join(contracts::BIN_DIR);
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join(contracts::LARP_EXE), b"").unwrap();
        fs::write(bin.join(contracts::SETTINGS_TEMPLATE_INI), b"").unwrap();
        fs::write(bin.join(contracts::LAUNCH_SCRIPT), b"").unwrap();
        let report = check(&config_at(dir.path(), Runner::LarpMoreBetter));
        assert!(report.all_ok, "rows: {:?}", report.rows);
        // The settings.ini row resolves to the placeholder title id and is
        // "not created yet" — a detail, not a failure.
        let settings_row = report
            .rows
            .iter()
            .find(|r| r.check == "settings.ini location")
            .unwrap();
        assert!(settings_row.ok);
        assert!(settings_row.detail.contains("not created yet"));
    }

    #[test]
    fn larp_city_folder_with_template_fails_the_marker() {
        // LARPCity never ships settings-template.ini; if it starts shipping
        // one, the marker flips and the folder stops being recognisable —
        // the inversion the diagnostic exists to surface.
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join(contracts::BIN_DIR);
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join(contracts::LARP_EXE), b"").unwrap();
        fs::write(bin.join(contracts::SETTINGS_TEMPLATE_INI), b"").unwrap();
        fs::write(bin.join(contracts::LAUNCH_SCRIPT), b"").unwrap();
        let report = check(&config_at(dir.path(), Runner::LarpCity));
        assert!(!report.all_ok);
        let marker_row = report
            .rows
            .iter()
            .find(|r| r.check == "Install folder marker")
            .unwrap();
        assert!(!marker_row.ok);
    }

    #[test]
    fn no_layer_reported_as_a_failed_row_not_an_error() {
        // A config with no roots: active_runner probes the machine, so the
        // reported layer depends on what's installed; the invariant is that
        // the report is well-formed either way.
        let dir = tempfile::tempdir().unwrap();
        set_localappdata_for_test(dir.path());
        let config = AppConfig::default();
        let report = check(&config);
        assert!(!report.rows.is_empty());
        assert_eq!(report.all_ok, report.rows.iter().all(|r| r.ok));
    }
}
