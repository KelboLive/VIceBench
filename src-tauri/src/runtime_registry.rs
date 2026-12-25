//! The runtime layer registry: compatibility layers registered from data at
//! startup, not compiled into [`crate::runner::LAYERS`].
//!
//! ViceBench ships four built-in layers (VODKA Continued, larp-more-better, LARPCity, Darner),
//! each a `const` [`crate::runner::LayerDescriptor`] in `runner.rs`. Another
//! layer — any layer that becomes available out of the box — is described by
//! data instead of code: a `layers.json` entry naming its id, display name,
//! install marker, launch shape, and settings layout. Two sources feed the
//! registry, in this order:
//!
//! 1. **Bundled** — `src-tauri/layers.json`, compiled into the binary via
//!    `include_str!`: the layers that need nothing beyond a description.
//! 2. **User override** — a `layers.json` next to the executable (the same
//!    portable derivation as `vicebench-config.json` and
//!    `registry-overrides.json`). When present and parseable it *replaces* the
//!    bundled list; when absent the bundled list is what ships.
//!
//! A loaded layer becomes a fully-formed [`crate::runner::LayerDescriptor`]
//! whose strings are leaked into `'static` memory (the descriptor type is
//! `const`-friendly and every accessor returns `&'static str`, so a runtime
//! layer's data must outlive the parse). [`crate::runner::LayerId::descriptor`]
//! and its `Deserialize` scan the built-ins first, then this registry, so a
//! runtime layer is a first-class `LayerId` everywhere — picker, config,
//! scan, snapshot — with no code change. The measurement core is already
//! layer-agnostic, so a runtime layer benchmarks with just its descriptor.
//!
//! A runtime layer has no vendored settings registry (`settings_source` is
//! empty), so the typed settings editor has nothing to bind to. The hybrid
//! editor falls back to a raw `settings.ini` card for it (`has_registry` is
//! false in [`crate::commands::SettingsState`]) and the upstream registry
//! check uses an empty diff baseline (`baseline_registry` in
//! [`crate::registry_update`]); applying an upstream registry flips the layer
//! to the typed editor on the next state snapshot. The measurement core is
//! already layer-agnostic, so a runtime layer benchmarks with just its
//! descriptor.

use std::path::{Path, PathBuf};

use crate::runner::{LaunchSpec, LayerDescriptor, LayerId, MarkerSpec, SettingsLayout};

/// The bundled layer list, compiled into the binary.
const BUNDLED_LAYERS_JSON: &str = include_str!("../layers.json");

/// The user override file's name, next to the exe.
const OVERRIDE_FILE: &str = "layers.json";

/// The loaded runtime layers, as leaked `'static` descriptors (see
/// [`RuntimeLayerSpec::into_descriptor`]). A `Mutex` rather than a `OnceLock` so
/// tests can swap the list; production loads it once in [`init`]. Lookups are
/// rare (config load, root scan, deserialize), so the lock is never hot, and
/// [`crate::runner::LayerId::descriptor`] only reaches it for a non-built-in
/// id (the built-ins take the lock-free `LAYERS` fast path).
static RUNTIME: std::sync::Mutex<Vec<&'static LayerDescriptor>> = std::sync::Mutex::new(Vec::new());

/// Startup warnings collected by [`init`] (a corrupt/invalid layer list),
/// drained once by [`take_startup_warnings`] so [`crate::app::App::new`] can
/// surface them alongside the config warning. Empty in the default state (the
/// bundled list is empty and there is no override file).
static PENDING_WARNINGS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The override file's path: next to the exe, falling back to the cwd (same
/// derivation as [`crate::app_config::AppConfig::config_path`]).
fn override_path() -> PathBuf {
    match std::env::current_exe() {
        Ok(exe) => exe
            .parent()
            .map(|p| p.join(OVERRIDE_FILE))
            .unwrap_or_else(|| PathBuf::from(OVERRIDE_FILE)),
        Err(_) => PathBuf::from(OVERRIDE_FILE),
    }
}

/// Loads the bundled list and the optional override into [`RUNTIME`], and
/// records any warning (a corrupt or invalid entry) into [`PENDING_WARNINGS`]
/// for [`crate::app::App::new`] to surface. Called once from `main()` before
/// `App::new()`, so a persisted config naming a runtime layer deserializes.
pub fn init() {
    let (specs, warnings) = load_specs(&override_path());
    let (runtime, warnings) = build_runtime(specs, warnings);
    *RUNTIME.lock().unwrap_or_else(|e| e.into_inner()) = runtime;
    if !warnings.is_empty() {
        PENDING_WARNINGS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(warnings);
    }
}

