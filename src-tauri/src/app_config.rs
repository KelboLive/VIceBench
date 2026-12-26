//! The persisted application config: everything `vicebench-config.json`
//! holds, its defaults, the clamping/sanitize pass that keeps hand-edited or
//! frontend-supplied values safe, and the path/dir resolution helpers built
//! on top.

use std::{collections::BTreeMap, path::PathBuf, time::Duration};

use serde::{Deserialize, Serialize};

use crate::{
    hud_config::{
        HUD_OPACITY_MAX, HUD_OPACITY_MIN, HUD_SCALE_MAX, HUD_SCALE_MIN, HudConfig, HudTile,
        HudTileId,
    },
    metrics,
    runner::LayerId,
};

/// Bounds on [`AppConfig::freecam_ease`] and [`crate::input_macro::Macro::cam_ease_override`] —
/// the native plugin clamps to the same range independently (see
/// `vicehook-plugin/vice_bench_natives.cpp`'s `kFreecamEaseMin`/`Max`), so
/// this is belt-and-suspenders, not the only place it's enforced. Below the
/// min the camera would barely move frame to frame; above the max it starts
/// visibly stepping between waypoints rather than easing.
pub const FREECAM_EASE_MIN: f32 = 0.02;
pub const FREECAM_EASE_MAX: f32 = 0.6;
/// Matches the native plugin's own original hardcoded constant, so a config
/// saved before this setting existed behaves identically.
pub const DEFAULT_FREECAM_EASE: f32 = 0.18;

