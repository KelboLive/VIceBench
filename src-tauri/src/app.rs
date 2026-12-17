//! Application state: persisted settings, the live monitor/input engine,
//! and everything each tab needs. This module owns the state machine only —
//! polling the monitor, advancing an active run, and the onboarding
//! checklist. Drawing and navigation live in the Tauri frontend; the
//! telemetry thread and the command surface drive the methods below.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{
    build_identity::{self, BuildIdentity},
    config_snapshot, hardware, input_macro, metrics,
    metrics::{Hitch, Snapshot},
    run_record::{self, RunRecord, RunStore, Stats},
    runner::Runner,
    settings_ini,
};

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum MessageKind {
    Info,
    Warn,
    Error,
}

/// One step of the first-run "getting started" checklist, as the frontend
/// renders it: a label, whether it's already done, and which tab the
/// frontend should jump to when the person clicks it (a tab id, not a Rust
/// enum — navigation is frontend-owned).
#[derive(Clone, Debug, Serialize)]
pub struct OnboardingStep {
    pub label: String,
    pub done: bool,
    pub tab: &'static str,
}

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
    pub runner: Option<Runner>,
    /// VODKA's install folder (where `vodka.exe` / `vodka-launcher.exe`
    /// and `launcher-config.json` live). Used only to auto-fill the
    /// settings below; everything remains editable independently.
    /// Auto-detected on every launch while this is `None` (see
    /// [`Runner::autodetect_root`]) — picking it by hand always
    /// wins and stops the guessing; clearing it again just means it'll
    /// be re-guessed next launch rather than staying unset.
    pub vodka_root: Option<PathBuf>,
    /// larp-more-better's install folder (the folder whose `bin\larp.exe`
    /// and `bin\settings-template.ini` mark it). Same auto-detect/override
    /// rules as [`Self::vodka_root`], for the general-purpose in-process
    /// runtime.
    pub larp_more_better_root: Option<PathBuf>,
    /// LARPCity's install folder (the `Larp` folder whose `bin\larp.exe`
    /// is the runtime). Same auto-detect/override rules as
    /// [`Self::vodka_root`], for the layer that maps the title
    /// in-process instead of running it as its own process.
    pub larp_root: Option<PathBuf>,
    /// GTA VI's `mods` folder, where `ViceBenchNatives.asi`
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
    pub presentmon_template: String,
    pub hitch_floor_ms: f64,
    pub hitch_multiplier: f64,
    pub benchmark_duration_s: f64,
    pub pre_roll_s: f64,
    pub vram_adapter_index: u32,
    /// Global key that starts/stops a recording without vicebench
    /// needing focus — `None` to disable. Must be a key name this
    /// crate's macro format understands (the same names shown when a
    /// scene's recorded events are inspected), e.g. "F10".
    pub recording_hotkey: Option<String>,
    pub output_dir: PathBuf,
    pub scenes_dir: PathBuf,
    /// Where bundled reference scenes (see `reference-scenes/README.md`
    /// at the repo root) are looked for, so "Install reference scene
    /// pack" has something to copy from. Doesn't need to exist — a
    /// build with nothing bundled yet just means the button installs
    /// zero scenes rather than erroring.
    pub reference_scenes_dir: PathBuf,
    pub loop_scene_to_fill_duration: bool,
    /// Collapses any single input-idle gap longer than this many seconds
    /// *during* a recording (not just the leading idle before it starts,
    /// which is always trimmed). `0.0` disables it. Off by default: a
    /// long gap with no new input looks identical whether you stepped
    /// away or were just holding a key through a quiet stretch of road,
    /// so this is a real tradeoff, not a pure improvement — see
    /// `input_macro::trim_mid_idle`'s doc comment.
    pub mid_recording_idle_trim_s: f64,
    /// Set once the person dismisses the first-run setup checklist
    /// (point at the layer → get a scene → run a benchmark), or once all
    /// three are satisfied on their own. Never re-shown after that, even
    /// if e.g. history is later cleared.
    pub onboarding_dismissed: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            runner: None,
            vodka_root: None,
            larp_more_better_root: None,
            larp_root: None,
            vicehook_plugin_dir: None,
            kerosene_addon_dir: None,
            target_exe: "game_scarlett_master.exe".to_string(),
            settings_ini_override: None,
            presentmon_exe: None,
            presentmon_template: metrics::default_presentmon_template(),
            hitch_floor_ms: 1000.0 / 30.0,
            hitch_multiplier: 2.0,
            benchmark_duration_s: 120.0,
            pre_roll_s: 3.0,
            vram_adapter_index: 0,
            recording_hotkey: Some("F10".to_string()),
            output_dir: PathBuf::from("benchmark-runs"),
            scenes_dir: PathBuf::from("scenes"),
            reference_scenes_dir: PathBuf::from("reference-scenes"),
            loop_scene_to_fill_duration: true,
            mid_recording_idle_trim_s: 0.0,
            onboarding_dismissed: false,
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