/// Validates `specs` and converts the keepers into leaked `'static`
/// descriptors, appending a warning for each skipped entry (empty id, or an id
/// that collides with a built-in or an earlier entry). Pure of the globals —
/// [`init`] feeds it the loaded specs and stores the result — so the skip
/// logic is testable without polluting [`RUNTIME`]/[`PENDING_WARNINGS`].
fn build_runtime(
    specs: Vec<RuntimeLayerSpec>,
    mut warnings: Vec<String>,
) -> (Vec<&'static LayerDescriptor>, Vec<String>) {
    let mut runtime: Vec<&'static LayerDescriptor> = Vec::new();
    for spec in specs {
        let id = spec.id.trim();
        if id.is_empty() {
            warnings.push(
                "A layers.json entry has an empty id and was skipped — every layer needs a stable id.".to_string(),
            );
            continue;
        }
        // It was one of these before it was built in, so somebody's own file can
        // still have it.
        if id == LayerId::DARNER.descriptor().id {
            continue;
        }
        if crate::runner::LAYERS.iter().any(|d| d.id == id) || runtime.iter().any(|d| d.id == id) {
            warnings.push(format!(
                "A layers.json entry reuses the id {id:?} (a built-in or an earlier entry) and was skipped — ids must be unique."
            ));
            continue;
        }
        runtime.push(Box::leak(Box::new(spec.into_descriptor())));
    }
    (runtime, warnings)
}

/// Drains the startup warnings [`init`] recorded, for [`crate::app::App::new`]
/// to surface. Empty once drained (and empty in the default state).
pub fn take_startup_warnings() -> Vec<String> {
    std::mem::take(&mut *PENDING_WARNINGS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The runtime layers' ids, in `layers.json` order. Empty when nothing is
/// registered (the default state). Read under the lock; the ids are `'static`
/// (leaked descriptors), so they outlive the guard.
pub fn runtime_ids() -> Vec<&'static str> {
    RUNTIME
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .map(|d| d.id)
        .collect()
}

/// The runtime descriptor for `id`, if one is registered. Built-ins are not
/// searched here (the caller scans [`crate::runner::LAYERS`] first).
pub fn find_runtime(id: &str) -> Option<&'static LayerDescriptor> {
    RUNTIME
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .copied()
        .find(|d| d.id == id)
}

/// Test-only: replaces the runtime registry with `descriptors` (leaked into
/// `'static`), for exercising `descriptor`/`deserialize`/`all` against a
/// runtime layer without a file on disk.
#[cfg(test)]
pub(crate) fn set_runtime_layers_for_test(descriptors: Vec<LayerDescriptor>) {
    let leaked: Vec<&'static LayerDescriptor> = descriptors
        .into_iter()
        .map(|d| -> &'static LayerDescriptor { Box::leak(Box::new(d)) })
        .collect();
    *RUNTIME.lock().unwrap_or_else(|e| e.into_inner()) = leaked;
}

/// Test-only: the standard runtime-layer test set, leaked and installed into
/// [`RUNTIME`]. Every test that needs a runtime layer — in this module or any
/// other — injects this same set, so concurrent injections are benign (the
/// final state is always this set) and no test races another over a different
/// list. Two layers cover the interesting shapes: a `Generic`-layout layer (the
/// runtime default) and a `TitleIdScan` layer.
#[cfg(test)]
pub(crate) fn inject_standard_test_layers() {
    let specs = vec![
        RuntimeLayerSpec {
            id: "runtime_generic".to_string(),
            display_name: "Runtime Generic".to_string(),
            target_exe: "game_scarlett_master.exe".to_string(),
            blurb: "A test layer with the generic layout.".to_string(),
            caption_marker: "| larp ".to_string(),
            install_folders: vec!["RuntimeGeneric".to_string()],
            local_appdata_folders: Vec::new(),
            marker: MarkerSpecJson {
                required: vec![vec!["bin".to_string(), "larp.exe".to_string()]],
                any_of: Vec::new(),
                forbidden: Vec::new(),
            },
            launch: LaunchSpecJson {
                launcher: None,
                script: Some(vec!["bin".to_string(), "launch.ps1".to_string()]),
                launcher_args: Vec::new(),
                data_root: false,
            },
            registry_repo: String::new(),
            registry_ref: String::new(),
            registry_host: None,
            settings_layout: SettingsLayout::Generic,
            output_size_is_file_setting: true,
            mods_folder: None,
            mods_switch: None,
        },
        RuntimeLayerSpec {
            id: "runtime_scan".to_string(),
            display_name: "Runtime Scan".to_string(),
            target_exe: "larp.exe".to_string(),
            blurb: "A test layer with the title-id-scan layout.".to_string(),
            caption_marker: "| LarpCity ".to_string(),
            install_folders: vec!["RuntimeScan".to_string()],
            local_appdata_folders: Vec::new(),
            marker: MarkerSpecJson::default(),
            launch: LaunchSpecJson::default(),
            registry_repo: String::new(),
            registry_ref: String::new(),
            registry_host: None,
            settings_layout: SettingsLayout::TitleIdScan,
            output_size_is_file_setting: false,
            mods_folder: None,
            mods_switch: None,
        },
        serde_json::from_str(
            r#"{ "id": "runtime_own_mods", "display_name": "Runtime Own Mods", "target_exe": "own.exe",
                 "marker": { "required": [["own.exe"]] },
                 "mods_folder": "%LOCALAPPDATA%\\own\\mods",
                 "mods_switch": ["%LOCALAPPDATA%\\own\\own-settings.txt", "OWN_MODS=1"] }"#,
        )
        .expect("a valid layer"),
    ];
    set_runtime_layers_for_test(specs.into_iter().map(|s| s.into_descriptor()).collect());
}