/// Everything persisted between launches, stored as plain JSON next to
/// the executable (`vicebench-config.json`) — portable, like the layers
/// themselves, with nothing written to the registry or `%APPDATA%`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Which compatibility layer to benchmark: a manual pick, or `None`
    /// for auto-detect (whichever layer's install folder is found first
    /// wins, VODKA checked first). A manual pick always wins and is
    /// remembered until cleared back to auto-detect.
    #[serde(default, deserialize_with = "crate::runner::known_layer")]
    pub runner: Option<LayerId>,
    /// Each layer's install folder, keyed by its descriptor id
    /// ([`LayerId::descriptor`]'s `id` — `"vodka"`, `"larpmorebetter"`,
    /// `"larpcity"`; pinned against serde by
    /// `runner::tests::descriptor_ids_match_the_serde_wire_tokens`). A
    /// missing key means that layer's folder is unknown. Used only to
    /// auto-fill the settings below; everything remains editable
    /// independently. Each absent entry is auto-detected on every launch
    /// (see [`LayerId::autodetect_root`]) — picking one by hand always wins
    /// and stops the guessing; clearing it again just means it'll be
    /// re-guessed next launch rather than staying unset.
    ///
    /// Replaces the three separate `vodka_root`/`larp_more_better_root`/
    /// `larp_root` fields this shipped with through v0.8.0. A config file
    /// written by an older build still loads: [`Self::load_from`] folds
    /// those legacy keys into this map before the rest of deserialization
    /// runs, so an existing pick survives the upgrade. Saving always
    /// writes this map only — the legacy keys are never written back.
    #[serde(default)]
    pub layer_roots: BTreeMap<String, PathBuf>,
    /// The game's `mods` folder, where `ViceBenchNatives.asi`
    /// (`vicehook-plugin/`) is loaded from -- vicebench
    /// writes its command file there and reads the plugin's answer back.
    /// `None` disables every auto-apply/capture feature; scenes still work
    /// the old manual way.
    pub vicehook_plugin_dir: Option<PathBuf>,
    /// Kerosene's own addon data folder for `ViceBenchControl.asi`
    /// (`kerosene-addon/`), normally
    /// `mods\Kerosene\addons\io.github.vicebench.control\`. Separate
    /// from `vicehook_plugin_dir` on purpose -- it's a different plugin
    /// with a different protocol, used only for capturing/respawning a
    /// vehicle picked with Kerosene's own Vehicle Spawner. `None` disables
    /// vehicle capture/auto-spawn only; everything else still works.
    pub kerosene_addon_dir: Option<PathBuf>,
    pub target_exe: String,
    /// Overrides the path derived from `launcher-config.json`, for a
    /// setup where that file cannot be found or points somewhere else.
    pub settings_ini_override: Option<PathBuf>,
    pub presentmon_exe: Option<PathBuf>,
    /// Frame times from the game's window title, with PresentMon there or not.
    #[serde(default)]
    pub window_title_only: bool,
    pub presentmon_template: String,
    pub hitch_floor_ms: f64,
    pub hitch_multiplier: f64,
    pub benchmark_duration_s: f64,
    pub pre_roll_s: f64,
    /// How long a verified checkpoint's settle window runs before the measured
    /// run starts on its own (the auto-confirm path). The world streams in
    /// around the teleport during this window and those samples are never
    /// scored (no active run exists yet), so post-teleport asset loading can't
    /// skew the results. `0.0` skips the wait and starts right away.
    pub checkpoint_settle_s: f64,
    /// How long a cold-launched run's settle window runs — armed from the
    /// moment the auto-launched game attaches, before the run starts (see
    /// [`crate::app::PendingCreatorRun::cold_launch`]). Separate from, and on
    /// top of, [`Self::checkpoint_settle_s`]: a cold boot has shader/asset/
    /// engine init beyond what a checkpoint teleport settles, so it defaults
    /// much longer. `0.0` skips the wait and starts right away.
    pub cold_launch_settle_s: f64,
    /// Global "auto-confirm checkpoint" toggle (App Settings). When on, the
    /// "in position?" manual gate is skipped: after the captured state is
    /// applied (or the apply fails), the settle window runs and the measured
    /// run starts on its own — both failure paths converge onto the settle.
    /// Off by default: the manual gate is the safe default, and this is an
    /// explicit opt-in for people who trust their checkpoint setups.
    pub auto_confirm_checkpoint: bool,
    /// Opt-in auto-apply for purely-additive upstream registry updates (App
    /// Settings → Layer). When on, the background freshness pass applies
    /// a built-in layer's upstream registry WITHOUT review when the diff is
    /// purely additive — only brand-new settings, zero removals, zero changed
    /// values, zero renames. Anything else (a removal, a changed value, a
    /// rename) stays a manual review-then-apply, and runtime-registered layers
    /// are never auto-applied. Off by default: the review-then-apply flow is the
    /// safe default, and this is an explicit opt-in for people who trust the
    /// additive-only guarantee. Never writes anything while off.
    pub auto_apply_additive: bool,
    /// Look for a new VIceBench at startup.
    pub check_for_updates: bool,
    pub vram_adapter_index: u32,
    /// Auto-pick the GPU to probe on multi-GPU machines: while on and no
    /// explicit choice has been stored (`vram_adapter_index == 0`, the
    /// default), startup probes the largest-VRAM adapter. A stored non-zero
    /// index is the user's explicit choice and always wins; the frontend
    /// turns this off when the adapter dropdown is changed by hand. On by
    /// default so hybrid laptops measure the discrete card out of the box.
    pub auto_detect_vram_adapter: bool,
    /// Global key that starts/stops a recording without vicebench
    /// needing focus — `None` to disable. Must be a key name this
    /// crate's macro format understands (the same names shown when a
    /// scene's recorded events are inspected), e.g. "Slash".
    pub recording_hotkey: Option<String>,
    /// Global key that shows/hides the HUD overlay without vicebench
    /// needing focus — `None` to disable. Same key-name rules as
    /// [`Self::recording_hotkey`]; the press is swallowed, never
    /// recorded into a scene. Off by default: the title's own overlays
    /// answer to F9/F10, so a default that swallows those keys would
    /// fight the game — the person picks a key they don't use.
    pub hud_hotkey: Option<String>,
    /// Key that opens and closes the in-game menu the ViceBenchNatives plugin
    /// draws (`vicehook-plugin/hud.h`), `None` for no menu. Pressed during a
    /// recording it stops the recording, so none of the menu's own keys can
    /// end up in it.
    pub game_menu_hotkey: Option<String>,
    /// Global key that adds a camera waypoint to the freecam flythrough
    /// currently being authored (see [`crate::input_macro::CamWaypoint`]),
    /// without vicebench needing focus — `None` to disable. Same key-name
    /// rules as [`Self::recording_hotkey`]. On by default (unlike
    /// [`Self::hud_hotkey`]): freecam authoring is unusable without some way
    /// to add a stop without alt-tabbing, so leaving it unset out of the box
    /// would mean the feature just doesn't work until someone finds the
    /// setting. "Home" is in the same rarely-trainer-bound cluster
    /// [`Self::recording_hotkey`]'s "Insert" default sits in.
    pub cam_waypoint_hotkey: Option<String>,
    /// Global key that undoes the most recently added camera waypoint —
    /// the hotkey counterpart to [`Self::cam_waypoint_hotkey`], for
    /// correcting a stop captured in the wrong spot without alt-tabbing
    /// back to the app. `None` to disable; same key-name rules as
    /// [`Self::recording_hotkey`]. On by default for the same reason as
    /// `cam_waypoint_hotkey`: "End" pairs with "Home" in the same
    /// low-conflict cluster.
    pub undo_cam_waypoint_hotkey: Option<String>,
    /// Global key that lengthens the most recently added stop's leg
    /// duration by [`crate::commands::scenes::LEG_NUDGE_STEP_MS`] — fine
    /// pacing control without alt-tabbing back to the app. `None` to
    /// disable; same key-name rules as [`Self::recording_hotkey`]. On by
    /// default: "PageUp" sits right below "End" on a standard keyboard,
    /// extending the same low-conflict Insert/Home/End cluster rather than
    /// starting a new one, and "Up" reads naturally as "more time."
    pub cam_waypoint_leg_increase_hotkey: Option<String>,
    /// The mirror of [`Self::cam_waypoint_leg_increase_hotkey`] — shortens
    /// the last stop's leg duration by the same step. "PageDown" pairs with
    /// "PageUp" the same way "End" pairs with "Home".
    pub cam_waypoint_leg_decrease_hotkey: Option<String>,
    /// Global key that expands the HUD overlay's compact Freecam tile into
    /// its detailed view (ease value, full hotkey legend) — a display-only
    /// toggle handled entirely by the HUD window itself, not a command.
    /// `None` to disable; same key-name rules as [`Self::recording_hotkey`].
    /// On by default: "Delete" is the one key left in the
    /// Insert/Home/End/PageUp/PageDown block, keeping the whole freecam
    /// hotkey set in one easy-to-remember physical cluster.
    pub freecam_overlay_detail_hotkey: Option<String>,
    /// The ease amount the native plugin's freecam camera uses by default —
    /// how much of the remaining distance it closes per rendered frame (see
    /// `vicehook-plugin/vice_bench_natives.cpp`'s `easeTowards`). Lower is
    /// smoother but laggier, higher is snappier but closer to visibly
    /// stepping between waypoints. A saved scene's own
    /// [`crate::input_macro::Macro::cam_ease_override`] takes precedence
    /// over this when set. Clamped to
    /// [`FREECAM_EASE_MIN`]..=[`FREECAM_EASE_MAX`] by [`Self::sanitize`];
    /// `0.18` matches the native plugin's own original hardcoded constant,
    /// so a config saved before this setting existed behaves identically.
    pub freecam_ease: f32,
    pub output_dir: PathBuf,
    pub scenes_dir: PathBuf,
    /// Where bundled reference scenes (see `reference-scenes/README.md`
    /// at the repo root) are looked for, so "Install reference scene
    /// pack" has something to copy from. Doesn't need to exist — a
    /// build with nothing bundled yet just means the button installs
    /// zero scenes rather than erroring.
    pub reference_scenes_dir: PathBuf,
    /// Where bundled route files (see `route-pack/README.md` at the repo
    /// root) are looked for, so "Install route pack" has something to copy
    /// from. Same graceful-empty rule as [`Self::reference_scenes_dir`]: a
    /// build with nothing bundled yet installs zero routes rather than
    /// erroring.
    pub route_pack_dir: PathBuf,
    pub loop_scene_to_fill_duration: bool,
    /// Collapses any single input-idle gap longer than this many seconds
    /// *during* a recording (not just the leading idle before it starts,
    /// which is always trimmed). `0.0` disables it. Off by default: a
    /// long gap with no new input looks identical whether you stepped
    /// away or were just holding a key through a quiet stretch of road,
    /// so this is a real tradeoff, not a pure improvement — see
    /// `input_macro::trim_mid_idle`'s doc comment.
    pub mid_recording_idle_trim_s: f64,
    /// The HUD overlay's appearance: screen corner, opacity, scale, and
    /// which stat tiles show (and in what order).
    pub hud: HudConfig,
    /// Set once the person dismisses the first-run setup checklist
    /// (point at the layer → install the plugins → get a scene → run a
    /// benchmark), or once all four are satisfied on their own. Never
    /// re-shown after that, even if e.g. history is later cleared.
    pub onboarding_dismissed: bool,
    /// Whether [`Self::move_clashing_hotkeys`] has been through these settings.
    /// Its own default is `false`: settings from before it existed say nothing.
    #[serde(default)]
    pub clashing_hotkeys_moved: bool,
    /// The layer the game last ran under. Auto-detect goes with it when more
    /// than one is installed.
    #[serde(default, deserialize_with = "crate::runner::known_layer")]
    pub last_layer: Option<LayerId>,
    /// What a layer that's told where the game is (Darner) was last started with
    /// by hand, by its id. A run starts it the same way.
    #[serde(default)]
    pub started_with: BTreeMap<String, Vec<String>>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            runner: None,
            last_layer: None,
            started_with: BTreeMap::new(),
            layer_roots: BTreeMap::new(),
            vicehook_plugin_dir: None,
            kerosene_addon_dir: None,
            target_exe: LayerId::VODKA.default_target_exe().to_string(),
            settings_ini_override: None,
            presentmon_exe: None,
            window_title_only: false,
            presentmon_template: metrics::default_presentmon_template(),
            hitch_floor_ms: 1000.0 / 30.0,
            hitch_multiplier: 2.0,
            benchmark_duration_s: 120.0,
            pre_roll_s: 3.0,
            checkpoint_settle_s: 5.0,
            cold_launch_settle_s: 20.0,
            auto_confirm_checkpoint: false,
            auto_apply_additive: false,
            check_for_updates: true,
            vram_adapter_index: 0,
            auto_detect_vram_adapter: true,
            // Previously "F10" — changed because F10 is a common mod-menu/
            // trainer-overlay default (same reasoning the two hotkeys below
            // already gave for staying off by default), so the shipped
            // default was fighting the exact thing it was meant to avoid.
            // Not Insert either, which it was next: that's ViceHook's own key
            // for reloading every plugin.
            recording_hotkey: Some("Slash".to_string()),
            hud_hotkey: None,
            // Kerosene and the layers use the whole F row between them: F11, the
            // default before, is Kerosene's Noclip.
            game_menu_hotkey: Some("BackSlash".to_string()),
            // Next to the recording key. Home, the default before, opens
            // Kerosene's Spooner under the larp layers.
            cam_waypoint_hotkey: Some("Dot".to_string()),
            undo_cam_waypoint_hotkey: Some("End".to_string()),
            // PageUp/PageDown/Delete: the rest of the same physical block
            // End already lives in.
            cam_waypoint_leg_increase_hotkey: Some("PageUp".to_string()),
            cam_waypoint_leg_decrease_hotkey: Some("PageDown".to_string()),
            freecam_overlay_detail_hotkey: Some("Delete".to_string()),
            freecam_ease: DEFAULT_FREECAM_EASE,
            output_dir: PathBuf::from("benchmark-runs"),
            scenes_dir: PathBuf::from("scenes"),
            reference_scenes_dir: PathBuf::from("reference-scenes"),
            route_pack_dir: PathBuf::from("route-pack"),
            loop_scene_to_fill_duration: true,
            mid_recording_idle_trim_s: 0.0,
            hud: HudConfig::default(),
            onboarding_dismissed: false,
            clashing_hotkeys_moved: true,
        }
    }
}