impl AppConfig {
    fn config_path() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("vicebench-config.json")))
            .unwrap_or_else(|| PathBuf::from("vicebench-config.json"))
    }

    pub fn load() -> Self {
        let mut config: Self = std::fs::read_to_string(Self::config_path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        // Each layer's folder is re-guessed while unset, so a deliberate
        // "none of the above" from the person always wins until the next
        // launch tries again.
        if config.vodka_root.is_none() {
            config.vodka_root = Runner::Vodka.autodetect_root();
        }
        if config.larp_more_better_root.is_none() {
            config.larp_more_better_root = Runner::LarpMoreBetter.autodetect_root();
        }
        if config.larp_root.is_none() {
            config.larp_root = Runner::LarpCity.autodetect_root();
        }
        // A hand-edited config file could carry a negative/NaN/huge duration;
        // clamp before anything downstream feeds it to `Duration::from_secs_f64`.
        config.sanitize();
        config
    }

    /// The layer in effect: the manual pick if there is one, otherwise
    /// whichever layer's install folder is known or found first — VODKA
    /// checked first, so a machine with more than one keeps benchmarking
    /// VODKA until the person switches. `None` when no layer is installed
    /// (or picked) yet.
    pub fn active_runner(&self) -> Option<Runner> {
        if let Some(runner) = self.runner {
            return Some(runner);
        }
        if self.vodka_root.is_some() {
            return Some(Runner::Vodka);
        }
        if self.larp_more_better_root.is_some() {
            return Some(Runner::LarpMoreBetter);
        }
        if self.larp_root.is_some() {
            return Some(Runner::LarpCity);
        }
        Runner::ALL.into_iter().find(|runner| runner.autodetect_root().is_some())
    }

    /// The install folder of the layer in effect, if it's known. `None`
    /// when no layer is picked/found, or when a manually picked layer's
    /// folder hasn't been set or found yet.
    pub fn active_root(&self) -> Option<&std::path::Path> {
        match self.active_runner()? {
            Runner::Vodka => self.vodka_root.as_deref(),
            Runner::LarpMoreBetter => self.larp_more_better_root.as_deref(),
            Runner::LarpCity => self.larp_root.as_deref(),
        }
    }

    /// The install folder slot for a given layer, so the three can be
    /// read/written through one place (auto-detection on a runner switch,
    /// say).
    fn root_slot(&mut self, runner: Runner) -> &mut Option<PathBuf> {
        match runner {
            Runner::Vodka => &mut self.vodka_root,
            Runner::LarpMoreBetter => &mut self.larp_more_better_root,
            Runner::LarpCity => &mut self.larp_root,
        }
    }

    /// Gives the manually picked layer one auto-detect try when its
    /// folder is still unset — so switching to a layer that's installed
    /// (but not yet pointed at) just works, instead of demanding a browse.
    pub fn autodetect_picked_root(&mut self) {
        if let Some(runner) = self.runner {
            if self.root_slot(runner).is_none() {
                *self.root_slot(runner) = runner.autodetect_root();
            }
        }
    }

    /// Points the watched process at the layer in effect's default, but
    /// only while it's still on some layer's default — a name the person
    /// typed by hand is never overwritten by a switch.
    pub fn sync_target_exe_to_runner(&mut self) {
        if let Some(runner) = self.active_runner()
            && Runner::ALL.iter().any(|r| self.target_exe == r.default_target_exe())
        {
            self.target_exe = runner.default_target_exe().to_string();
        }
    }

    pub fn save(&self) {
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::config_path(), text);
        }
    }

    /// Clamps every duration to a finite, in-range value. `save_app_config`
    /// assigns the whole frontend-supplied config and `load` reads a
    /// hand-editable JSON file, so a stray negative/NaN/huge value would
    /// otherwise reach `Duration::from_secs_f64` — which panics on exactly
    /// those — and poison the global state lock, killing the telemetry thread
    /// and bricking the app until restart.
    pub fn sanitize(&mut self) {
        self.benchmark_duration_s = clamp_secs(self.benchmark_duration_s, 1.0, 86400.0, 120.0);
        self.pre_roll_s = clamp_secs(self.pre_roll_s, 0.0, 300.0, 3.0);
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

    /// Resolves `settings.ini`'s path: the explicit override if set,
    /// otherwise derived from the layer in effect's install folder (VODKA
    /// via its `launcher-config.json`'s own `dataDir`; larp-more-better and
    /// LARPCity via their `data` folder — see [`Runner::resolve_settings_ini`]).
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
}

pub struct ActiveRun {
    pub scene_name: String,
    pub scene_starting_checkpoint: String,
    pub scene_requires_mods: Vec<String>,
    pub scene_macro_hash: String,
    pub started_at: Instant,
    pub target_duration: Duration,
    pub samples: Vec<Snapshot>,
    pub hitches: Vec<Hitch>,
    hitch_detector: metrics::HitchDetector,
}

impl ActiveRun {
    pub fn elapsed(&self) -> Duration {
        self.started_at.elapsed()
    }

    pub fn progress(&self) -> f32 {
        (self.elapsed().as_secs_f32() / self.target_duration.as_secs_f32().max(0.001)).clamp(0.0, 1.0)
    }

    pub fn is_finished(&self) -> bool {
        self.elapsed() >= self.target_duration
    }

    pub fn ingest(&mut self, rows: Vec<Snapshot>) {
        for row in rows {
            if let Some(hitch) = self.hitch_detector.observe(row.t_ms, row.frame_ms) {
                self.hitches.push(hitch);
            }
            self.samples.push(row);
        }
    }
}

pub struct App {
    pub config: AppConfig,
    pub monitor: metrics::Monitor,
    pub input: input_macro::Engine,
    pub hardware: hardware::HardwareInfo,
    pub run_store: RunStore,

    pub active_run: Option<ActiveRun>,
    pub last_finished_run: Option<RunRecord>,

