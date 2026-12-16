//! Application state: persisted settings, the live monitor/input engine,
//! and everything each tab needs. The `eframe::App::update` loop is kept
//! to wiring — polling the monitor, advancing an active run, and
//! dispatching to `ui::*` for drawing.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{
    build_identity::{self, BuildIdentity},
    config_snapshot, hardware, input_macro, metrics,
    metrics::{Hitch, Snapshot},
    run_record::{self, RunRecord, RunStore, Stats},
    settings_ini,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Dashboard,
    Scenes,
    History,
    GameSettings,
    AppSettings,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MessageKind {
    Info,
    Warn,
    Error,
}

/// Everything persisted between launches, stored as plain JSON next to
/// the executable (`vicebench-config.json`) — portable, like VODKA
/// itself, with nothing written to the registry or `%APPDATA%`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// VODKA's install folder (where `vodka.exe` / `vodka-launcher.exe`
    /// and `launcher-config.json` live). Used only to auto-fill the
    /// settings below; everything remains editable independently.
    /// Auto-detected on every launch while this is `None` (see
    /// `AppConfig::autodetect_vodka_root`) — picking it by hand always
    /// wins and stops the guessing; clearing it again just means it'll
    /// be re-guessed next launch rather than staying unset.
    pub vodka_root: Option<PathBuf>,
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
    /// (point at VODKA → get a scene → run a benchmark), or once all
    /// three are satisfied on their own. Never re-shown after that, even
    /// if e.g. history is later cleared.
    pub onboarding_dismissed: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            vodka_root: None,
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
        if config.vodka_root.is_none() {
            config.vodka_root = Self::autodetect_vodka_root();
        }
        config
    }

    /// Looks in a handful of places VODKA is commonly dropped or installed
    /// before asking the person to browse for it — the only thing this
    /// needs is `vodka.exe` or `vodka-launcher.exe` existing in the folder.
    /// Only ever called when `vodka_root` is still unset, so a deliberate
    /// "none of the above" from the person always wins.
    fn autodetect_vodka_root() -> Option<PathBuf> {
        let markers = ["vodka.exe", "vodka-launcher.exe"];
        let has_marker = |dir: &std::path::Path| markers.iter().any(|m| dir.join(m).is_file());

        let mut candidates: Vec<PathBuf> = Vec::new();
        // vicebench is very often dropped straight into (or just beside)
        // the VODKA folder itself.
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.to_path_buf());
                if let Some(parent) = dir.parent() {
                    candidates.push(parent.to_path_buf());
                }
            }
        }
        // A few conventional install spots.
        for drive in ["C:", "D:", "E:"] {
            for name in ["VODKA", "Games\\VODKA", "Program Files\\VODKA"] {
                candidates.push(PathBuf::from(format!("{drive}\\{name}")));
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            candidates.push(PathBuf::from(profile).join("Desktop").join("VODKA"));
        }

        candidates.into_iter().find(|c| has_marker(c))
    }

    pub fn save(&self) {
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::config_path(), text);
        }
    }

    /// Resolves `settings.ini`'s path: the explicit override if set,
    /// otherwise derived from `<vodka_root>/launcher-config.json`'s own
    /// `dataDir`.
    pub fn resolve_settings_ini_path(&self) -> Option<PathBuf> {
        if let Some(p) = &self.settings_ini_override {
            return Some(p.clone());
        }
        let root = self.vodka_root.as_ref()?;
        let launcher_config = root.join("launcher-config.json");
        let data_dir = config_snapshot::read(&launcher_config)?.data_dir?;
        Some(config_snapshot::settings_ini_path(&data_dir))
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
    pub tab: Tab,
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
    /// Set by `arm_checkpoint_confirm` when it tried to auto-apply the
    /// selected scene's captured starting state: `Some(Ok(()))` on
    /// success, `Some(Err(reason))` on failure, `None` when there was
    /// nothing to auto-apply (no `scene_state`, or no plugin configured).
    pub scene_state_auto_apply_result: Option<Result<(), String>>,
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
    pub history_detail: Option<String>,
    /// Shows a frame-time distribution (histogram) instead of the
    /// time-series line in the detail panel below — a shape that's often
    /// clearer than the raw trace for "how janky is this", without losing
    /// the trace (one click switches back).
    pub history_show_histogram: bool,
    /// Run ids checked for the Compare view below the list.
    pub history_selected_ids: std::collections::HashSet<String>,
    /// Which selected run Compare measures every delta against.
    pub history_baseline_id: Option<String>,
    pub history_samples_cache: HashMap<String, Vec<Snapshot>>,
    pub history_hitches_cache: HashMap<String, Vec<Hitch>>,

    pub settings_values: settings_ini::Values,
    pub settings_pending: settings_ini::Values,
    pub settings_path: Option<PathBuf>,
    pub settings_expanded: HashMap<&'static str, bool>,
    pub settings_filter: String,

    pub message: Option<(String, MessageKind, Instant)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::ui::theme::install_fonts(&cc.egui_ctx);
        crate::ui::theme::install_visuals(&cc.egui_ctx);

        let config = AppConfig::load();
        let hardware = hardware::probe(config.vram_adapter_index);
        let mut monitor = metrics::Monitor::new(config.target_exe.clone());
        monitor.set_vram_adapter(config.vram_adapter_index);
        monitor.set_presentmon(config.presentmon_exe.clone(), config.presentmon_template.clone());

        let input = input_macro::Engine::new();
        input.set_hotkey(config.recording_hotkey.as_deref());
        input.set_mid_idle_trim_ms((config.mid_recording_idle_trim_s.max(0.0) * 1000.0) as u64);

        let run_store = RunStore::new(config.output_dir_abs());
        let history = run_store.list();
        let scenes = input_macro::Macro::list(&config.scenes_dir_abs());

        let settings_path = config.resolve_settings_ini_path();
        let settings_values = settings_path.as_deref().and_then(|p| settings_ini::load(p).ok()).unwrap_or_default();

        let mut settings_expanded = HashMap::new();
        settings_expanded.insert("Picture", true);
        settings_expanded.insert("HDR tuning", false);
        settings_expanded.insert("Experimental", false);

        Self {
            config,
            monitor,
            input,
            tab: Tab::Dashboard,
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
            suite_queue: std::collections::VecDeque::new(),
            suite_active: false,
            hud_enabled: false,
            plugin_overlay_on: false,
            build_label: String::new(),
            driver_label: String::new(),
            history,
            history_detail: None,
            history_show_histogram: false,
            history_selected_ids: std::collections::HashSet::new(),
            history_baseline_id: None,
            history_samples_cache: HashMap::new(),
            history_hitches_cache: HashMap::new(),
            settings_values: settings_values.clone(),
            settings_pending: settings_values,
            settings_path,
            settings_expanded,
            settings_filter: String::new(),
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
            self.notify(
                format!("No process named \"{}\" found yet. Launch VODKA first.", self.config.target_exe),
                MessageKind::Warn,
            );
            return;
        }
        let pid = self.monitor.pid();
        let hwnd = pid.and_then(crate::window_util::find_window_for_pid);
        let target_duration = Duration::from_secs_f64(self.config.benchmark_duration_s);
        let loop_for = self.config.loop_scene_to_fill_duration.then_some(target_duration);

        self.input.play(scene.clone(), Duration::from_secs_f64(self.config.pre_roll_s), loop_for, hwnd);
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
        let launcher_config_path = self.config.vodka_root.as_ref().map(|r| r.join("launcher-config.json"));
        let launch_summary =
            launcher_config_path.as_deref().and_then(config_snapshot::read).map(|c| config_snapshot::summarize_launch_options(&c.launch));
        let build: BuildIdentity = build_identity::probe(
            self.config.vodka_root.as_deref(),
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
    /// if any of the three hasn't been recorded yet.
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
            self.arm_checkpoint_confirm();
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

    /// Re-queues a past run's scene, duration, build tag and driver label
    /// so a repeat sample — needed to build Compare's noise-band spread,
    /// or just to double-check a result — is one click instead of
    /// re-entering everything by hand. Switches to the Dashboard tab but
    /// never starts the benchmark itself: Start still goes through the
    /// same checkpoint confirmation as any other run.
    /// Copies any bundled reference scenes (see
    /// `reference-scenes/README.md`) into the user's own scenes folder,
    /// alongside whatever they've already recorded themselves — the two
    /// are meant to coexist, not replace one another.
    pub fn install_reference_pack(&mut self) {
        // Two places a bundled pack could live: next to the running exe
        // (the convention for a packaged release — see
        // `reference_scenes_dir_abs`) or, for anyone running straight
        // from a repo checkout via `cargo run`, `reference-scenes` at
        // the repo root pointed to by `vodka_root` in App settings. The
        // exe-relative one wins if both happen to exist.
        let exe_relative = self.config.reference_scenes_dir_abs();
        let repo_relative = self.config.vodka_root.as_deref().map(|root| root.join(&self.config.reference_scenes_dir));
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

    /// Toggles the plugin's in-game position readout. Best-effort: a
    /// failure here (plugin not running) just means the checkbox and the
    /// game's actual state disagree until the next toggle, not a reason to
    /// block anything else.
    pub fn set_plugin_overlay(&mut self, on: bool) {
        self.plugin_overlay_on = on;
        if let Some(dir) = self.config.vicehook_plugin_dir.clone() {
            if let Err(e) = crate::vicehook_plugin::set_overlay(&dir, on) {
                self.notify(format!("Couldn't reach ViceBenchNatives: {e:#}"), MessageKind::Error);
            }
        }
    }

    /// Arms the "in position?" confirmation gate for the currently
    /// selected scene, auto-applying its captured starting state first if
    /// it has one and a plugin folder is configured. The human still gets
    /// the final "Yes, start" click either way (`checkpoint_confirm_row`)
    /// -- this just means they're usually already in position by the time
    /// they see it, instead of setting it up by hand first.
    /// Applies a scene's captured starting state, if it has one: position/
    /// weather/wanted level/weapon/god mode via the bare `vicehook-plugin`,
    /// then -- if the scene also captured a vehicle and the Kerosene addon
    /// folder is configured -- respawning that exact vehicle at the same
    /// spot. Stops at the first failure, same as `apply_scene_state`
    /// itself; `scene_state_auto_apply_result` stays `None` (nothing shown)
    /// only when nothing here was even attempted, e.g. neither plugin
    /// folder is configured.
    pub fn arm_checkpoint_confirm(&mut self) {
        self.checkpoint_confirm_pending = true;
        self.scene_state_auto_apply_result = None;
        let Some(state) = self.selected_scene.and_then(|i| self.scenes.get(i)).and_then(|(_, m)| m.scene_state.clone()) else {
            return;
        };

        let mut attempted = false;
        let mut result: Result<(), String> = Ok(());

        if let Some(dir) = self.config.vicehook_plugin_dir.clone() {
            attempted = true;
            result = crate::vicehook_plugin::apply_scene_state(&dir, &state).map_err(|e| format!("{e:#}"));
        }

        if result.is_ok() {
            if let Some(key) = state.vehicle_model_key {
                if let Some(addon_dir) = self.config.kerosene_addon_dir.clone() {
                    attempted = true;
                    result = crate::kerosene_addon_plugin::spawn_vehicle(&addon_dir, key, state.x, state.y, state.z, state.heading)
                        .map_err(|e| format!("{e:#}"));
                }
            }
        }

        if attempted {
            self.scene_state_auto_apply_result = Some(result);
        }
    }

    pub fn repeat_run(&mut self, record: &RunRecord) {
        match self.scenes.iter().position(|(_, m)| m.name == record.scene_name) {
            Some(i) => self.selected_scene = Some(i),
            None => {
                self.notify(format!("Can't repeat this run — no saved scene named \"{}\" anymore.", record.scene_name), MessageKind::Warn);
                return;
            }
        }
        self.config.benchmark_duration_s = record.stats.duration_s.max(1.0);
        self.build_label = record.build.label.clone().unwrap_or_default();
        self.driver_label = record.driver_version.clone().unwrap_or_default();
        self.tab = Tab::Dashboard;
        self.notify("Scene, duration, build tag and driver set from that run — confirm the checkpoint and hit Start.", MessageKind::Info);
    }

    /// Shows (or updates) the live HUD viewport, when enabled — a second,
    /// small, always-on-top OS window with the numbers that matter
    /// mid-run, so the game never has to lose focus to check them. Called
    /// every frame from `update`; does nothing when `hud_enabled` is off.
    fn show_hud(&mut self, ctx: &egui::Context) {
        if !self.hud_enabled {
            return;
        }
        let snapshot = crate::ui::hud::HudSnapshot::capture(self);
        let close_requested = std::rc::Rc::new(std::cell::Cell::new(false));
        let close_requested_cb = close_requested.clone();
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("vice_bench_hud"),
            egui::ViewportBuilder::default().with_title("ViceBench — live").with_inner_size([220.0, 210.0]).with_always_on_top().with_resizable(false),
            move |ctx, _class| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    crate::ui::hud::draw(ui, &snapshot);
                });
                if ctx.input(|i| i.viewport().close_requested()) {
                    close_requested_cb.set(true);
                }
            },
        );
        if close_requested.get() {
            self.hud_enabled = false;
        }
    }

    fn poll_monitor(&mut self) {
        let rows = self.monitor.poll();
        if let Some(run) = &mut self.active_run {
            run.ingest(rows);
            if run.is_finished() {
                self.stop_benchmark(true);
            }
        }
    }

    /// Picks up a recording the global hotkey (rather than the Scenes
    /// tab's own button) just started or stopped, since that can happen
    /// at any moment while this window isn't even focused.
    fn poll_hotkey(&mut self) {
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
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_monitor();
        self.poll_hotkey();
        self.show_hud(ctx);

        // Keep sampling even with no user input: ~20 Hz while idle is
        // enough for a live dashboard without burning a full core.
        ctx.request_repaint_after(Duration::from_millis(50));

        egui::TopBottomPanel::top("tabs").show(ctx, |ui| {
            crate::ui::tab_bar(ui, self);
        });

        if let Some((text, kind, at)) = self.message.clone() {
            if at.elapsed() < Duration::from_secs(6) {
                egui::TopBottomPanel::top("toast").show(ctx, |ui| {
                    crate::ui::toast(ui, &text, kind);
                });
            } else {
                self.message = None;
            }
        }

        crate::ui::onboarding_tick(self);
        if crate::ui::onboarding_visible(self) {
            egui::TopBottomPanel::top("onboarding").show(ctx, |ui| {
                crate::ui::onboarding_banner(ui, self);
            });
        }

        egui::CentralPanel::default().show(ctx, |ui| match self.tab {
            Tab::Dashboard => crate::ui::dashboard::show(ui, self),
            Tab::Scenes => crate::ui::scenes::show(ui, self),
            Tab::History => crate::ui::history::show(ui, self),
            Tab::GameSettings => crate::ui::game_settings::show(ui, self),
            Tab::AppSettings => crate::ui::app_settings::show(ui, self),
        });
    }

    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.config.save();
    }
}