/// Finite-and-in-range clamp for a seconds value; NaN/inf fall back to
/// `fallback`. Keeps stray config values away from `Duration::from_secs_f64`,
/// which panics on exactly those.
fn clamp_secs(value: f64, min: f64, max: f64, fallback: f64) -> f64 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

/// A `Duration` that can never panic: the input is clamped to a finite,
/// in-range value first, then built with `try_from_secs_f64`.
fn duration_or(secs: f64, min: f64, max: f64, fallback: f64) -> Duration {
    let s = clamp_secs(secs, min, max, fallback);
    Duration::try_from_secs_f64(s).unwrap_or(Duration::from_secs_f64(fallback))
}

/// The user-facing explanation shown whenever the config file exists but
/// could not be loaded (parse failure OR any read error besides NotFound).
fn config_corrupt_warning(reason: impl std::fmt::Display) -> String {
    format!(
        "vicebench-config.json couldn't be read ({reason}) — starting from default settings. \
         Your previous settings are kept in vicebench-config.json.damaged."
    )
}

/// The legacy per-layer root fields this shipped with through v0.8.0, and
/// the descriptor id each one folds into under [`AppConfig::layer_roots`].
/// A value-level migration (on the raw [`serde_json::Value`], before
/// [`AppConfig`]'s own `Deserialize` ever runs) rather than a parallel
/// on-disk struct: `AppConfig` has no fields for these keys any more, so
/// they're otherwise silently ignored by serde (no `deny_unknown_fields`
/// here) — lossy for an existing pick. This keeps the migration to the
/// three known legacy keys, isolated from the rest of the config shape, so
/// adding or removing an unrelated field never needs touching it.
const LEGACY_ROOT_FIELDS: [(&str, &str); 3] = [
    ("vodka_root", "vodka"),
    ("larp_more_better_root", "larpmorebetter"),
    ("larp_root", "larpcity"),
];