    pub scenes: Vec<(PathBuf, input_macro::Macro)>,
    pub selected_scene: Option<usize>,
    pub recording_name: String,
    /// A just-stopped recording, waiting on the user to confirm a name
    /// and save it (or discard it) before it becomes a selectable scene.
    pub pending_macro: Option<input_macro::Macro>,
    /// Index into `scene_templates::SCENE_TEMPLATES`, if the user picked
    /// one before recording — its name/category/requires are applied to
    /// `pending_macro` as soon as a recording stops, by either path.
    pub selected_template: Option<usize>,
    /// Set when Start was clicked for a scene that declares a starting
    /// checkpoint, so the Dashboard shows a "did you set this up?"
    /// confirmation instead of starting immediately. Cleared on confirm
    /// or cancel, and never set at all for a scene with no checkpoint
    /// text — no extra click for scenes that don't need one.
    pub checkpoint_confirm_pending: bool,
    /// Set by `checkpoint_prepare`/`checkpoint_finish` when the start path
    /// tried to auto-apply the selected scene's captured starting state:
    /// `Some(Ok(()))` on success, `Some(Err(reason))` on failure, `None` when
    /// there was nothing to auto-apply (no `scene_state`, or no plugin
    /// configured).
    pub scene_state_auto_apply_result: Option<Result<(), String>>,
    /// A checkpoint plan the suite auto-advance prepared but hasn't applied:
    /// the telemetry thread applies it with the lock RELEASED (same split as
    /// `request_start_benchmark`), then re-locks via `checkpoint_finish`.
    /// Always `None` outside the suite auto-advance path.
    pub pending_checkpoint_apply: Option<CheckpointApply>,
    /// Monotonic counter of checkpoint epochs. `checkpoint_prepare` bumps it
    /// and carries the new value inside the [`CheckpointApply`] it returns;
    /// `cancel_checkpoint` bumps it too, so an in-flight attempt's carried
    /// epoch stops matching and [`Self::checkpoint_finish`] can drop a result
    /// whose checkpoint the user backed out of (or superseded with a newer
    /// Start) during the unlocked plugin round-trip.
    pub checkpoint_gen: u64,
    /// True while a checkpoint's unlocked plugin round-trip
    /// ([`apply_checkpoint`]) is actively teleporting the player. Both start
    /// paths set this just before the round-trip and [`Self::checkpoint_finish`]
    /// clears it when the round-trip returns. [`crate::commands::confirm_checkpoint`]
    /// refuses while it's set: starting the benchmark now would let the
    /// in-flight teleport land mid-run and corrupt the recording.
    pub checkpoint_apply_in_flight: bool,
    /// Scene indices (into `scenes`) still to run, when "Run full
    /// reference suite" is driving the Dashboard rather than a single
    /// manual Start. Empty when no suite is in progress.
    pub suite_queue: std::collections::VecDeque<usize>,
    /// True for the whole suite, from the first scene through the last
    /// — distinct from `suite_queue` being momentarily empty between
    /// queuing and the first scene actually starting.
    pub suite_active: bool,

    /// Shows a small always-on-top window with live FPS/frame-time/CPU
    /// while a benchmark runs, so you never have to alt-tab back to this
    /// window just to check progress.
    pub hud_enabled: bool,
    /// Mirrors the ViceBenchNatives plugin's own overlay toggle; kept here
    /// too so the Scenes tab's checkbox reflects its last-known state
    /// without needing to ask the plugin.
    pub plugin_overlay_on: bool,

    /// Optional free-text tag for the next saved run (e.g. "v0.4.0
    /// release", "shader-branch #214") — shown in History alongside
    /// the automatic git/exe-hash identity, never instead of it.
    pub build_label: String,
    pub driver_label: String,

    pub history: Vec<RunRecord>,

    pub settings_values: settings_ini::Values,
    pub settings_pending: settings_ini::Values,
    pub settings_path: Option<PathBuf>,

    pub message: Option<(String, MessageKind, Instant)>,
}

impl App {
    pub fn new() -> Self {
        let config = AppConfig::load();
        let hardware = hardware::probe(config.vram_adapter_index);
        let mut monitor = metrics::Monitor::new(
            config.target_exe.clone(),
            config.active_runner().map(|r| r.caption_marker()).unwrap_or(Runner::Vodka.caption_marker()),
        );
        monitor.set_vram_adapter(config.vram_adapter_index);
        monitor.set_presentmon(config.presentmon_exe.clone(), config.presentmon_template.clone());

        let input = input_macro::Engine::new();
        input.set_hotkey(config.recording_hotkey.as_deref());
        input.set_mid_idle_trim_ms((config.mid_recording_idle_trim_s.max(0.0) * 1000.0) as u64);

        let run_store = RunStore::new(config.output_dir_abs());
        let history = run_store.list();
        let scenes = input_macro::Macro::list(&config.scenes_dir_abs());

        let settings_path = config.resolve_settings_ini_path();
        let settings_values = match (config.active_runner(), settings_path.as_deref()) {
            (Some(runner), Some(path)) => settings_ini::load(runner, path).unwrap_or_default(),
            _ => settings_ini::Values::new(),
        };

        Self {
            config,
            monitor,
            input,
            hardware,
            run_store,
            active_run: None,
            last_finished_run: None,
            scenes,
            selected_scene: None,
            recording_name: String::new(),
            pending_macro: None,
            selected_template: None,
            checkpoint_confirm_pending: false,
            scene_state_auto_apply_result: None,
            pending_checkpoint_apply: None,
            checkpoint_gen: 0,
            checkpoint_apply_in_flight: false,
            suite_queue: std::collections::VecDeque::new(),
            suite_active: false,
            hud_enabled: false,
            plugin_overlay_on: false,
            build_label: String::new(),
            driver_label: String::new(),
            history,
            settings_values: settings_values.clone(),
            settings_pending: settings_values,
            settings_path,
            message: None,
        }
    }