// ── Loading ────────────────────────────────────────────────────────────────

/// Reads the bundled list and the optional override at `path`, returning
/// the parsed specs plus any warning. The override *replaces* the bundled list
/// when present; a corrupt/invalid file falls back to the bundled list
/// with a warning, so a bad hand-edit never bricks the layer
/// picker. `path` is a parameter (not [`override_path`]) so tests can point
/// it at a temp file without touching process-global state.
fn load_specs(path: &Path) -> (Vec<RuntimeLayerSpec>, Vec<String>) {
    let mut warnings = Vec::new();
    let override_text = match std::fs::read_to_string(path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            warnings.push(format!(
                "Couldn't read the layer registry override ({}): {e}. Using the bundled layer list.",
                path.display()
            ));
            None
        }
    };
    let (text, source) = match override_text {
        Some(t) => (t, "the layer registry override"),
        None => (BUNDLED_LAYERS_JSON.to_string(), "the bundled layer list"),
    };
    match serde_json::from_str::<Vec<RuntimeLayerSpec>>(&text) {
        Ok(specs) => (specs, warnings),
        Err(e) => {
            warnings.push(format!(
                "{source} couldn't be parsed ({e}). Using the layers that come with VIceBench."
            ));
            let bundled = serde_json::from_str(BUNDLED_LAYERS_JSON).unwrap_or_default();
            (bundled, warnings)
        }
    }
}

// ── The JSON-facing spec ───────────────────────────────────────────────────

/// One `layers.json` entry, as owned data. Parsed with `deny_unknown_fields`
/// so a hand-edit typo fails loudly (a warning) instead of being silently
/// ignored. Every field but `id`/`display_name`/`target_exe` defaults, so a
/// minimal entry is valid.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RuntimeLayerSpec {
    /// Stable slug — the serde wire token [`crate::runner::LayerId`]
    /// serializes as, and the key the run-record CSV and override map use.
    id: String,
    display_name: String,
    /// The process ViceBench watches by default.
    target_exe: String,
    #[serde(default)]
    blurb: String,
    /// The stats suffix the layer appends to its window caption (empty = no
    /// caption measurement).
    #[serde(default)]
    caption_marker: String,
    /// Conventional install-folder names probed on each drive.
    #[serde(default)]
    install_folders: Vec<String>,
    /// `%LOCALAPPDATA%` folder names the layer's installer uses.
    #[serde(default)]
    local_appdata_folders: Vec<String>,
    #[serde(default)]
    marker: MarkerSpecJson,
    #[serde(default)]
    launch: LaunchSpecJson,
    /// Upstream registry source; empty when the layer has none.
    #[serde(default)]
    registry_repo: String,
    #[serde(default)]
    registry_ref: String,
    /// Gitea/Forgejo host for non-GitHub repos; absent = GitHub raw.
    #[serde(default)]
    registry_host: Option<String>,
    /// Which `settings.ini`-finding algorithm the install follows; defaults to
    /// [`SettingsLayout::Generic`] (root-relative `settings.ini`).
    #[serde(default)]
    settings_layout: SettingsLayout,
    /// Whether `Target::OutputSize` is an ordinary file setting.
    #[serde(default)]
    output_size_is_file_setting: bool,
    /// Where the layer loads native mods from by itself, if it does.
    #[serde(default)]
    mods_folder: Option<String>,
    /// The file and line that switch loading mods on, if it has to be.
    #[serde(default)]
    mods_switch: Option<(String, String)>,
}