/// Folds a pre-v0.8.0 config's legacy `vodka_root`/`larp_more_better_root`/
/// `larp_root` keys into `layer_roots`, in place, before deserialization
/// proper. The map takes precedence: a legacy key only fills a slot
/// `layer_roots` doesn't already have one for (there's no way for both to
/// disagree in practice — nothing in this codebase has ever written both —
/// but if a hand-edited file somehow did, the newer shape wins). Legacy
/// keys are left in the `Value`; `AppConfig` has no fields for them, so
/// they're harmlessly ignored by the deserialize that follows. A config
/// that was never JSON object shaped (shouldn't happen — `AppConfig`
/// serializes as an object — but a hand-edited file could be anything) is
/// left untouched; the deserialize that follows reports it as corrupt the
/// normal way.
fn migrate_legacy_roots(value: &mut serde_json::Value) {
    let Some(obj) = value.as_object_mut() else {
        return;
    };
    let mut layer_roots = obj
        .get("layer_roots")
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    for (legacy_key, id) in LEGACY_ROOT_FIELDS {
        if let Some(root) = obj.get(legacy_key).and_then(|v| v.as_str()) {
            layer_roots
                .entry(id.to_string())
                .or_insert_with(|| serde_json::Value::String(root.to_string()));
        }
    }
    if !layer_roots.is_empty() {
        obj.insert(
            "layer_roots".to_string(),
            serde_json::Value::Object(layer_roots),
        );
    }
}

/// Test-only override for [`AppConfig::config_path`], set once per test binary
/// by [`set_test_config_path`]. `None` in production and in any test that
/// hasn't asked for isolation, so the real path derivation is untouched.
#[cfg(test)]
static TEST_CONFIG_PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

#[cfg(test)]
fn test_config_path() -> Option<PathBuf> {
    TEST_CONFIG_PATH.get().cloned()
}

/// Point `config_path()` at an isolated file for this test binary, so a command
/// that persists (dismiss_onboarding, set_benchmark_duration, save_app_config)
/// writes to a temp file instead of next to the test executable — and no test
/// ever reads a stale `vicebench-config.json` left by a real run. Set once per
/// binary; later calls are no-ops (the first caller's path wins, which is fine:
/// every persisting test shares that one isolated file).
#[cfg(test)]
pub(crate) fn set_test_config_path(path: PathBuf) {
    let _ = TEST_CONFIG_PATH.set(path);
}