    pub fn notify(&mut self, text: impl Into<String>, kind: MessageKind) {
        self.message = Some((text.into(), kind, Instant::now()));
    }

    /// Stamps a just-stopped recording with the currently selected
    /// template's name/category/requires, if one is selected — called
    /// right after both `stop_recording()` paths (manual button and
    /// hotkey) produce a `pending_macro`. Everything it sets stays
    /// editable before the scene is actually saved.
    pub fn apply_selected_template(&mut self) {
        let Some(template) = self.selected_template.and_then(|i| crate::scene_templates::SCENE_TEMPLATES.get(i)) else { return };
        self.recording_name = template.name.to_string();
        if let Some(pending) = &mut self.pending_macro {
            pending.category = template.category.to_string();
            pending.requires_mods = template.requires.iter().map(|s| s.to_string()).collect();
        }
    }

    pub fn refresh_scenes(&mut self) {
        self.scenes = input_macro::Macro::list(&self.config.scenes_dir_abs());
    }

    pub fn refresh_history(&mut self) {
        self.history = self.run_store.list();
    }

    pub fn start_benchmark(&mut self) {
        let Some((_, scene)) = self.selected_scene.and_then(|i| self.scenes.get(i)) else {
            self.notify("Pick a scene first (Scenes tab) — it's the scripted drive the benchmark replays.", MessageKind::Warn);
            return;
        };
        if !self.monitor.is_attached() {
            let layer = self.config.active_runner().map(|r| r.display_name()).unwrap_or("the game");
            self.notify(
                format!("No process named \"{}\" found yet. Launch {} first.", self.config.target_exe, layer),
                MessageKind::Warn,
            );
            return;
        }
        let pid = self.monitor.pid();
        let hwnd = pid.and_then(crate::window_util::find_window_for_pid);
        let target_duration = self.config.benchmark_duration();
        let loop_for = self.config.loop_scene_to_fill_duration.then_some(target_duration);

        self.input.play(scene.clone(), self.config.pre_roll(), loop_for, hwnd);
        self.active_run = Some(ActiveRun {
            scene_name: scene.name.clone(),
            scene_starting_checkpoint: scene.starting_checkpoint.clone(),
            scene_requires_mods: scene.requires_mods.clone(),
            scene_macro_hash: scene.content_hash(),
            started_at: Instant::now(),
            target_duration,
            samples: Vec::new(),
            hitches: Vec::new(),
            hitch_detector: metrics::HitchDetector::new(self.config.hitch_floor_ms, self.config.hitch_multiplier),
        });
        self.notify("Benchmark started.", MessageKind::Info);
    }

    pub fn stop_benchmark(&mut self, save: bool) {
        self.input.stop_playback();
        let Some(run) = self.active_run.take() else { return };
        if !save || run.samples.is_empty() {
            let message = if run.samples.is_empty() && self.monitor.frame_time_column_missing() {
                "Benchmark stopped (not saved) — PresentMon ran, but its output didn't include a frame-time column \
                 this version understands. Check the PresentMon command template in App settings."
                    .to_string()
            } else {
                "Benchmark stopped (not saved — no frame data was captured).".to_string()
            };
            self.notify(message, MessageKind::Warn);
            self.advance_suite_if_active();
            return;
        }

        let stats = Stats::compute(&run.samples, &run.hitches);
        // Only VODKA's launcher writes a `launcher-config.json` to fold
        // into the record; larp-more-better and LARPCity have no equivalent.
        let launcher_config_path = match self.config.active_runner() {
            Some(Runner::Vodka) => self.config.vodka_root.as_ref().map(|r| r.join("launcher-config.json")),
            _ => None,
        };
        let launch_summary =
            launcher_config_path.as_deref().and_then(config_snapshot::read).map(|c| config_snapshot::summarize_launch_options(&c.launch));
        let build: BuildIdentity = build_identity::probe(
            self.config.active_root(),
            self.monitor.exe_path().as_deref(),
            (!self.build_label.trim().is_empty()).then(|| self.build_label.trim().to_string()),
        );

        let record = RunRecord {
            id: run_record::make_run_id(&run.scene_name),
            scene_name: run.scene_name.clone(),
            scene_starting_checkpoint: run.scene_starting_checkpoint.clone(),
            scene_requires_mods: run.scene_requires_mods.clone(),
            scene_macro_hash: run.scene_macro_hash.clone(),
            started_at: chrono::Local::now().to_rfc3339(),
            duration_s: run.elapsed().as_secs_f64(),
            frame_source: self.monitor.frame_source_kind().unwrap_or(metrics::FrameSourceKind::WindowCaption),
            target_exe: self.config.target_exe.clone(),
            build,
            driver_version: (!self.driver_label.trim().is_empty()).then(|| self.driver_label.trim().to_string()),
            hardware: self.hardware.clone(),
            settings_snapshot: self.settings_values.clone(),
            launch_summary,
            stats,
        };

        match self.run_store.save(&record, &run.samples, &run.hitches) {
            Ok(dir) => {
                self.notify(format!("Run saved to {}", dir.display()), MessageKind::Info);
                self.last_finished_run = Some(record);
                self.refresh_history();
            }
            Err(e) => self.notify(format!("Couldn't save the run: {e:#}"), MessageKind::Error),
        }
        self.advance_suite_if_active();
    }