#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct MarkerSpecJson {
    #[serde(default)]
    required: Vec<Vec<String>>,
    #[serde(default)]
    any_of: Vec<Vec<String>>,
    #[serde(default)]
    forbidden: Vec<Vec<String>>,
}

#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct LaunchSpecJson {
    #[serde(default)]
    launcher: Option<String>,
    #[serde(default)]
    script: Option<Vec<String>>,
    #[serde(default)]
    launcher_args: Vec<String>,
    #[serde(default)]
    data_root: bool,
}

impl RuntimeLayerSpec {
    /// Converts the owned spec into a [`LayerDescriptor`] whose string and
    /// slice fields are leaked into `'static` memory (process-lifetime),
    /// because the descriptor type is `const`-friendly and its accessors
    /// return `&'static str`. The struct itself is returned owned; the caller
    /// leaks it (see [`init`] and [`set_runtime_layers_for_test`]) to get the
    /// `&'static LayerDescriptor` the registry stores. `settings_source` is
    /// empty (a runtime layer has no vendored registry) and `snapshot_key`
    /// mirrors the id (there is no registry-snapshot fixture entry for a
    /// runtime layer).
    fn into_descriptor(self) -> LayerDescriptor {
        let snapshot_key = self.id.clone();
        LayerDescriptor {
            id: leak_str(self.id),
            display_name: leak_str(self.display_name),
            blurb: leak_str(self.blurb),
            target_exe: leak_str(self.target_exe),
            caption_marker: leak_str(self.caption_marker),
            install_folders: leak_strs(self.install_folders),
            local_appdata_folders: leak_strs(self.local_appdata_folders),
            marker: MarkerSpec {
                required: leak_paths(self.marker.required),
                any_of: leak_paths(self.marker.any_of),
                forbidden: leak_paths(self.marker.forbidden),
            },
            launch: LaunchSpec {
                launcher: self.launch.launcher.map(leak_str),
                script: self.launch.script.map(leak_strs),
                launcher_args: leak_strs(self.launch.launcher_args),
                data_root: self.launch.data_root,
            },
            registry_repo: leak_str(self.registry_repo),
            registry_ref: leak_str(self.registry_ref),
            registry_host: self.registry_host.map(leak_str),
            settings_source: "",
            snapshot_key: leak_str(snapshot_key),
            settings_layout: self.settings_layout,
            output_size_is_file_setting: self.output_size_is_file_setting,
            mods_folder: self.mods_folder.map(leak_str),
            mods_switch: self
                .mods_switch
                .map(|(file, line)| (leak_str(file), leak_str(line))),
        }
    }
}

fn leak_str(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn leak_strs(items: Vec<String>) -> &'static [&'static str] {
    let boxed: Vec<&'static str> = items.into_iter().map(leak_str).collect();
    Box::leak(boxed.into_boxed_slice())
}