impl AppConfig {
    fn config_path() -> PathBuf {
        // Isolated path for tests (see `set_test_config_path`); never set in
        // production, so the real derivation below is what ships.
        #[cfg(test)]
        if let Some(path) = test_config_path() {
            return path;
        }
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("vicebench-config.json")))
            .unwrap_or_else(|| PathBuf::from("vicebench-config.json"))
    }

    /// Loads the config, returning it plus an optional warning for the case
    /// where the file EXISTS but couldn't be parsed (a corrupt/hand-edited
    /// file). A missing file is normal (first launch) and returns no warning;
    /// a corrupt one silently resetting to defaults would lose the person's
    /// paths/hotkey/durations without explanation, so we surface it.
    pub fn load() -> (Self, Option<String>) {
        Self::load_from(&Self::config_path())
    }

    /// The path-taking core of [`Self::load`]. Only `NotFound` is the normal
    /// first-launch case; every other read error (invalid UTF-8 from a partial
    /// write, permissions, a directory in the way) also warns instead of
    /// silently resetting the user's settings.
    fn load_from(path: &std::path::Path) -> (Self, Option<String>) {
        let mut corrupt_warning: Option<String> = None;
        let mut config: Self = match std::fs::read_to_string(path) {
            Ok(text) => {
                match serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
                {
                    Ok(mut value) => {
                        migrate_legacy_roots(&mut value);
                        match serde_json::from_value(value) {
                            Ok(cfg) => cfg,
                            Err(e) => {
                                corrupt_warning = Some(config_corrupt_warning(e));
                                Self::default()
                            }
                        }
                    }
                    Err(e) => {
                        corrupt_warning = Some(config_corrupt_warning(e));
                        Self::default()
                    }
                }
            }
            // No file yet — first launch; defaults are correct, nothing lost.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            // The file is there but unreadable (invalid UTF-8, locked, denied):
            // resetting silently would lose the person's settings with no clue.
            Err(e) => {
                corrupt_warning = Some(config_corrupt_warning(e));
                Self::default()
            }
        };
        if corrupt_warning.is_some() {
            // The next save would write the defaults over it.
            let _ = std::fs::copy(path, path.with_extension("json.damaged"));
        }
        // Each layer's folder is re-guessed while unset, so a deliberate
        // "none of the above" from the person always wins until the next
        // launch tries again.
        for runner in LayerId::all() {
            let id = runner.descriptor().id;
            if !config.layer_roots.contains_key(id)
                && let Some(root) = runner.autodetect_root()
            {
                config.layer_roots.insert(id.to_string(), root);
            }
        }
        // A hand-edited config file could carry a negative/NaN/huge duration;
        // clamp before anything downstream feeds it to `Duration::from_secs_f64`.
        config.sanitize();
        // The folder may only just have been found: watch its program, not the
        // default one.
        config.sync_target_exe_to_runner();
        (config, corrupt_warning)
    }

    /// The PresentMon to measure with, unless the window title was chosen.
    pub fn presentmon(&self) -> Option<PathBuf> {
        self.presentmon_exe
            .clone()
            .filter(|_| !self.window_title_only)
    }

    /// The layer in effect: the manual pick if there is one, then the one the
    /// game last ran under, otherwise whichever layer's install folder is known or found first — VODKA
    /// checked first, so a machine with more than one keeps benchmarking
    /// VODKA until the person switches. `None` when no layer is installed
    /// (or picked) yet.
    pub fn active_runner(&self) -> Option<LayerId> {
        if let Some(runner) = self.runner {
            return Some(runner);
        }
        // The integrated layers go before additional ones, which are for whoever
        // picks them, or has none of the others.
        let has = |runner: LayerId| self.layer_roots.contains_key(runner.descriptor().id);
        if let Some(runner) = self.last_layer
            && has(runner)
            && (runner.is_integrated() || !LayerId::ALL.into_iter().any(has))
        {
            return Some(runner);
        }
        if let Some(runner) = LayerId::all()
            .into_iter()
            .find(|runner| self.layer_roots.contains_key(runner.descriptor().id))
        {
            return Some(runner);
        }
        LayerId::all()
            .into_iter()
            .find(|runner| runner.autodetect_root().is_some())
    }

    /// The install folder of the layer in effect, if it's known. `None`
    /// when no layer is picked/found, or when a manually picked layer's
    /// folder hasn't been set or found yet.
    pub fn active_root(&self) -> Option<&std::path::Path> {
        self.root_for(self.active_runner()?)
    }

    /// The install folder of a specific layer, if it's known — independent of
    /// which layer is in effect. A scene dictates its own layer (see
    /// [`crate::input_macro::Macro::layer`]), so Start resolves the scene's
    /// layer's folder here rather than [`Self::active_root`].
    pub fn root_for(&self, runner: LayerId) -> Option<&std::path::Path> {
        self.layer_roots
            .get(runner.descriptor().id)
            .map(PathBuf::as_path)
    }

    /// The arguments to start `runner` with, for a layer that's told where the
    /// game is (see [`crate::launch::start_args`]).
    pub fn start_args(&self, runner: LayerId) -> Option<Vec<String>> {
        if !runner.is_told_the_game() {
            return None;
        }
        let last = self.started_with.get(runner.descriptor().id);
        let game = crate::game_scan::find_title(self, runner).map(|hit| hit.exe_path);
        let root = self.root_for(runner);
        crate::launch::start_args(runner, root, last.map(Vec::as_slice), game.as_deref())
    }

    /// Points a layer's install folder at `root`. Used when auto-detection
    /// finds a layer's folder at run time (see `App::start_benchmark`), so the
    /// find sticks instead of being re-probed on every start.
    pub fn set_root(&mut self, runner: LayerId, root: PathBuf) {
        self.layer_roots
            .insert(runner.descriptor().id.to_string(), root);
    }

    /// Builder form of [`Self::set_root`], for constructing a one-off config
    /// in a test or a call site that already has `self` by value — in place
    /// of the struct-literal `AppConfig { vodka_root: Some(root), .. }` shape
    /// the three separate fields used to allow.
    #[cfg(test)]
    pub(crate) fn with_root(mut self, runner: LayerId, root: PathBuf) -> Self {
        self.set_root(runner, root);
        self
    }

    /// Gives the manually picked layer one auto-detect try when its
    /// folder is still unset — so switching to a layer that's installed
    /// (but not yet pointed at) just works, instead of demanding a browse.
    pub fn autodetect_picked_root(&mut self) {
        if let Some(runner) = self.runner
            && !self.layer_roots.contains_key(runner.descriptor().id)
            && let Some(root) = runner.autodetect_root()
        {
            self.set_root(runner, root);
        }
    }

    /// Points the watched process at the layer in effect's default, but
    /// only while it's still on some layer's default — a name the person
    /// typed by hand is never overwritten by a switch.
    pub fn sync_target_exe_to_runner(&mut self) {
        if let Some(runner) = self.active_runner()
            // The title's own name was VODKA's until 0.17.
            && (self.target_exe == crate::runner::contracts::TITLE_EXE
                || self.target_exe == crate::runner::contracts::VODKA_OLD_EXE
                || LayerId::all()
                    .iter()
                    .any(|r| self.target_exe == r.default_target_exe()))
        {
            self.target_exe = runner.default_target_exe().to_string();
        }
    }

    /// Persists the config to disk. Returns an error if serialization or the
    /// write fails (e.g. a locked file, a full disk, or a non-finite float
    /// that `serde_json` can't represent) so callers can tell the user their
    /// settings didn't actually save — instead of silently pretending they did.
    pub fn save(&self) -> Result<(), String> {
        self.save_to(&Self::config_path())
    }

    /// Path-taking core of [`Self::save`] (so tests can write into a tempdir).
    /// Writes via temp+rename so a crash mid-save can't truncate the previous
    /// hand-editable config; the temp is removed on failure and the old file
    /// stays intact.
    fn save_to(&self, path: &std::path::Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Couldn't save settings: {e}"))?;
        crate::store_util::write_atomic(path, text.as_bytes())
            .map_err(|e| format!("Couldn't write the settings file: {e}"))?;
        Ok(())
    }

    /// Three default keys turned out to be other mods' own, so one press did two
    /// things: opening the menu switched Kerosene's noclip on. Settings saved
    /// with those defaults move to the new ones, once. After that any key goes,
    /// those included.
    fn move_clashing_hotkeys(&mut self) {
        if std::mem::replace(&mut self.clashing_hotkeys_moved, true) {
            return;
        }
        let new = Self::default();
        for (key, old, new) in [
            (&mut self.game_menu_hotkey, "F11", new.game_menu_hotkey),
            (&mut self.recording_hotkey, "Insert", new.recording_hotkey),
            (
                &mut self.cam_waypoint_hotkey,
                "Home",
                new.cam_waypoint_hotkey,
            ),
        ] {
            if key.as_deref() == Some(old) {
                *key = new;
            }
        }
    }

    /// Clamps every duration to a finite, in-range value. `save_app_config`
    /// assigns the whole frontend-supplied config and `load` reads a
    /// hand-editable JSON file, so a stray negative/NaN/huge value would
    /// otherwise reach `Duration::from_secs_f64` — which panics on exactly
    /// those — and poison the global state lock, killing the telemetry thread
    /// and bricking the app until restart.
    pub fn sanitize(&mut self) {
        self.move_clashing_hotkeys();
        if self.presentmon_template == metrics::OLD_PRESENTMON_TEMPLATE {
            self.presentmon_template = metrics::default_presentmon_template();
        }
        self.benchmark_duration_s = clamp_secs(self.benchmark_duration_s, 1.0, 86400.0, 120.0);
        self.pre_roll_s = clamp_secs(self.pre_roll_s, 0.0, 300.0, 3.0);
        // `0.0` means "no settle wait — start right away" and stays 0; NaN/inf
        // fall back to the default. Capped at a minute: a longer wait is just
        // dead time before every checkpointed run, and the point of the window
        // is to cover teleport streaming, not to idle indefinitely.
        self.checkpoint_settle_s = clamp_secs(self.checkpoint_settle_s, 0.0, 60.0, 5.0);
        // Same discipline, same range as `checkpoint_settle_s` above — a cold
        // boot's init is longer but still bounded, not an indefinite wait.
        self.cold_launch_settle_s = clamp_secs(self.cold_launch_settle_s, 0.0, 60.0, 20.0);
        // `0.0` means "off" and must stay 0, so only a NONZERO value is
        // clamped — and then to at least 0.15 s: below that, `trim_mid_idle`
        // subtracts `COLLAPSED_GAP_MS` (150 ms) from a gap that can be
        // smaller than 150, which underflows (panic in debug, wrapping to
        // ~2⁶⁴ in release). NaN/inf fall back to off; a huge finite value
        // is harmless downstream (the ms cast saturates), so it's clamped
        // to a day like the other durations.
        self.mid_recording_idle_trim_s = if self.mid_recording_idle_trim_s > 0.0 {
            clamp_secs(self.mid_recording_idle_trim_s, 0.15, 86400.0, 0.15)
        } else {
            0.0
        };
        // Clamp the hitch thresholds so a hand-edited config can't poison
        // hitch detection. Floor: 0…10 000 ms (0 disables the floor, 10 s is
        // absurdly high but harmless). Multiplier: 1…10 (below 1 would mark
        // every frame a hitch; above 10 is useless). NaN/inf fall back to the
        // defaults first, since `clamp` passes NaN straight through.
        if !self.hitch_floor_ms.is_finite() {
            self.hitch_floor_ms = 1000.0 / 30.0;
        } else {
            self.hitch_floor_ms = self.hitch_floor_ms.clamp(0.0, 10_000.0);
        }
        if !self.hitch_multiplier.is_finite() {
            self.hitch_multiplier = 2.0;
        } else {
            self.hitch_multiplier = self.hitch_multiplier.clamp(1.0, 10.0);
        }
        // HUD overlay: opacity/scale clamped so a hand-edited config can't
        // make the overlay invisible or enormous (NaN/inf fall back to the
        // defaults first, since `clamp` passes NaN straight through). The
        // tile list is deduped and topped up with any tiles missing from it
        // — a config saved before a tile shipped, or a hand-edited file with
        // holes — in default order.
        self.hud.opacity = if self.hud.opacity.is_finite() {
            self.hud.opacity.clamp(HUD_OPACITY_MIN, HUD_OPACITY_MAX)
        } else {
            1.0
        };
        self.hud.scale = if self.hud.scale.is_finite() {
            self.hud.scale.clamp(HUD_SCALE_MIN, HUD_SCALE_MAX)
        } else {
            1.0
        };
        let mut seen = std::collections::HashSet::new();
        self.hud.tiles.retain(|t| seen.insert(t.id));
        for &id in HudTileId::ALL.iter() {
            if !seen.contains(&id) {
                self.hud.tiles.push(HudTile { id, visible: true });
            }
        }
        // Same NaN/inf-falls-back-to-default, then-clamp discipline as the
        // HUD appearance values above.
        self.freecam_ease = if self.freecam_ease.is_finite() {
            self.freecam_ease.clamp(FREECAM_EASE_MIN, FREECAM_EASE_MAX)
        } else {
            DEFAULT_FREECAM_EASE
        };
    }

    /// Benchmark target as a `Duration` — guaranteed non-panicking even if the
    /// config somehow holds an invalid value.
    pub fn benchmark_duration(&self) -> Duration {
        duration_or(self.benchmark_duration_s, 1.0, 86400.0, 120.0)
    }

    /// Pre-roll lead-in as a `Duration` — guaranteed non-panicking.
    pub fn pre_roll(&self) -> Duration {
        duration_or(self.pre_roll_s, 0.0, 300.0, 3.0)
    }

    /// A verified checkpoint's settle window as a `Duration` — guaranteed
    /// non-panicking. `0.0` yields a zero-length window (start right away).
    pub fn checkpoint_settle(&self) -> Duration {
        duration_or(self.checkpoint_settle_s, 0.0, 60.0, 5.0)
    }

    /// A cold-launched run's settle window as a `Duration` — guaranteed
    /// non-panicking. `0.0` yields a zero-length window (start right away).
    pub fn cold_launch_settle(&self) -> Duration {
        duration_or(self.cold_launch_settle_s, 0.0, 60.0, 20.0)
    }

    /// Resolves `settings.ini`'s path: the explicit override if set,
    /// otherwise derived from the layer in effect's install folder (VODKA
    /// via its `launcher-config.json`'s own `dataDir`; larp-more-better and
    /// LARPCity via their `data` folder — see [`LayerId::resolve_settings_ini`]).
    pub fn resolve_settings_ini_path(&self) -> Option<PathBuf> {
        if let Some(p) = &self.settings_ini_override {
            return Some(p.clone());
        }
        let runner = self.active_runner()?;
        runner.resolve_settings_ini(self.active_root()?)
    }

    fn abs(&self, p: &std::path::Path) -> PathBuf {
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(|d| d.join(p)))
                .unwrap_or_else(|| p.to_path_buf())
        }
    }

    pub fn output_dir_abs(&self) -> PathBuf {
        self.abs(&self.output_dir)
    }

    pub fn scenes_dir_abs(&self) -> PathBuf {
        self.abs(&self.scenes_dir)
    }

    pub fn reference_scenes_dir_abs(&self) -> PathBuf {
        self.abs(&self.reference_scenes_dir)
    }

    pub fn route_pack_dir_abs(&self) -> PathBuf {
        self.abs(&self.route_pack_dir)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn sanitize_clamps_negative_and_non_finite_durations() {
        let mut config = AppConfig {
            benchmark_duration_s: -5.0,
            pre_roll_s: f64::NAN,
            ..Default::default()
        };
        config.sanitize();
        assert!(config.benchmark_duration_s >= 1.0);
        assert!(config.pre_roll_s >= 0.0);
        assert!(config.benchmark_duration_s.is_finite());
        assert!(config.pre_roll_s.is_finite());
    }

    /// Saved settings carry the template that could never be read live. One the
    /// person wrote themselves is left alone.
    #[test]
    fn sanitize_replaces_the_old_presentmon_template() {
        let mut config = AppConfig {
            presentmon_template: metrics::OLD_PRESENTMON_TEMPLATE.to_string(),
            ..Default::default()
        };
        config.sanitize();
        assert!(config.presentmon_template.contains("--output_stdout"));
        config.presentmon_template = "mine {out}".to_string();
        config.sanitize();
        assert_eq!(config.presentmon_template, "mine {out}");
    }

    #[test]
    fn keys_that_clash_with_other_mods_move_once() {
        let mut config: AppConfig = serde_json::from_str(
            r#"{"game_menu_hotkey":"F11","recording_hotkey":"F8","cam_waypoint_hotkey":"Home"}"#,
        )
        .unwrap();
        config.sanitize();
        assert_eq!(config.game_menu_hotkey.as_deref(), Some("BackSlash"));
        assert_eq!(config.recording_hotkey.as_deref(), Some("F8"));
        assert_eq!(config.cam_waypoint_hotkey.as_deref(), Some("Dot"));
        // Chosen again on purpose: left alone.
        config.game_menu_hotkey = Some("F11".to_string());
        let mut again: AppConfig =
            serde_json::from_str(&serde_json::to_string(&config).unwrap()).unwrap();
        again.sanitize();
        assert_eq!(again.game_menu_hotkey.as_deref(), Some("F11"));
    }

    #[test]
    fn sanitize_rejects_infinity() {
        let mut config = AppConfig {
            benchmark_duration_s: f64::INFINITY,
            pre_roll_s: f64::NEG_INFINITY,
            ..Default::default()
        };
        config.sanitize();
        assert!(config.benchmark_duration_s.is_finite());
        assert!(config.pre_roll_s.is_finite());
    }

    #[test]
    fn sanitize_leaves_valid_values_untouched() {
        let mut config = AppConfig {
            benchmark_duration_s: 120.0,
            pre_roll_s: 3.0,
            ..Default::default()
        };
        config.sanitize();
        assert_eq!(config.benchmark_duration_s, 120.0);
        assert_eq!(config.pre_roll_s, 3.0);
    }

    /// The C1 regression: a stray config value used to reach
    /// `Duration::from_secs_f64`, which panics on negative/NaN/overflow — and
    /// the panic poisoned the global lock, killing the telemetry thread. These
    /// getters must survive any input a hand-edited config or the frontend
    /// could throw at them.
    /// `save()` must never leave a half-written config behind: it goes
    /// through `store_util::write_atomic` (temp file + rename), so a
    /// successful save leaves no `.tmp` sibling and the file it does leave
    /// is always whole, valid JSON — never truncated mid-write.
    #[test]
    fn save_writes_atomically_with_no_leftover_tmp_file() {
        let dir = std::env::temp_dir().join(format!(
            "vicebench-appconfig-save-tests-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        set_test_config_path(dir.join("vicebench-config.json"));

        AppConfig::default().save().unwrap();

        let path = AppConfig::config_path();
        assert!(path.is_file(), "save() must leave the config file in place");
        let mut tmp_os = path.as_os_str().to_os_string();
        tmp_os.push(".tmp");
        assert!(
            !PathBuf::from(tmp_os).exists(),
            "save() must not leave a .tmp file behind"
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            serde_json::from_str::<AppConfig>(&text).is_ok(),
            "the saved file must be whole, parseable JSON"
        );
    }

    #[test]
    fn duration_getters_never_panic_on_bad_config() {
        let mut config = AppConfig::default();
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, 1e30] {
            config.benchmark_duration_s = bad;
            config.pre_roll_s = bad;
            config.checkpoint_settle_s = bad;
            config.cold_launch_settle_s = bad;
            let _ = config.benchmark_duration();
            let _ = config.pre_roll();
            let _ = config.checkpoint_settle();
            let _ = config.cold_launch_settle();
        }
    }

    /// An existing config file that can't be read (here: invalid UTF-8, the
    /// shape a partial write cut mid-character leaves) must produce the same
    /// visible warning as a JSON parse failure, not the silent first-launch
    /// default path. Only a missing file is silent.
    #[test]
    fn load_warns_when_an_existing_config_cannot_be_read() {
        let dir = tempfile::tempdir().unwrap();

        // Missing file: normal first launch, no warning.
        let missing = dir.path().join("missing-config.json");
        let (cfg, warning) = AppConfig::load_from(&missing);
        assert!(warning.is_none(), "missing config must be silent");
        assert_eq!(cfg.benchmark_duration_s, 120.0);

        // Existing file with invalid UTF-8 bytes: must warn.
        let invalid = dir.path().join("vicebench-config.json");
        std::fs::write(&invalid, [0xFF, 0xFE, 0x80]).unwrap();
        let (cfg, warning) = AppConfig::load_from(&invalid);
        let warning = warning.expect("unreadable config must produce a warning");
        assert!(
            warning.contains("vicebench-config.json"),
            "warning should name the config file: {warning}"
        );
        assert_eq!(cfg.benchmark_duration_s, 120.0);

        // A parse failure (corrupt but valid UTF-8) still warns as before.
        std::fs::write(&invalid, "{ not json").unwrap();
        let (_cfg, warning) = AppConfig::load_from(&invalid);
        assert!(warning.is_some(), "corrupt JSON must produce a warning");
    }

    /// A config written by a pre-v0.8.0 build — the three separate
    /// `vodka_root`/`larp_more_better_root`/`larp_root` fields, no
    /// `layer_roots` at all — must still load, with each legacy root folded
    /// into `layer_roots` under its layer's descriptor id. This is the
    /// backward-compatible migration [`migrate_legacy_roots`] exists for:
    /// an existing pick must survive the upgrade, not silently vanish.
    #[test]
    fn legacy_three_field_config_still_loads_and_maps_to_the_right_roots() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vicebench-config.json");
        std::fs::write(
            &path,
            r#"{
                "runner": "vodka",
                "vodka_root": "C:\\VODKA",
                "larp_more_better_root": "C:\\lmb",
                "larp_root": "C:\\Larp"
            }"#,
        )
        .unwrap();

        let (config, warning) = AppConfig::load_from(&path);
        assert!(warning.is_none(), "a legacy-shaped file is not corrupt");
        assert_eq!(
            config.root_for(LayerId::VODKA),
            Some(std::path::Path::new("C:\\VODKA"))
        );
        assert_eq!(
            config.root_for(LayerId::LARP_MORE_BETTER),
            Some(std::path::Path::new("C:\\lmb"))
        );
        assert_eq!(
            config.root_for(LayerId::LARP_CITY),
            Some(std::path::Path::new("C:\\Larp"))
        );
    }

    /// A config that already has `layer_roots` wins over any legacy field
    /// present alongside it (a hand-edited file could carry both) — the
    /// newer shape is never overwritten by the older one it superseded.
    #[test]
    fn layer_roots_takes_precedence_over_a_legacy_field_for_the_same_layer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vicebench-config.json");
        std::fs::write(
            &path,
            r#"{
                "vodka_root": "C:\\StaleVODKA",
                "layer_roots": { "vodka": "C:\\RealVODKA" }
            }"#,
        )
        .unwrap();

        let (config, _warning) = AppConfig::load_from(&path);
        assert_eq!(
            config.root_for(LayerId::VODKA),
            Some(std::path::Path::new("C:\\RealVODKA"))
        );
    }

    /// `save` → `load` round-trips `layer_roots` exactly, and never writes
    /// the legacy fields back (there's nowhere left to put them — the
    /// struct has no fields for them any more).
    #[test]
    fn save_then_load_round_trips_the_layer_roots_map() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vicebench-config.json");

        let mut config = AppConfig {
            runner: Some(LayerId::LARP_CITY),
            ..Default::default()
        };
        config.set_root(LayerId::VODKA, PathBuf::from("C:\\VODKA"));
        config.set_root(LayerId::LARP_CITY, PathBuf::from("C:\\Larp"));
        config.save_to(&path).unwrap();

        let saved_text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !saved_text.contains("vodka_root"),
            "save must not write the retired legacy field names: {saved_text}"
        );

        let (loaded, warning) = AppConfig::load_from(&path);
        assert!(warning.is_none());
        assert_eq!(
            loaded.root_for(LayerId::VODKA),
            Some(std::path::Path::new("C:\\VODKA"))
        );
        assert_eq!(
            loaded.root_for(LayerId::LARP_CITY),
            Some(std::path::Path::new("C:\\Larp"))
        );
    }

    /// `save` must replace the config via temp+rename: a blocked temp write
    /// fails without touching the config already on disk, and a successful
    /// save/overwrite leaves no `.tmp` sibling. Before the fix the direct write
    /// ignored the blocked `.tmp` path, overwrote the old config and returned
    /// `Ok`.
    #[test]
    fn save_is_atomic_and_preserves_the_previous_config_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vicebench-config.json");
        let mut config = AppConfig {
            benchmark_duration_s: 60.0,
            ..Default::default()
        };
        config.save_to(&path).unwrap();

        let on_disk: AppConfig =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(on_disk.benchmark_duration_s, 60.0);
        assert!(
            !dir.path().join("vicebench-config.json.tmp").exists(),
            "successful save must not leave a temp file"
        );

        let tmp_blocker = dir.path().join("vicebench-config.json.tmp");
        std::fs::create_dir_all(&tmp_blocker).unwrap();
        config.benchmark_duration_s = 30.0;
        let err = config
            .save_to(&path)
            .expect_err("save must fail when its temp file can't be written");
        assert!(
            err.contains("Couldn't write the settings file"),
            "unexpected error: {err}"
        );
        let after: AppConfig =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            after.benchmark_duration_s, 60.0,
            "failed save must not touch the old config"
        );

        std::fs::remove_dir_all(&tmp_blocker).unwrap();
        config.save_to(&path).unwrap();
        let final_cfg: AppConfig =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(final_cfg.benchmark_duration_s, 30.0);
        assert!(!tmp_blocker.exists(), "rename must consume the temp file");
    }

    /// A layer that isn't in this VIceBench's list, from another layers.json or
    /// a newer version, costs that one choice and nothing else.
    #[test]
    fn an_unknown_layer_doesnt_reset_the_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vicebench-config.json");
        let mut json = serde_json::to_value(AppConfig {
            benchmark_duration_s: 300.0,
            ..Default::default()
        })
        .unwrap();
        json["runner"] = "someone-elses".into();
        json["last_layer"] = "someone-elses".into();
        std::fs::write(&path, json.to_string()).unwrap();
        let (config, warning) = AppConfig::load_from(&path);
        assert_eq!(warning, None);
        assert_eq!(config.benchmark_duration_s, 300.0);
        assert_eq!((config.runner, config.last_layer), (None, None));
    }

    #[test]
    fn damaged_settings_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vicebench-config.json");
        std::fs::write(&path, "{ \"benchmark_duration_s\": 30").unwrap();
        let (_, warning) = AppConfig::load_from(&path);
        assert!(warning.unwrap().contains("vicebench-config.json.damaged"));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("vicebench-config.json.damaged")).unwrap(),
            "{ \"benchmark_duration_s\": 30"
        );
    }

    #[test]
    fn choosing_the_window_title_keeps_presentmons_path() {
        let mut config = AppConfig {
            presentmon_exe: Some("PresentMon.exe".into()),
            ..Default::default()
        };
        assert!(config.presentmon().is_some());
        config.window_title_only = true;
        assert_eq!(config.presentmon(), None);
        assert!(config.presentmon_exe.is_some());
    }
}
