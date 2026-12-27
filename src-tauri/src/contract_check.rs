//! Whether a layer's folder has what VIceBench expects in it.
//!
//! [`crate::runner::contracts`] pins every name VIceBench goes by. A layer that
//! renames a file or moves one makes it fail silently: a folder that's never
//! recognised, a launcher that's never found. This looks for those files by the
//! same constants, so it can't drift from what's actually used.

use std::path::Path;

use crate::app_config::AppConfig;
use crate::runner::{LayerId, SettingsLayout, contracts};

pub struct LayerFiles {
    /// The layer in effect, if there is one.
    pub layer: Option<LayerId>,
    /// Its folder, if that's known.
    pub root: Option<String>,
    /// Whether it's a native build ([`LayerId::is_native`]).
    pub native: bool,
    /// What isn't there, as somebody would look for it.
    pub missing: Vec<String>,
}

/// Looks at the layer a run would use now ([`AppConfig::active_runner`]).
pub fn check(config: &AppConfig) -> LayerFiles {
    let layer = config.active_runner();
    let root = config.active_root();
    LayerFiles {
        layer,
        root: root.map(|root| root.display().to_string()),
        native: layer
            .zip(root)
            .is_some_and(|(layer, root)| layer.is_native(root)),
        missing: match (layer, root) {
            (Some(layer), Some(root)) => missing(layer, root),
            _ => Vec::new(),
        },
    }
}

fn missing(layer: LayerId, root: &Path) -> Vec<String> {
    let mut missing = Vec::new();
    if !layer.has_root_marker(root) {
        missing.push(marker_description(layer));
    }
    let descriptor = layer.descriptor();
    if descriptor.settings_layout == SettingsLayout::LauncherConfigJson
        && !layer.launcher_config_path(root).is_file()
    {
        missing.push(contracts::LAUNCHER_CONFIG_JSON.to_string());
    }
    let launcher = if layer.keeps_lmb_toml(root) {
        Some(root.join(contracts::LMB_LAUNCHER_EXE))
    } else {
        layer.launcher_in(root)
    };
    // A folder with only the program has the marker, and still can't be started:
    // that's the launcher's job (see [`crate::launch::launch_command`]).
    if let Some(launcher) = launcher {
        if !launcher.is_file() {
            let name = launcher.file_name().unwrap_or_default();
            missing.push(name.to_string_lossy().into_owned());
        }
    } else if let Some(script) = descriptor.launch.script
        && !script
            .iter()
            .fold(root.to_path_buf(), |p, part| p.join(part))
            .is_file()
        && !(layer.is_native(root) && root.join(contracts::NATIVE_LAUNCH_SCRIPT).is_file())
    {
        missing.push(script.join("/"));
    }
    missing
}

/// The marker contract in words, built generically from the descriptor's
/// [`MarkerSpec`](crate::runner::MarkerSpec) — the same data
/// [`LayerId::has_root_marker`] evaluates — so the description can neither
/// drift from the check nor needs a new arm for a new layer.
fn marker_description(runner: LayerId) -> String {
    let path = |segments: &&[&str]| segments.join("/");
    let marker = &runner.descriptor().marker;
    let mut parts: Vec<String> = marker.required.iter().map(path).collect();
    if !marker.any_of.is_empty() {
        parts.push(
            marker
                .any_of
                .iter()
                .map(path)
                .collect::<Vec<_>>()
                .join(" or "),
        );
    }
    let mut description = parts.join(" + ");
    if !marker.forbidden.is_empty() {
        description = format!(
            "{description} without {}",
            marker
                .forbidden
                .iter()
                .map(path)
                .collect::<Vec<_>>()
                .join(" or ")
        );
    }
    description
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::fs;

    use super::*;

    fn put(dir: &Path, files: &[&str]) {
        fs::create_dir_all(dir).unwrap();
        for file in files {
            fs::write(dir.join(file), b"").unwrap();
        }
    }

    #[test]
    fn a_whole_vodka_folder_has_everything() {
        let dir = tempfile::tempdir().unwrap();
        put(
            dir.path(),
            &[
                contracts::LAUNCHER_CONFIG_JSON,
                contracts::VODKA_EXE,
                contracts::VODKA_LAUNCHER_EXE,
            ],
        );
        let config = AppConfig {
            runner: Some(LayerId::VODKA),
            ..Default::default()
        }
        .with_root(LayerId::VODKA, dir.path().to_path_buf());
        let files = check(&config);
        assert_eq!(files.layer, Some(LayerId::VODKA));
        assert_eq!(files.root, Some(dir.path().display().to_string()));
        assert!(files.missing.is_empty(), "{:?}", files.missing);

        // The program still marks the folder: only what starts it is gone.
        fs::remove_file(dir.path().join(contracts::VODKA_LAUNCHER_EXE)).unwrap();
        assert_eq!(check(&config).missing, [contracts::VODKA_LAUNCHER_EXE]);
    }

    #[test]
    fn larp_folders_are_told_apart_by_the_template() {
        let dir = tempfile::tempdir().unwrap();
        put(
            &dir.path().join(contracts::BIN_DIR),
            &[
                contracts::LARP_EXE,
                contracts::SETTINGS_TEMPLATE_INI,
                contracts::LAUNCH_SCRIPT,
            ],
        );
        let of = |layer| missing(layer, dir.path());
        assert!(of(LayerId::LARP_MORE_BETTER).is_empty());
        // LARPCity never ships one.
        let city = of(LayerId::LARP_CITY);
        assert_eq!(city.len(), 1);
        assert!(city[0].contains("without"), "{city:?}");
    }

    #[test]
    fn a_native_build_is_complete_without_bin() {
        let dir = tempfile::tempdir().unwrap();
        put(
            dir.path(),
            &[
                contracts::LARP_EXE,
                "larp_runtime.dll",
                contracts::NATIVE_LAUNCH_SCRIPT,
            ],
        );
        assert!(missing(LayerId::LARP_CITY, dir.path()).is_empty());
        put(dir.path(), &[contracts::LMB_LAUNCHER_EXE]);
        assert!(missing(LayerId::LARP_MORE_BETTER, dir.path()).is_empty());
        assert_eq!(missing(LayerId::LARP_CITY, dir.path()).len(), 1);
    }
}