    /// Starts all three `scene_templates::SCENE_TEMPLATES` scenes back to
    /// back, by exact saved name, as one tracked suite — so a full
    /// standardized performance profile is a single click instead of
    /// three manual Start/wait/Start cycles. Does nothing (and says why)
    /// if any of the three hasn't been recorded yet. The
    /// `queue_reference_suite` command gates this at QUEUE time (it refuses
    /// mid-run/mid-preview, since the advance path bypasses the Start gate);
    /// between scenes the suite still advances normally.
    pub fn queue_reference_suite(&mut self) {
        let mut queue = std::collections::VecDeque::new();
        for tpl in crate::scene_templates::SCENE_TEMPLATES {
            match self.scenes.iter().position(|(_, m)| m.name == tpl.name) {
                Some(i) => queue.push_back(i),
                None => {
                    self.notify(
                        format!("Can't start the reference suite — no saved scene named \"{}\" yet.", tpl.name),
                        MessageKind::Warn,
                    );
                    return;
                }
            }
        }
        self.suite_queue = queue;
        self.suite_active = true;
        self.advance_suite_if_active();
    }

    /// Fully aborts an in-progress suite: clears the remaining queue and
    /// discards whatever scene is currently running, rather than saving
    /// a run the person no longer wants. Distinct from the ordinary Stop
    /// button, which ends only the current scene and — mid-suite — lets
    /// the suite continue to the next one.
    pub fn cancel_suite(&mut self) {
        self.suite_queue.clear();
        self.suite_active = false;
        self.checkpoint_confirm_pending = false;
        if self.active_run.is_some() {
            self.stop_benchmark(false);
        }
        self.notify("Reference suite cancelled.", MessageKind::Info);
    }

    /// Advances to the next queued scene, if any — but doesn't start it
    /// blind. If that scene declares a starting checkpoint, this arms the
    /// same confirmation gate a manual Start uses (`checkpoint_confirm_pending`)
    /// instead of replaying its input from wherever the previous scene
    /// left you: between scenes is exactly when you need a moment to
    /// reposition in Kerosene before the next recording plays back.
    fn advance_suite_if_active(&mut self) {
        if !self.suite_active {
            return;
        }
        let Some(i) = self.suite_queue.pop_front() else {
            self.suite_active = false;
            self.notify("Reference suite complete — all three scenes recorded in History.", MessageKind::Info);
            return;
        };
        self.selected_scene = Some(i);
        let needs_checkpoint = self.scenes.get(i).is_some_and(|(_, m)| !m.starting_checkpoint.trim().is_empty());
        if needs_checkpoint {
            // Split path (B-1): arm the gate and stash the plugin I/O as a
            // plan; the telemetry thread applies it with the lock released.
            self.pending_checkpoint_apply = self.checkpoint_prepare();
            return;
        }
        self.start_benchmark();
        self.fail_suite_if_start_failed();
    }

    /// Call right after a Start that might be mid-suite — clears the
    /// queue if it didn't actually produce a run, so a suite doesn't spin
    /// through its remaining scenes pointlessly after e.g. the game
    /// process disappeared partway through.
    pub fn fail_suite_if_start_failed(&mut self) {
        if self.suite_active && self.active_run.is_none() {
            self.suite_queue.clear();
            self.suite_active = false;
        }
    }

    /// Copies any bundled reference scenes (see
    /// `reference-scenes/README.md`) into the user's own scenes folder,
    /// alongside whatever they've already recorded themselves — the two
    /// are meant to coexist, not replace one another.
    pub fn install_reference_pack(&mut self) {
        // Two places a bundled pack could live: next to the running exe
        // (the convention for a packaged release — see
        // `reference_scenes_dir_abs`) or, for anyone running straight
        // from a repo checkout via `cargo run`, `reference-scenes` at
        // the repo root pointed to by the layer's folder in App settings.
        // The exe-relative one wins if both happen to exist.
        let exe_relative = self.config.reference_scenes_dir_abs();
        let repo_relative = self.config.active_root().map(|root| root.join(&self.config.reference_scenes_dir));
        let pack_dir = if exe_relative.is_dir() {
            exe_relative
        } else if let Some(repo_dir) = repo_relative.filter(|d| d.is_dir()) {
            repo_dir
        } else {
            exe_relative
        };
        match crate::scene_templates::install_reference_pack(&pack_dir, &self.config.scenes_dir_abs()) {
            Ok((0, skipped)) if skipped.is_empty() => {
                self.notify(
                    "No reference scenes are bundled with this build yet — see reference-scenes/README.md to add some.",
                    MessageKind::Info,
                );
            }
            Ok((installed, skipped)) => {
                self.scenes = input_macro::Macro::list(&self.config.scenes_dir_abs());
                let msg = if skipped.is_empty() {
                    format!("Installed {installed} reference scene(s).")
                } else {
                    format!("Installed {installed} reference scene(s); kept your own version of: {}.", skipped.join(", "))
                };
                self.notify(msg, MessageKind::Info);
            }
            Err(e) => self.notify(format!("Couldn't install the reference scene pack: {e:#}"), MessageKind::Error),
        }
    }