fn leak_paths(items: Vec<Vec<String>>) -> &'static [&'static [&'static str]] {
    let boxed: Vec<&'static [&'static str]> = items.into_iter().map(leak_strs).collect();
    Box::leak(boxed.into_boxed_slice())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::runner::LayerId;

    /// A minimal entry (only the three required fields) parses and converts,
    /// defaulting everything else — including the `Generic` layout.
    #[test]
    fn a_minimal_entry_parses_and_defaults_to_the_generic_layout() {
        let json = r#"[{ "id": "minimal", "display_name": "Minimal", "target_exe": "game.exe" }]"#;
        let specs: Vec<RuntimeLayerSpec> = serde_json::from_str(json).unwrap();
        assert_eq!(specs.len(), 1);
        let desc = specs.into_iter().next().unwrap().into_descriptor();
        assert_eq!(desc.id, "minimal");
        assert_eq!(desc.display_name, "Minimal");
        assert_eq!(desc.target_exe, "game.exe");
        assert_eq!(desc.settings_layout, SettingsLayout::Generic);
        assert_eq!(desc.settings_source, "");
        assert_eq!(desc.snapshot_key, "minimal");
        assert!(desc.install_folders.is_empty());
        assert!(desc.marker.required.is_empty());
        assert!(!desc.launch.data_root);
    }

    /// A full entry round-trips every field through the leak conversion.
    #[test]
    fn a_full_entry_carries_every_field() {
        let json = r#"[{
            "id": "full",
            "display_name": "Full Layer",
            "target_exe": "game.exe",
            "blurb": "Everything set.",
            "caption_marker": "| larp ",
            "install_folders": ["Full", "Games\\Full"],
            "local_appdata_folders": ["full-appdata"],
            "marker": { "required": [["bin", "game.exe"]], "any_of": [["a.exe"]], "forbidden": [["b.exe"]] },
            "launch": { "launcher": "full-launcher.exe", "script": null, "launcher_args": ["--play"], "data_root": true },
            "registry_repo": "someone/full",
            "registry_ref": "main",
            "registry_host": "git.example.com",
            "settings_layout": "bundled_or_local_appdata",
            "output_size_is_file_setting": false
        }]"#;
        let specs: Vec<RuntimeLayerSpec> = serde_json::from_str(json).unwrap();
        let desc = specs.into_iter().next().unwrap().into_descriptor();
        assert_eq!(desc.id, "full");
        assert_eq!(desc.blurb, "Everything set.");
        assert_eq!(desc.caption_marker, "| larp ");
        assert_eq!(desc.install_folders, ["Full", "Games\\Full"]);
        assert_eq!(desc.local_appdata_folders, ["full-appdata"]);
        assert_eq!(desc.marker.required, [&["bin", "game.exe"][..]]);
        assert_eq!(desc.marker.any_of, [&["a.exe"][..]]);
        assert_eq!(desc.marker.forbidden, [&["b.exe"][..]]);
        assert_eq!(desc.launch.launcher, Some("full-launcher.exe"));
        assert!(desc.launch.script.is_none());
        assert_eq!(desc.launch.launcher_args, ["--play"]);
        assert!(desc.launch.data_root);
        assert_eq!(desc.registry_repo, "someone/full");
        assert_eq!(desc.registry_ref, "main");
        assert_eq!(desc.registry_host, Some("git.example.com"));
        assert_eq!(desc.settings_layout, SettingsLayout::BundledOrLocalAppdata);
        assert!(!desc.output_size_is_file_setting);
    }

    /// An unknown field is a hard parse error (`deny_unknown_fields`), so a
    /// hand-edit typo surfaces as a warning instead of being silently dropped.
    #[test]
    fn an_unknown_field_fails_the_parse() {
        let json =
            r#"[{ "id": "x", "display_name": "X", "target_exe": "game.exe", "typo_field": 1 }]"#;
        let result: Result<Vec<RuntimeLayerSpec>, _> = serde_json::from_str(json);
        assert!(result.is_err());
    }

    /// A runtime layer is a first-class `LayerId`: `descriptor` finds it,
    /// `deserialize` accepts its id, and `all()` lists it after the built-ins.
    #[test]
    fn a_runtime_layer_is_a_first_class_layer_id() {
        inject_standard_test_layers();
        let generic: LayerId = serde_json::from_str(r#""runtime_generic""#).unwrap();
        assert_eq!(generic.descriptor().display_name, "Runtime Generic");
        assert_eq!(
            generic.descriptor().settings_layout,
            SettingsLayout::Generic
        );

        let all = LayerId::all();
        assert_eq!(
            all.iter().map(|r| r.descriptor().id).collect::<Vec<_>>(),
            vec![
                "vodka",
                "larpmorebetter",
                "larpcity",
                "darner",
                "runtime_generic",
                "runtime_scan",
                "runtime_own_mods"
            ]
        );
    }

    /// The built-in fast path is untouched by a runtime registry: the const
    /// `ALL` stays the built-ins, and a built-in id never reaches the
    /// runtime scan.
    #[test]
    fn the_builtin_const_all_stays_the_three_builtins() {
        inject_standard_test_layers();
        assert_eq!(LayerId::ALL.len(), 4);
        assert_eq!(LayerId::VODKA.descriptor().display_name, "VODKA Continued");
        // A built-in id resolves through LAYERS, not the runtime registry.
        assert!(find_runtime("vodka").is_none());
    }

    /// The `Generic` layout resolves `settings.ini` to the install root, so
    /// saving a runtime layer's settings creates the file there.
    #[test]
    fn the_generic_layout_resolves_settings_ini_to_the_root() {
        inject_standard_test_layers();
        let root = tempfile::TempDir::new().unwrap();
        let generic: LayerId = serde_json::from_str(r#""runtime_generic""#).unwrap();
        let resolved = generic.resolve_settings_ini(root.path()).unwrap();
        assert_eq!(resolved, root.path().join("settings.ini"));
    }

    /// A minimal spec with the given id — everything else defaulted — so the
    /// `build_runtime` tests can focus on id validation.
    fn minimal_spec(id: &str) -> RuntimeLayerSpec {
        RuntimeLayerSpec {
            id: id.to_string(),
            display_name: "Minimal".to_string(),
            target_exe: "game.exe".to_string(),
            blurb: String::new(),
            caption_marker: String::new(),
            install_folders: Vec::new(),
            local_appdata_folders: Vec::new(),
            marker: MarkerSpecJson::default(),
            launch: LaunchSpecJson::default(),
            registry_repo: String::new(),
            registry_ref: String::new(),
            registry_host: None,
            settings_layout: SettingsLayout::Generic,
            output_size_is_file_setting: false,
            mods_folder: None,
            mods_switch: None,
        }
    }

    /// A present, parseable override replaces the bundled list.
    #[test]
    fn a_valid_override_replaces_the_bundled_list() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("layers.json");
        std::fs::write(
            &path,
            r#"[{ "id": "ov", "display_name": "Override", "target_exe": "game.exe" }]"#,
        )
        .unwrap();
        let (specs, warnings) = load_specs(&path);
        assert!(warnings.is_empty());
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].id, "ov");
    }

    /// A corrupt override falls back to the bundled list with a
    /// warning, so a bad hand-edit never bricks the picker.
    #[test]
    fn a_corrupt_override_falls_back_with_a_warning() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("layers.json");
        std::fs::write(&path, "not json at all").unwrap();
        let (specs, warnings) = load_specs(&path);
        assert!(specs.iter().any(|spec| spec.id == "victory"));
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("couldn't be parsed"));
    }

    /// Every layer that ships as data is a valid one, says how to tell it, and
    /// where its mods go.
    #[test]
    fn the_bundled_layers_are_complete() {
        let specs = serde_json::from_str(BUNDLED_LAYERS_JSON).unwrap();
        let (layers, warnings) = build_runtime(specs, Vec::new());
        assert_eq!(warnings, Vec::<String>::new());
        let ids: Vec<_> = layers.iter().map(|layer| layer.id).collect();
        assert_eq!(ids, ["oceandrive", "foxhound", "victory"]);
        for layer in layers {
            assert!(!layer.marker.required.is_empty(), "{}", layer.id);
            assert!(layer.mods_folder.is_some(), "{}", layer.id);
        }
    }

    /// Without an override it's the bundled list, and nothing to warn about.
    #[test]
    fn a_missing_override_is_the_bundled_list() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("does-not-exist.json");
        let (specs, warnings) = load_specs(&path);
        assert_eq!(specs.len(), 3);
        assert!(warnings.is_empty());
    }

    /// An entry with a blank id is skipped with a warning.
    #[test]
    fn build_runtime_skips_an_empty_id_with_a_warning() {
        let (runtime, warnings) = build_runtime(vec![minimal_spec("  ")], Vec::new());
        assert!(runtime.is_empty());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("empty id"));
    }

    /// A duplicate id within the list is skipped (the first wins) with a
    /// warning.
    #[test]
    fn build_runtime_skips_a_duplicate_id_with_a_warning() {
        let (runtime, warnings) =
            build_runtime(vec![minimal_spec("dup"), minimal_spec("dup")], Vec::new());
        assert_eq!(runtime.len(), 1);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("reuses the id"));
    }

    /// An entry that collides with a built-in id is skipped with a warning, so
    /// a runtime layer can't shadow a built-in.
    #[test]
    fn build_runtime_skips_a_builtin_id_with_a_warning() {
        let (runtime, warnings) = build_runtime(vec![minimal_spec("vodka")], Vec::new());
        assert!(runtime.is_empty());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("reuses the id"));
    }
}