    /// Toggles the plugin's in-game position readout flag and hands back the
    /// plugin folder so the caller can do the (blocking) round-trip OFF the
    /// state lock — holding the lock across it would freeze telemetry (H1).
    /// Best-effort: a failure there just means the checkbox and the game's
    /// actual state disagree until the next toggle, not a reason to block
    /// anything else.
    pub fn set_plugin_overlay(&mut self, on: bool) -> Option<PathBuf> {
        self.plugin_overlay_on = on;
        self.config.vicehook_plugin_dir.clone()
    }

    /// Arms the "in position?" gate and returns whatever plugin I/O the start
    /// needs, or `None` when there's no captured scene state or no plugin folder
    /// configured (nothing to attempt). Runs under the lock; the caller does the
    /// blocking round-trip via [`apply_checkpoint`] and then
    /// [`Self::checkpoint_finish`], so the lock is free while the game is set up.
    pub fn checkpoint_prepare(&mut self) -> Option<CheckpointApply> {
        self.checkpoint_confirm_pending = true;
        self.scene_state_auto_apply_result = None;
        // Start a fresh checkpoint epoch and carry it inside the apply, so a
        // cancel landing during the unlocked plugin round-trip can invalidate
        // it (see `checkpoint_finish`). Bumping here (not just on cancel) also
        // makes a double-Start keep only the latest attempt's outcome: the
        // superseded attempt carries the OLD epoch, which no longer matches.
        self.checkpoint_gen += 1;
        let state = self.selected_scene.and_then(|i| self.scenes.get(i)).and_then(|(_, m)| m.scene_state.clone())?;
        let vicehook_dir = self.config.vicehook_plugin_dir.clone();
        let vehicle = match (state.vehicle_model_key, self.config.kerosene_addon_dir.clone()) {
            (Some(key), Some(dir)) => Some((dir, key, state.x, state.y, state.z, state.heading)),
            _ => None,
        };
        if vicehook_dir.is_none() && vehicle.is_none() {
            return None;
        }
        Some(CheckpointApply {
            epoch: self.checkpoint_gen,
            vicehook_dir,
            scene_state: state,
            vehicle,
        })
    }

    /// Records the outcome of the checkpoint plugin I/O. Only reached when
    /// [`Self::checkpoint_prepare`] returned `Some`, i.e. something was
    /// attempted. `epoch` is the one [`CheckpointApply`] carried through the
    /// unlocked round-trip: a Cancel (or a newer Start) landing in between has
    /// bumped [`Self::checkpoint_gen`] past it, so the result is stale — the
    /// user backed out or superseded this attempt, and nothing is recorded.
    pub fn checkpoint_finish(&mut self, epoch: u64, result: Result<(), String>) {
        // The unlocked round-trip is over either way, so clear the in-flight
        // marker first — `confirm_checkpoint` may proceed again even when this
        // result turns out to be stale and is dropped below.
        self.checkpoint_apply_in_flight = false;
        if epoch != self.checkpoint_gen {
            return;
        }
        self.scene_state_auto_apply_result = Some(result);
    }

    /// Polls the monitor once and feeds whatever it produced into the
    /// active run (auto-stopping it when the target duration is reached).
    /// Returns the rows this poll produced, so the telemetry thread can
    /// stream them to the frontend even while no run is active.
    pub fn poll_monitor(&mut self) -> Vec<Snapshot> {
        let rows = self.monitor.poll();
        // A PresentMon child that died mid-run stops producing rows but the
        // session stays attached (it's only replaced when the game process
        // detaches), so the run would silently end with no frame data.
        // Surface it once, while it's still actionable.
        if self.monitor.take_presentmon_child_exited() {
            self.notify(
                "PresentMon exited unexpectedly — high-resolution frame timing has stopped \
                 until the game is re-attached (restart the game to resume it).",
                MessageKind::Warn,
            );
        }
        if let Some(run) = &mut self.active_run {
            run.ingest(rows.clone());
            if run.is_finished() {
                self.stop_benchmark(true);
            }
        }
        rows
    }

    /// Picks up a recording the global hotkey (rather than the Scenes
    /// tab's own button) just started or stopped, since that can happen
    /// at any moment while the window isn't even focused.
    pub fn poll_hotkey(&mut self) {
        if self.input.take_hotkey_started() {
            self.notify("Recording started (hotkey).", MessageKind::Info);
        }
        if let Some(macro_) = self.input.take_hotkey_stop() {
            if macro_.events.is_empty() {
                self.notify("Recording stopped (hotkey) — no input was captured.", MessageKind::Warn);
            } else {
                self.pending_macro = Some(macro_);
                self.apply_selected_template();
                self.notify("Recording stopped (hotkey) — name and save it on the Scenes tab.", MessageKind::Info);
            }
        }
    }

    // ── Onboarding ──────────────────────────────────────────────────────
    // The thin, three-step "getting started" strip: point at the layer,
    // get a scene, run a benchmark. The frontend renders it as a banner;
    // navigation is frontend-owned, so steps carry tab-id strings rather
    // than a Rust enum.

    /// The three steps, each with its done-flag and the tab id a click
    /// should jump to.
    pub fn onboarding_steps(&self) -> Vec<OnboardingStep> {
        let layer = self.config.active_runner().map(|r| r.display_name()).unwrap_or("the game");
        vec![
            OnboardingStep {
                label: format!("Point ViceBench at your {layer} folder"),
                done: self.config.active_root().is_some(),
                tab: "app",
            },
            OnboardingStep {
                label: "Record or install a scene".to_string(),
                done: !self.scenes.is_empty(),
                tab: "scenes",
            },
            OnboardingStep {
                label: "Run a benchmark".to_string(),
                done: !self.history.is_empty(),
                tab: "dashboard",
            },
        ]
    }

    /// Whether the banner has anything to show — the frontend checks this
    /// first so it never renders an empty strip once setup is done.
    pub fn onboarding_visible(&self) -> bool {
        !self.config.onboarding_dismissed
    }

    /// The tab the banner's "Next step" should jump to: the first
    /// unfinished step, if any.
    pub fn onboarding_next_tab(&self) -> Option<&'static str> {
        self.onboarding_steps().iter().find(|s| !s.done).map(|s| s.tab)
    }

    /// Locks in a permanent dismissal the moment all three steps are done,
    /// so the banner never flickers back on later (e.g. if history were
    /// ever cleared). Called by the telemetry thread each tick.
    pub fn onboarding_tick(&mut self) {
        if !self.config.onboarding_dismissed && self.onboarding_steps().iter().all(|s| s.done) {
            self.config.onboarding_dismissed = true;
            self.config.save();
        }
    }

    /// The banner's ✕: hide it for good.
    pub fn dismiss_onboarding(&mut self) {
        self.config.onboarding_dismissed = true;
        self.config.save();
    }
}

/// Everything a checkpointed start needs to replay its captured scene state into
/// the game, extracted from [`App`] so the blocking plugin round-trip can run
/// WITHOUT the global state lock (H1). Only built when there's something to
/// attempt — a plugin folder is configured and the scene has a captured state.
pub struct CheckpointApply {
    /// The [`App::checkpoint_gen`] value this attempt was prepared under, so
    /// [`App::checkpoint_finish`] can tell whether the attempt is still the
    /// current one after the unlocked round-trip — a Cancel or a newer Start
    /// bumps the counter past this value, invalidating the attempt.
    pub epoch: u64,
    pub vicehook_dir: Option<PathBuf>,
    pub scene_state: crate::input_macro::SceneState,
    /// Kerosene respawn of the scene's captured vehicle, if it has one and the
    /// addon folder is configured: (addon_dir, model_key, x, y, z, heading).
    pub vehicle: Option<(PathBuf, u64, f32, f32, f32, f32)>,
}

/// Replays a checkpointed scene's captured starting state into the game:
/// position/weather/wanted level/weapon/god mode via the bare ViceBenchNatives
/// plugin, then — if the scene also captured a vehicle — respawns that exact
/// vehicle via the Kerosene addon. Stops at the first failure, same as
/// [`crate::vicehook_plugin::apply_scene_state`]. This is the blocking file-poll
/// half of a checkpointed start; callers run it with the App lock RELEASED so a
/// slow/absent plugin can't freeze telemetry and the rest of the command surface.
pub fn apply_checkpoint(apply: &CheckpointApply) -> Result<(), String> {
    let mut result: Result<(), String> = Ok(());
    if let Some(dir) = &apply.vicehook_dir {
        result = crate::vicehook_plugin::apply_scene_state(dir, &apply.scene_state).map_err(|e| format!("{e:#}"));
    }
    if result.is_ok() {
        if let Some((addon_dir, key, x, y, z, heading)) = &apply.vehicle {
            result =
                crate::kerosene_addon_plugin::spawn_vehicle(addon_dir, *key, *x, *y, *z, *heading).map_err(|e| format!("{e:#}"));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_clamps_negative_and_non_finite_durations() {
        let mut config = AppConfig::default();
        config.benchmark_duration_s = -5.0;
        config.pre_roll_s = f64::NAN;
        config.sanitize();
        assert!(config.benchmark_duration_s >= 1.0);
        assert!(config.pre_roll_s >= 0.0);
        assert!(config.benchmark_duration_s.is_finite());
        assert!(config.pre_roll_s.is_finite());
    }

    #[test]
    fn sanitize_rejects_infinity() {
        let mut config = AppConfig::default();
        config.benchmark_duration_s = f64::INFINITY;
        config.pre_roll_s = f64::NEG_INFINITY;
        config.sanitize();
        assert!(config.benchmark_duration_s.is_finite());
        assert!(config.pre_roll_s.is_finite());
    }

    #[test]
    fn sanitize_leaves_valid_values_untouched() {
        let mut config = AppConfig::default();
        config.benchmark_duration_s = 120.0;
        config.pre_roll_s = 3.0;
        config.sanitize();
        assert_eq!(config.benchmark_duration_s, 120.0);
        assert_eq!(config.pre_roll_s, 3.0);
    }

    /// The C1 regression: a stray config value used to reach
    /// `Duration::from_secs_f64`, which panics on negative/NaN/overflow — and
    /// the panic poisoned the global lock, killing the telemetry thread. These
    /// getters must survive any input a hand-edited config or the frontend
    /// could throw at them.
    #[test]
    fn duration_getters_never_panic_on_bad_config() {
        let mut config = AppConfig::default();
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, 1e30] {
            config.benchmark_duration_s = bad;
            config.pre_roll_s = bad;
            let _ = config.benchmark_duration();
            let _ = config.pre_roll();
        }
    }

    /// A minimal `App` for exercising the checkpoint epoch counter without
    /// `App::new`'s startup side effects (config load, hardware probe). The
    /// input engine still spawns its listener thread — the only way to get an
    /// `Engine` — which is harmless in a test binary: it never records (the
    /// recording flag stays false) and dies with the process.
    fn epoch_app() -> App {
        App {
            config: AppConfig::default(),
            monitor: crate::metrics::Monitor::new("vicebench-test.exe", "test"),
            input: crate::input_macro::Engine::new(),
            hardware: crate::hardware::HardwareInfo {
                cpu_name: String::new(),
                logical_cores: 0,
                physical_cores: 0,
                ram_total_mb: 0.0,
                os: String::new(),
                gpu_name: String::new(),
                gpu_vram_total_mb: 0.0,
                tool_version: String::new(),
            },
            run_store: crate::run_record::RunStore::new(std::path::PathBuf::new()),
            active_run: None,
            last_finished_run: None,
            scenes: Vec::new(),
            selected_scene: None,
            recording_name: String::new(),
            pending_macro: None,
            selected_template: None,
            checkpoint_confirm_pending: false,
            scene_state_auto_apply_result: None,
            pending_checkpoint_apply: None,
            checkpoint_gen: 0,
            checkpoint_apply_in_flight: false,
            suite_queue: std::collections::VecDeque::new(),
            suite_active: false,
            hud_enabled: false,
            plugin_overlay_on: false,
            build_label: String::new(),
            driver_label: String::new(),
            history: Vec::new(),
            settings_values: crate::settings_ini::Values::new(),
            settings_pending: crate::settings_ini::Values::new(),
            settings_path: None,
            message: None,
        }
    }

    /// `epoch_app` with a selected scene carrying a captured starting state
    /// and a plugin folder configured — the minimum for `checkpoint_prepare`
    /// to have something to attempt.
    fn checkpointed_epoch_app() -> App {
        let mut app = epoch_app();
        app.config.vicehook_plugin_dir = Some(std::path::PathBuf::from("vicehook"));
        let mut scene = crate::input_macro::Macro::default();
        scene.scene_state = Some(crate::input_macro::SceneState::default());
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
        app.selected_scene = Some(0);
        app
    }

    /// The happy path: with the epoch current, the outcome of the unlocked
    /// plugin round-trip is recorded for the confirm row.
    #[test]
    fn checkpoint_finish_records_the_result_while_the_epoch_is_current() {
        let mut app = checkpointed_epoch_app();
        let apply = app.checkpoint_prepare().unwrap();
        assert!(app.checkpoint_confirm_pending);
        app.checkpoint_finish(apply.epoch, Ok(()));
        assert!(matches!(app.scene_state_auto_apply_result, Some(Ok(()))));
    }

    /// The stale-result close: `cancel_checkpoint` bumps the epoch while the
    /// round-trip is in flight, so the attempt landing afterwards carries an
    /// epoch that no longer matches and its result is dropped — nothing is
    /// recorded for a checkpoint the user backed out of.
    #[test]
    fn checkpoint_finish_drops_a_result_whose_epoch_a_cancel_moved_past() {
        let mut app = checkpointed_epoch_app();
        let apply = app.checkpoint_prepare().unwrap();
        // Exactly what `cancel_checkpoint` does to the epoch (its other jobs —
        // dropping the pending plan, clearing the gate — don't touch the counter).
        app.checkpoint_gen += 1;
        app.checkpoint_finish(apply.epoch, Ok(()));
        assert!(app.scene_state_auto_apply_result.is_none());
    }

    /// A double Start (the gate only refuses active runs/replays, and a
    /// checkpointed start is neither until confirmed): each prepare carries
    /// its own epoch, so even when the two unlocked round-trips complete OUT
    /// OF ORDER the superseded attempt's result is dropped — the recorded
    /// outcome is the latest attempt's, never the stale one's.
    #[test]
    fn a_double_start_re_stamps_so_only_the_latest_epoch_can_record() {
        let mut app = checkpointed_epoch_app();
        let apply1 = app.checkpoint_prepare().unwrap();
        let apply2 = app.checkpoint_prepare().unwrap();
        assert_eq!(app.checkpoint_gen, apply2.epoch);
        assert_ne!(apply1.epoch, apply2.epoch);
        // Out-of-order completion: the LATEST attempt lands first...
        app.checkpoint_finish(apply2.epoch, Ok(()));
        assert!(matches!(app.scene_state_auto_apply_result, Some(Ok(()))));
        // ...then the SUPERSEDED one lands second — its stale result is dropped.
        app.checkpoint_finish(apply1.epoch, Err("stale".into()));
        assert!(matches!(app.scene_state_auto_apply_result, Some(Ok(()))));
    }

    /// The in-flight marker is cleared by `checkpoint_finish` even when the
    /// result is stale and dropped: the unlocked round-trip is over, so the
    /// Confirm gate may proceed again rather than staying wedged shut.
    #[test]
    fn checkpoint_finish_clears_the_in_flight_marker_even_on_a_stale_epoch() {
        let mut app = checkpointed_epoch_app();
        let apply = app.checkpoint_prepare().unwrap();
        app.checkpoint_apply_in_flight = true;
        // A cancel moved the epoch past this attempt, so its result is stale.
        app.checkpoint_gen += 1;
        app.checkpoint_finish(apply.epoch, Ok(()));
        assert!(!app.checkpoint_apply_in_flight);
        assert!(app.scene_state_auto_apply_result.is_none());
    }
}
