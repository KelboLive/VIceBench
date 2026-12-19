//! Application state: persisted settings, the live monitor/input engine,
//! and everything each tab needs. This module owns the state machine only —
//! polling the monitor, advancing an active run, and the onboarding
//! checklist. Drawing and navigation live in the Tauri frontend; the
//! telemetry thread and the command surface drive the methods below.

use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use serde::Serialize;

use crate::{
    ab_test::{self, AbAxis, AbTest, AbTestStore, ActiveAb},
    app_config::AppConfig,
    build_identity::{self, BuildIdentity},
    checkpoint::CheckpointApply,
    config_snapshot, hardware, input_macro, metrics,
    metrics::{Hitch, Snapshot},
    run_record::{self, EffectiveSettings, RunRecord, RunStore, Stats},
    runner::Runner,
    settings_ini,
};

mod checkpoint;
mod onboarding;
mod suite;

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

pub struct ActiveRun {
    pub scene_name: String,
    pub scene_starting_checkpoint: String,
    pub scene_requires_mods: Vec<String>,
    pub scene_macro_hash: String,
    /// The layer this run was started under, captured here (not at finish)
    /// so the record can't be mis-attributed if the pick changes mid-run.
    pub runner: Option<crate::runner::Runner>,
    /// The full settings picture in effect at START (see
    /// [`EffectiveSettings`]), captured here so a mid-run settings save can't
    /// misattribute. `None` when no runner was in effect.
    pub effective_settings: Option<EffectiveSettings>,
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
        (self.elapsed().as_secs_f32() / self.target_duration.as_secs_f32().max(0.001))
            .clamp(0.0, 1.0)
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

/// The heavy, unlocked half of finishing a run: everything [`App::stop_benchmark`]
/// captured under the lock (the record skeleton, the samples/hitches, and the
/// inputs the build probe and launch summary need). [`Self::save`] runs the
/// blocking work — the git/exe-hash probe, the config reads, and the file
/// writes — OFF the global state lock, so telemetry and every command keep
/// flowing while a ~100 MB executable is hashed or a slow repo is queried. The
/// caller then re-locks and calls [`App::publish_run_save`] to publish the
/// outcome. This mirrors the checkpoint three-phase lock pattern.
pub struct PendingRunSave {
    record: RunRecord,
    samples: Vec<Snapshot>,
    hitches: Vec<Hitch>,
    /// VODKA's `launcher-config.json`, when the active layer is VODKA — the
    /// primary launch-summary source. `None` for the other layers.
    launcher_config_path: Option<PathBuf>,
    /// The active layer + its install root, snapshotted so the settings.ini
    /// fallback (which does real file I/O inside `resolve_settings_ini`) can
    /// run unlocked.
    launcher_runner: Option<Runner>,
    launcher_root: Option<PathBuf>,
    probe_exe: Option<PathBuf>,
    build_label: Option<String>,
    store: RunStore,
}

impl PendingRunSave {
    /// Phase 2 of the run save: the blocking probe + config reads + file
    /// writes. MUST be called with the global state lock RELEASED — that is the
    /// whole point of the split. Returns the completed record (build identity
    /// and launch summary filled in) and the save outcome, so the caller can
    /// re-lock and hand both to [`App::publish_run_save`].
    pub fn save(mut self) -> (RunRecord, Result<PathBuf, String>) {
        let launch_summary = self
            .launcher_config_path
            .as_deref()
            .and_then(config_snapshot::read)
            .and_then(|c| config_snapshot::summarize_launch_options(&c.launch))
            .or_else(|| {
                self.launcher_runner
                    .and_then(|r| {
                        self.launcher_root
                            .as_ref()
                            .and_then(|root| r.resolve_settings_ini(root))
                    })
                    .and_then(|p| config_snapshot::summarize_settings_ini(&p))
            });
        self.record.launch_summary = launch_summary;
        self.record.build = build_identity::probe(
            self.launcher_root.as_deref(),
            self.probe_exe.as_deref(),
            self.build_label.clone(),
        );
        let result = self
            .store
            .save(&self.record, &self.samples, &self.hitches)
            .map_err(|e| format!("{e:#}"));
        (self.record, result)
    }
}

pub struct App {
    pub config: AppConfig,
    pub monitor: metrics::Monitor,
    pub input: input_macro::Engine,
    pub hardware: hardware::HardwareInfo,
    pub run_store: RunStore,
    /// Persisted A/B sessions (see [`crate::ab_test`]), kept in an
    /// `ab-tests` folder inside the output dir — runs stay untouched by it.
    pub ab_store: AbTestStore,

    pub active_run: Option<ActiveRun>,
    pub last_finished_run: Option<RunRecord>,
    /// The A/B session + arm runs started from now on are tagged with, so
    /// repetitions of the same arm accumulate without re-picking. Stamped
    /// onto the run record at stop; persists across runs until cleared or
    /// its session is deleted. `None` for ordinary benchmarking.
    pub active_ab: Option<ActiveAb>,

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
    /// ([`crate::checkpoint::apply_checkpoint`]) is actively teleporting the player. Both start
    /// paths set this just before the round-trip and [`Self::checkpoint_finish`]
    /// clears it when the round-trip returns. [`crate::commands::confirm_checkpoint`]
    /// refuses while it's set: starting the benchmark now would let the
    /// in-flight teleport land mid-run and corrupt the recording.
    pub checkpoint_apply_in_flight: bool,
    /// Epoch of the attempt that owns `checkpoint_apply_in_flight`, when set
    /// through [`Self::mark_checkpoint_apply_in_flight`]. `checkpoint_finish`
    /// clears the flag only for this epoch, so an older superseded apply
    /// finishing while a newer one is still running can't make Confirm think
    /// the teleport has landed.
    pub checkpoint_apply_epoch: Option<u64>,
    /// When a verified checkpoint's auto-apply succeeded, the instant its
    /// settle window expires. `checkpoint_finish` sets this instead of leaving
    /// the manual gate for the person to confirm; the telemetry thread checks
    /// [`Self::checkpoint_settle_due`] each tick and starts the measured run on
    /// its own once it's past. `None` means no settle is pending (manual gate,
    /// or nothing armed). The window itself isn't scored — no `active_run`
    /// exists yet — so teleport streaming can't skew the results.
    pub checkpoint_settle_until: Option<Instant>,
    /// Scene names still to run, when "Run full reference suite" is driving
    /// the Dashboard rather than a single manual Start. Names (not indices)
    /// because `refresh_scenes` re-sorts by `created_at`, which would shift
    /// indices and run the wrong scenes. Empty when no suite is in progress.
    pub suite_queue: std::collections::VecDeque<String>,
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
    /// True while a companion-plugin install is downloading + writing its
    /// `.asi` files and filling in the config (the work runs OFF the lock, so
    /// the flag — not the lock — is what marks the window). Benchmark starts
    /// refuse while this is set, so a run can't begin (or a config fill-in
    /// land) mid-install; cleared on every install exit path.
    pub plugin_install_in_flight: bool,

    /// Optional free-text tag for the next saved run (e.g. "v0.4.0
    /// release", "shader-branch #214") — shown in History alongside
    /// the automatic git/exe-hash identity, never instead of it.
    pub build_label: String,
    pub driver_label: String,

    /// Shared behind an `Arc` so `commands::snapshot`'s `history.clone()`
    /// (run unconditionally on *every* command dispatch, not just
    /// history-related ones) is a refcount bump instead of a deep copy of
    /// every saved run's metadata — which only grows as more runs pile up.
    /// Only [`Self::refresh_history`] ever replaces the pointee.
    pub history: Arc<Vec<RunRecord>>,

    /// Cached copy of every persisted A/B session, newest first — mirrors
    /// `history`/`scenes`: read from disk once at startup and refreshed
    /// explicitly by [`Self::refresh_ab_tests`] after a save or delete,
    /// instead of `commands::snapshot` re-reading the whole `ab-tests`
    /// folder (every session's `ab.json`) on *every* command dispatch, the
    /// same unbounded-rescan-on-every-snapshot shape `delete_run`'s history
    /// rescan had before it was fixed — except this one hit ~2/3 of the
    /// command surface instead of one flow.
    pub ab_tests: Vec<AbTest>,
    /// How many A/B session folders had an unreadable/unparseable `ab.json`
    /// at the last refresh — mirrors `ab_tests`.
    pub ab_tests_unreadable: usize,

    pub settings_values: settings_ini::Values,
    pub settings_pending: settings_ini::Values,
    pub settings_path: Option<PathBuf>,

    pub message: Option<(String, MessageKind, Instant)>,
}

impl App {
    // `new()` runs real startup work (config load, GPU probe, monitor and
    // store setup), so a `Default` impl would be misleading — allow the lint.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let (config, config_warning) = AppConfig::load();
        let hardware = hardware::probe(config.vram_adapter_index);
        let mut monitor = metrics::Monitor::new(
            config.target_exe.clone(),
            config
                .active_runner()
                .map(|r| r.caption_marker())
                .unwrap_or(Runner::Vodka.caption_marker()),
        );
        monitor.set_vram_adapter(config.vram_adapter_index);
        monitor.set_presentmon(
            config.presentmon_exe.clone(),
            config.presentmon_template.clone(),
        );

        let input = input_macro::Engine::new();
        // Anything that went wrong while reading the hand-editable config is
        // collected here and reported once at the end (one message slot per
        // snapshot — separate notifies would silently drop all but the last).
        let mut startup_warnings: Vec<String> = Vec::new();
        if monitor.vram_unavailable() {
            startup_warnings.push(
                "VRAM monitoring is unavailable (no usable DXGI adapter was found) — VRAM will show as unavailable instead of a real reading.".to_string(),
            );
        }
        if let Some(msg) = input.set_hotkey(config.recording_hotkey.as_deref()) {
            startup_warnings.push(msg);
        }
        if let Some(msg) = input.set_hud_hotkey(config.hud_hotkey.as_deref()) {
            startup_warnings.push(msg);
        }
        input.set_mid_idle_trim_ms((config.mid_recording_idle_trim_s.max(0.0) * 1000.0) as u64);

        let run_store = RunStore::new(config.output_dir_abs());
        let ab_store = AbTestStore::new(config.output_dir_abs().join("ab-tests"));
        let (history_list, history_failed) = run_store.list_with_failures();
        let history = Arc::new(history_list);
        if history_failed > 0 {
            startup_warnings.push(format!(
                "{history_failed} saved run(s) couldn't be read (a corrupt run.json) and are missing from History."
            ));
        }
        let (ab_tests, ab_tests_unreadable) = ab_store.list_with_failures();
        if ab_tests_unreadable > 0 {
            startup_warnings.push(format!(
                "{ab_tests_unreadable} saved A/B session(s) couldn't be read (a corrupt ab.json) and are missing."
            ));
        }
        let scenes = input_macro::Macro::list(&config.scenes_dir_abs());

        let settings_path = config.resolve_settings_ini_path();
        let settings_values = match (config.active_runner(), settings_path.as_deref()) {
            (Some(runner), Some(path)) => match settings_ini::load(runner, path) {
                Ok(values) => values,
                Err(e) => {
                    startup_warnings.push(format!("Couldn't read the layer's settings.ini: {e:#}"));
                    settings_ini::Values::new()
                }
            },
            _ => settings_ini::Values::new(),
        };

        let mut app = Self {
            config,
            monitor,
            input,
            hardware,
            run_store,
            ab_store,
            active_run: None,
            last_finished_run: None,
            active_ab: None,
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
            checkpoint_apply_epoch: None,
            checkpoint_settle_until: None,
            suite_queue: std::collections::VecDeque::new(),
            suite_active: false,
            hud_enabled: false,
            plugin_overlay_on: false,
            plugin_install_in_flight: false,
            build_label: String::new(),
            driver_label: String::new(),
            history,
            ab_tests,
            ab_tests_unreadable,
            settings_values: settings_values.clone(),
            settings_pending: settings_values,
            settings_path,
            message: None,
        };
        // A corrupt config file reset everything to defaults — tell the person
        // instead of letting them wonder where their settings went. Bad
        // hotkey names and an unreadable settings.ini join the same warning.
        if let Some(warning) = config_warning {
            startup_warnings.push(warning);
        }
        if !startup_warnings.is_empty() {
            app.notify(startup_warnings.join(" "), MessageKind::Warn);
        }
        app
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
        let Some(template) = self
            .selected_template
            .and_then(|i| crate::scene_templates::SCENE_TEMPLATES.get(i))
        else {
            return;
        };
        // Only stamp the name when the user hasn't typed one — a name entered
        // before stopping is the user's, and must not be clobbered by the
        // template's. (Category/requires are still stamped; those aren't
        // user-typed fields.)
        if self.recording_name.trim().is_empty() {
            self.recording_name = template.name.to_string();
        }
        if let Some(pending) = &mut self.pending_macro {
            pending.category = template.category.to_string();
            pending.requires_mods = template.requires.iter().map(|s| s.to_string()).collect();
        }
    }

    pub fn refresh_scenes(&mut self) {
        self.scenes = input_macro::Macro::list(&self.config.scenes_dir_abs());
    }

    pub fn refresh_history(&mut self) {
        let (records, failed) = self.run_store.list_with_failures();
        self.publish_history(records, failed);
    }

    /// Re-reads the `ab-tests` folder and replaces the cached `ab_tests`/
    /// `ab_tests_unreadable` — call after anything that adds or removes an
    /// A/B session (`create_ab_test_inner`, `delete_ab_test_inner`). Nothing
    /// else changes the on-disk set, so no other command needs to call this.
    pub fn refresh_ab_tests(&mut self) {
        let (tests, failed) = self.ab_store.list_with_failures();
        self.ab_tests = tests;
        self.ab_tests_unreadable = failed;
    }

    /// Publish a history snapshot that was read from disk. Split out of
    /// [`Self::refresh_history`] so a caller that does the rescan OFF the
    /// shared-state lock — e.g. `delete_run_inner`, whose rescan is
    /// O(every saved run) and grows unboundedly — can re-lock only to assign,
    /// instead of holding the lock across the whole read.
    pub fn publish_history(&mut self, records: Vec<RunRecord>, failed: usize) {
        self.history = Arc::new(records);
        if failed > 0 {
            self.notify(
                format!(
                    "{failed} saved run(s) couldn't be read (a corrupt run.json) and are missing from History."
                ),
                MessageKind::Warn,
            );
        }
    }

    pub fn start_benchmark(&mut self) {
        let Some((_, scene)) = self.selected_scene.and_then(|i| self.scenes.get(i)) else {
            self.notify(
                "Pick a scene first (Scenes tab) — it's the scripted drive the benchmark replays.",
                MessageKind::Warn,
            );
            return;
        };
        // Own the scene up front: the A/B fairness block below notifies (which
        // needs `&mut self`) while reading the scene's fields, and a live borrow
        // of `self.scenes` would conflict with that. One extra clone per start
        // is nothing next to the benchmark itself.
        let scene = scene.clone();
        if !self.monitor.is_attached() {
            let layer = self
                .config
                .active_runner()
                .map(|r| r.display_name())
                .unwrap_or("'coming soon'");
            self.notify(
                format!(
                    "No process named \"{}\" found yet. Launch {} first.",
                    self.config.target_exe, layer
                ),
                MessageKind::Warn,
            );
            return;
        }

        // A/B fairness enforcement. This check lives HERE — not in the Start
        // command — so every start path is covered identically: the manual
        // Start, the checkpoint Confirm gate, the settle auto-start, and the
        // suite's between-scenes advance. A session pins one scene; anything
        // that would make the comparison unfair blocks the start (scene
        // mismatch, Settings-axis settings drift outside the target setting),
        // while warn-level drift (hardware, driver, Build-axis settings) is
        // flagged but allowed through — the verdict re-checks it anyway.
        if let Some(ab) = self.active_ab.clone() {
            match self.ab_store.load(&ab.test_id) {
                None => {
                    // The session was deleted out from under us — drop the tag
                    // so the run proceeds unattributed instead of failing forever.
                    self.active_ab = None;
                    self.notify(
                        format!("A/B session {} no longer exists — its tag was cleared; this run won't be attributed.", ab.test_id),
                        MessageKind::Warn,
                    );
                }
                Some(test) => {
                    if !test.arms.iter().any(|a| a.arm_id == ab.arm_id) {
                        self.active_ab = None;
                        self.notify(
                            format!("Arm \"{}\" isn't part of A/B session {} — its tag was cleared; this run won't be attributed.", ab.arm_id, ab.test_id),
                            MessageKind::Warn,
                        );
                    } else if scene.name != test.scene_name
                        || scene.content_hash() != test.scene_macro_hash
                        || scene.starting_checkpoint != test.scene_starting_checkpoint
                    {
                        self.notify(
                            format!(
                                "A/B session pins the scene \"{}\" (starting checkpoint \"{}\"). Start that scene to keep the comparison fair — this one doesn't match.",
                                test.scene_name, test.scene_starting_checkpoint
                            ),
                            MessageKind::Error,
                        );
                        return;
                    } else {
                        match test.axis {
                            AbAxis::Settings => {
                                let diff = ab_test::settings_diff(
                                    &self.settings_values,
                                    &test.settings_snapshot,
                                    test.target_setting.as_deref(),
                                );
                                if !diff.is_empty() {
                                    self.notify(
                                        format!(
                                            "A/B session pins the settings — these differ outside the target setting: {}. Keep them pinned for a fair comparison.",
                                            diff.join(", ")
                                        ),
                                        MessageKind::Error,
                                    );
                                    return;
                                }
                            }
                            AbAxis::Build => {
                                let diff = ab_test::settings_diff(
                                    &self.settings_values,
                                    &test.settings_snapshot,
                                    None,
                                );
                                if !diff.is_empty() {
                                    self.notify(
                                        format!(
                                            "Build-axis A/B: settings drifted since the session was created ({}). The run is recorded, but the verdict flags it.",
                                            diff.join(", ")
                                        ),
                                        MessageKind::Warn,
                                    );
                                }
                            }
                            AbAxis::Custom => {}
                        }
                        if self.hardware.cpu_name != test.hardware.cpu_name
                            || self.hardware.gpu_name != test.hardware.gpu_name
                        {
                            self.notify("A/B session: hardware differs from the machine the session was created on — the verdict flags this run.", MessageKind::Warn);
                        }
                        let driver = (!self.driver_label.trim().is_empty())
                            .then(|| self.driver_label.trim().to_string());
                        if driver != test.driver_version {
                            self.notify("A/B session: driver version differs from the one the session was created with — the verdict flags this run.", MessageKind::Warn);
                        }
                    }
                }
            }
        }

        let pid = self.monitor.pid();
        let hwnd = pid.and_then(crate::window_util::find_window_for_pid);
        let target_duration = self.config.benchmark_duration();
        let loop_for = self
            .config
            .loop_scene_to_fill_duration
            .then_some(target_duration);

        if let Err(e) = self
            .input
            .play(scene.clone(), self.config.pre_roll(), loop_for, hwnd)
        {
            // The player thread couldn't be spawned: report it and don't
            // start a run that would never receive any input.
            self.notify(
                format!("Could not start playback: {e:#}"),
                MessageKind::Error,
            );
            return;
        }
        // Capture the settings in effect at START (not stop), so a mid-run
        // settings save can't misattribute the run's reproducibility record.
        // A fresh resolve (small I/O, like the scene hash above) rather than
        // the cached path, so a hand-edited settings.ini is captured as-is.
        let runner = self.config.active_runner();
        let effective_settings = match runner {
            Some(r) => {
                let ini_path = self.config.resolve_settings_ini_path();
                let runner_root = self.config.active_root().map(|p| p.to_path_buf());
                let captured =
                    settings_ini::capture_effective(r, ini_path.as_deref(), runner_root.as_deref());
                match captured {
                    Ok(eff) => Some(eff),
                    Err(e) => {
                        self.notify(
                            format!("Could not capture the settings in effect for reproducibility: {e:#}"),
                            MessageKind::Warn,
                        );
                        None
                    }
                }
            }
            None => None,
        };
        self.active_run = Some(ActiveRun {
            scene_name: scene.name.clone(),
            scene_starting_checkpoint: scene.starting_checkpoint.clone(),
            scene_requires_mods: scene.requires_mods.clone(),
            scene_macro_hash: scene.content_hash(),
            runner,
            effective_settings,
            started_at: Instant::now(),
            target_duration,
            samples: Vec::new(),
            hitches: Vec::new(),
            hitch_detector: metrics::HitchDetector::new(
                self.config.hitch_floor_ms,
                self.config.hitch_multiplier,
            ),
        });
        self.notify("Benchmark started.", MessageKind::Info);
    }

    /// Ends the active run. With `save`, the heavy completion work (build
    /// probe, launch summary, file writes) is split off: this locked phase
    /// takes the run and snapshots everything the unlocked save needs,
    /// returning a [`PendingRunSave`] the caller finishes OFF the lock and
    /// publishes via [`App::publish_run_save`]. Without `save` (or with no
    /// frame data) there is nothing to persist, so it notifies and advances the
    /// suite right here and returns `None`.
    pub fn stop_benchmark(&mut self, save: bool) -> Option<PendingRunSave> {
        self.input.stop_playback();
        let run = self.active_run.take()?;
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
            return None;
        }

        // Phase 1 (locked): snapshot everything the unlocked save needs. The
        // probe, config reads, and file writes all happen in
        // `PendingRunSave::save` with the lock released. The VRAM availability
        // flag keeps a run measured with the monitor down from persisting its
        // 0.0 VRAM fields as if they were real readings.
        let stats = Stats::compute(&run.samples, &run.hitches, self.monitor.vram_available());
        // VODKA's launcher writes a `launcher-config.json` to fold into the
        // record; larp-more-better and LARPCity have no equivalent — their
        // launch config IS the resolved `settings.ini`, so fall back to
        // summarizing that file instead. VODKA falls back too when that
        // config is missing or holds no recognizable launch options (its
        // settings path itself comes from that config, so it usually stays
        // `None` then).
        let launcher_config_path = match self.config.active_runner() {
            Some(Runner::Vodka) => self
                .config
                .vodka_root
                .as_ref()
                .map(|r| r.join("launcher-config.json")),
            _ => None,
        };
        let record = RunRecord {
            id: run_record::make_run_id(&run.scene_name),
            scene_name: run.scene_name.clone(),
            scene_starting_checkpoint: run.scene_starting_checkpoint.clone(),
            scene_requires_mods: run.scene_requires_mods.clone(),
            scene_macro_hash: run.scene_macro_hash.clone(),
            runner: run.runner,
            started_at: chrono::Local::now().to_rfc3339(),
            duration_s: run.elapsed().as_secs_f64(),
            frame_source: self.monitor.frame_source_kind(),
            target_exe: self.config.target_exe.clone(),
            // Filled in by `PendingRunSave::save` (unlocked): both the probe
            // and the launch summary do blocking I/O.
            build: BuildIdentity {
                git_describe: None,
                git_commit: None,
                git_dirty: false,
                exe_blake3: None,
                exe_size_bytes: None,
                exe_modified: None,
                label: None,
            },
            driver_version: (!self.driver_label.trim().is_empty())
                .then(|| self.driver_label.trim().to_string()),
            hardware: self.hardware.clone(),
            settings_snapshot: self.settings_values.clone(),
            effective_settings: run.effective_settings,
            launch_summary: None,
            ab_test_id: self.active_ab.as_ref().map(|ab| ab.test_id.clone()),
            arm_id: self.active_ab.as_ref().map(|ab| ab.arm_id.clone()),
            stats,
        };

        Some(PendingRunSave {
            record,
            samples: run.samples,
            hitches: run.hitches,
            launcher_config_path,
            launcher_runner: self.config.active_runner(),
            launcher_root: self.config.active_root().map(|p| p.to_path_buf()),
            probe_exe: self.monitor.exe_path(),
            build_label: (!self.build_label.trim().is_empty())
                .then(|| self.build_label.trim().to_string()),
            store: self.run_store.clone(),
        })
    }

    /// Phase 3 of the run save (locked): publish the outcome of the unlocked
    /// save — the toast, the "last finished run" the Dashboard/HUD read, and
    /// the refreshed History — then advance the suite if one is still driving.
    /// The suite only advances when nothing else took the run slot during the
    /// unlocked save; a manual Start that slipped in would otherwise get a
    /// second scene started on top of it.
    pub fn publish_run_save(&mut self, record: RunRecord, result: Result<PathBuf, String>) {
        match result {
            Ok(dir) => {
                self.notify(format!("Run saved to {}", dir.display()), MessageKind::Info);
                self.last_finished_run = Some(record);
                self.refresh_history();
            }
            Err(e) => self.notify(format!("Couldn't save the run: {e:#}"), MessageKind::Error),
        }
        if self.active_run.is_none() && !self.input.is_playing() {
            self.advance_suite_if_active();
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

    /// Polls the monitor once and feeds whatever it produced into the
    /// active run (auto-stopping it when the target duration is reached).
    /// Returns the rows this poll produced, so the telemetry thread can
    /// stream them to the frontend even while no run is active, plus — when
    /// the auto-stop finished a run — the [`PendingRunSave`] the caller
    /// completes OFF the lock and publishes via [`App::publish_run_save`].
    pub fn poll_monitor(&mut self) -> (Vec<Snapshot>, Option<PendingRunSave>) {
        let rows = self.monitor.poll();
        // A PresentMon child that died mid-run stops producing rows but the
        // session stays attached (it's only replaced when the game process
        // detaches), so the run would silently end with no frame data.
        // Surface it once, while it's still actionable.
        if self.monitor.take_presentmon_child_exited() {
            self.notify(
                "PresentMon exited unexpectedly — high-resolution frame timing has stopped \
                 until 'coming soon' is re-attached (restart it to resume it).",
                MessageKind::Warn,
            );
        }
        // A VRAM monitor that failed to open makes every sample carry a
        // silent 0.0 — surface it once, while it's still actionable (pick a
        // working adapter in App settings), instead of the dashboard showing
        // a plausible-looking 0 and runs persisting misleading VRAM stats.
        if self.monitor.take_vram_unavailable() {
            self.notify(
                "VRAM monitoring is unavailable — VRAM figures will read 0 until a working \
                 adapter is picked in App settings.",
                MessageKind::Warn,
            );
        }
        let mut pending = None;
        if let Some(run) = &mut self.active_run {
            run.ingest(rows.clone());
            if run.is_finished() {
                pending = self.stop_benchmark(true);
            }
        }
        (rows, pending)
    }

    /// Picks up a recording the global hotkey (rather than the Scenes
    /// tab's own button) just started or stopped, since that can happen
    /// at any moment while the window isn't even focused.
    pub fn poll_hotkey(&mut self) {
        if self.input.take_hotkey_started() {
            self.notify("Recording started (hotkey).", MessageKind::Info);
        }
        if self.input.take_hotkey_blocked() {
            self.notify(
                "Finish or discard the pending scene before starting a new recording (hotkey).",
                MessageKind::Warn,
            );
        }
        if let Some(macro_) = self.input.take_hotkey_stop() {
            if macro_.events.is_empty() {
                self.notify(
                    "Recording stopped (hotkey) — no input was captured.",
                    MessageKind::Warn,
                );
            } else {
                self.pending_macro = Some(macro_);
                self.apply_selected_template();
                self.notify(
                    "Recording stopped (hotkey) — name and save it on the Scenes tab.",
                    MessageKind::Info,
                );
            }
        }
        // The drain above (or an empty stop) is the point where the block
        // stops being a hotkey-stop guard and becomes the pending-scene guard.
        self.input.set_recording_blocked(
            self.pending_macro.is_some() || self.input.has_pending_hotkey_stop(),
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A minimal `App` for exercising the checkpoint epoch counter without
    /// `App::new`'s startup side effects (config load, hardware probe). The
    /// input engine still spawns its listener thread — the only way to get an
    /// `Engine` — which is harmless in a test binary: it never records (the
    /// recording flag stays false) and dies with the process.
    pub(super) fn epoch_app() -> App {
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
            ab_store: crate::ab_test::AbTestStore::new(std::path::PathBuf::new()),
            active_run: None,
            last_finished_run: None,
            active_ab: None,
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
            checkpoint_apply_epoch: None,
            checkpoint_settle_until: None,
            suite_queue: std::collections::VecDeque::new(),
            suite_active: false,
            hud_enabled: false,
            plugin_overlay_on: false,
            plugin_install_in_flight: false,
            build_label: String::new(),
            driver_label: String::new(),
            history: Arc::new(Vec::new()),
            ab_tests: Vec::new(),
            ab_tests_unreadable: 0,
            settings_values: crate::settings_ini::Values::new(),
            settings_pending: crate::settings_ini::Values::new(),
            settings_path: None,
            message: None,
        }
    }

    /// `epoch_app` with a selected scene carrying a captured starting state
    /// and a plugin folder configured — the minimum for `checkpoint_prepare`
    /// to have something to attempt.
    pub(super) fn checkpointed_epoch_app() -> App {
        let mut app = epoch_app();
        app.config.vicehook_plugin_dir = Some(std::path::PathBuf::from("vicehook"));
        let scene = crate::input_macro::Macro {
            scene_state: Some(crate::input_macro::SceneState::default()),
            ..Default::default()
        };
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
        app.selected_scene = Some(0);
        app
    }

    /// The happy path: with the epoch current, the outcome of the unlocked
    /// plugin round-trip is recorded for the confirm row — and a verified
    /// landing arms the settle window (auto-confirm) instead of waiting on a
    /// manual click.
    #[test]
    fn checkpoint_finish_records_the_result_while_the_epoch_is_current() {
        let mut app = checkpointed_epoch_app();
        let apply = app.checkpoint_prepare().unwrap();
        assert!(app.checkpoint_confirm_pending);
        app.checkpoint_finish(apply.epoch, Ok(()));
        assert!(matches!(app.scene_state_auto_apply_result, Some(Ok(()))));
        // Auto-confirm: the gate stays armed but a settle window is pending,
        // which the telemetry thread will expire into a start.
        assert!(app.checkpoint_confirm_pending);
        assert!(app.checkpoint_settle_until.is_some());
    }

    /// A failed apply leaves the MANUAL gate armed (no settle window), so the
    /// person can set the scene up by hand and confirm — the auto-start path
    /// only fires when the landing actually verified.
    #[test]
    fn checkpoint_finish_leaves_the_manual_gate_when_the_apply_failed() {
        let mut app = checkpointed_epoch_app();
        let apply = app.checkpoint_prepare().unwrap();
        app.checkpoint_finish(apply.epoch, Err("plugin unreachable".into()));
        assert!(matches!(app.scene_state_auto_apply_result, Some(Err(_))));
        assert!(app.checkpoint_confirm_pending);
        assert!(app.checkpoint_settle_until.is_none());
        assert!(!app.checkpoint_settle_due());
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

    /// The settle window's expiry is what the telemetry thread polls: due once
    /// the deadline is past AND the gate is still armed, not before, and never
    /// once a confirm/cancel has disarmed the gate.
    #[test]
    fn checkpoint_settle_due_tracks_the_window_and_the_gate() {
        let mut app = checkpointed_epoch_app();
        let apply = app.checkpoint_prepare().unwrap();
        // No settle armed yet (prepare doesn't set one) — not due.
        assert!(!app.checkpoint_settle_due());

        // A verified landing arms a future window — not due yet.
        app.checkpoint_finish(apply.epoch, Ok(()));
        assert!(app.checkpoint_settle_until.is_some());
        assert!(!app.checkpoint_settle_due());

        // Push the deadline into the past — now due while the gate is armed.
        app.checkpoint_settle_until = Some(Instant::now() - Duration::from_secs(1));
        assert!(app.checkpoint_settle_due());

        // A confirm/cancel disarms the gate — no longer due even past-deadline.
        app.checkpoint_confirm_pending = false;
        assert!(!app.checkpoint_settle_due());
    }

    /// The auto-confirm start clears the gate and the settle window (so the
    /// telemetry thread can't fire it twice) before handing off to
    /// `start_benchmark`. In the test binary the monitor isn't attached, so no
    /// run is created — but the state transition is what's under test.
    #[test]
    fn settle_complete_start_clears_the_gate_and_the_settle_window() {
        let mut app = checkpointed_epoch_app();
        let apply = app.checkpoint_prepare().unwrap();
        app.checkpoint_finish(apply.epoch, Ok(()));
        assert!(app.checkpoint_settle_until.is_some());

        app.settle_complete_start();
        assert!(!app.checkpoint_confirm_pending);
        assert!(app.checkpoint_settle_until.is_none());
        assert!(!app.checkpoint_settle_due());
    }

    /// A stale tick (gate already confirmed/cancelled) must not start anything:
    /// `settle_complete_start` is a no-op and leaves the settle deadline alone.
    #[test]
    fn settle_complete_start_is_a_noop_when_the_gate_isnt_armed() {
        let mut app = checkpointed_epoch_app();
        app.checkpoint_confirm_pending = false;
        app.checkpoint_settle_until = Some(Instant::now() - Duration::from_secs(1));
        app.settle_complete_start();
        // Gate stays disarmed and the deadline is untouched (no double-start).
        assert!(!app.checkpoint_confirm_pending);
        assert!(app.checkpoint_settle_until.is_some());
    }

    // ── Shared wire-shape vectors ─────────────────────────────────────────

    /// Representative hardware for the vectors — every field populated.
    fn wire_hardware() -> crate::hardware::HardwareInfo {
        crate::hardware::HardwareInfo {
            cpu_name: "AMD Ryzen 7 5800X3D".to_string(),
            logical_cores: 16,
            physical_cores: 8,
            ram_total_mb: 32768.0,
            os: "Windows 11".to_string(),
            gpu_name: "NVIDIA GeForce RTX 3080".to_string(),
            gpu_vram_total_mb: 10240.0,
            tool_version: "vicebench 0.4.0".to_string(),
        }
    }

    /// All numbers in the vector constructors are binary-exact (halves and
    /// quarters) so the frozen JSON round-trips through serde's f64 rendering
    /// without artifacts — `Snapshot.cpu_process_percent` and
    /// `RunStatus.progress` are f32, and a value like 0.35f32 would serialize
    /// as 0.35000000149011612.
    fn wire_snapshot(t_ms: u64) -> crate::metrics::Snapshot {
        crate::metrics::Snapshot {
            t_ms,
            fps: 80.0,
            frame_ms: 12.5,
            cpu_process_percent: 25.5,
            cpu_system_percent: 12.75,
            ram_process_mb: 2048.5,
            ram_system_used_mb: 16384.25,
            vram_used_mb: 4096.5,
        }
    }

    fn wire_hitch(t_ms: u64) -> crate::metrics::Hitch {
        crate::metrics::Hitch {
            t_ms,
            frame_ms: 87.5,
            over_baseline_ms: 45.5,
        }
    }

    fn wire_scene_state() -> crate::input_macro::SceneState {
        crate::input_macro::SceneState {
            x: 123.5,
            y: -240.25,
            z: 15.75,
            heading: 90.0,
            weather: "am_clear".to_string(),
            weather_frozen: true,
            clear_wanted_level: true,
            vehicle_model_key: Some(0x96F79E5E3405B7E9),
            vehicle_name: None,
            weapon_hash: Some(0x1234ABCD),
            invincible: true,
        }
    }

    fn wire_scene_row() -> crate::commands::SceneRow {
        crate::commands::SceneRow {
            name: "Mayhem".to_string(),
            category: "Mayhem (CPU-heavy, riot+explosives)".to_string(),
            requires_mods: Vec::new(),
            starting_checkpoint: "Downtown apartment".to_string(),
            duration_s: 12.5,
            event_count: 37,
            content_hash: "9f2c1a7e5b04d8c3a6e1f0b2d4c5a6e7f8b9c0d1e2f3a4b5c6d7e8f9a0b1c2d3"
                .to_string(),
            scene_state: Some(wire_scene_state()),
            recorded_at: Some("2026-12-10T18:30:00+01:00".to_string()),
        }
    }

    /// One representative template row (the real "Mayhem" blueprint) — the
    /// vectors pin the row's shape, not the whole `SCENE_TEMPLATES` table.
    fn wire_template_row() -> crate::commands::TemplateRow {
        crate::commands::TemplateRow {
            name: "Mayhem",
            category: "Mayhem (CPU-heavy, riot+explosives)",
            requires: &["Kerosene"],
            targets: "Simultaneous combat AI, physics (explosions/ragdolls), and particle/lighting load.",
            checklist: &[
                "Teleport to a dense urban bookmark.",
                "Set a fixed weather + time-of-day preset.",
                "Trigger Kerosene's riot mode (Mass world).",
                "Equip explosive or incendiary rounds from the Weapons menu.",
                "60–90s of continuous chaos — fire into the rioting crowd, ideally catching a vehicle or two in it.",
            ],
        }
    }

    fn wire_runner_options() -> Vec<crate::commands::RunnerOption> {
        Runner::ALL
            .iter()
            .map(|r| crate::commands::RunnerOption {
                id: *r,
                display_name: r.display_name(),
                blurb: r.blurb(),
            })
            .collect()
    }

    /// Three real VODKA registry rows covering both `page` tokens and all
    /// three `when` kinds — representative rows, not the whole registry.
    fn wire_setting_rows() -> Vec<crate::commands::SettingRow> {
        use crate::commands::{ChoiceRow, SettingRow, WhenRow};
        vec![
            SettingRow {
                key: "display_mode".to_string(),
                label: "Window mode".to_string(),
                about: "Borderless: fills the whole monitor with Direct Flip and instant Alt+Tab (default). Windowed: standard movable window with a frame. Alt+Enter toggles while playing.".to_string(),
                page: "picture",
                choices: vec![
                    ChoiceRow { text: "borderless".to_string(), value: 1.0 },
                    ChoiceRow { text: "windowed".to_string(), value: 0.0 },
                ],
                when: WhenRow {
                    kind: "now",
                    reason: None,
                },
                env: Some("LARP_DISPLAY_MODE".to_string()),
            },
            SettingRow {
                key: "hdr".to_string(),
                label: "HDR10".to_string(),
                about: "HDR10 output (BT.2020 PQ). Requires Windows HDR turned on for your display; falls back cleanly to SDR otherwise.".to_string(),
                page: "picture",
                choices: vec![
                    ChoiceRow { text: "off".to_string(), value: 0.0 },
                    ChoiceRow { text: "on".to_string(), value: 1.0 },
                ],
                when: WhenRow {
                    kind: "start",
                    reason: Some("the title queries HDR capability once at startup".to_string()),
                },
                env: Some("LARP_HDR".to_string()),
            },
            SettingRow {
                key: "directional_shadow_quality".to_string(),
                label: "Sun shadow quality".to_string(),
                about: "Quality of the sun's shadows.".to_string(),
                page: "untested",
                choices: vec![
                    ChoiceRow { text: "low".to_string(), value: 0.0 },
                    ChoiceRow { text: "medium".to_string(), value: 1.0 },
                    ChoiceRow { text: "high".to_string(), value: 2.0 },
                    ChoiceRow { text: "ultra".to_string(), value: 3.0 },
                ],
                when: WhenRow {
                    kind: "reset",
                    reason: None,
                },
                env: None,
            },
        ]
    }

    fn wire_run_record(ab_tagged: bool) -> crate::run_record::RunRecord {
        crate::run_record::RunRecord {
            id: "2026-12-17_140512_mayhem".to_string(),
            scene_name: "Mayhem".to_string(),
            scene_starting_checkpoint: "Downtown apartment".to_string(),
            scene_requires_mods: Vec::new(),
            scene_macro_hash: "3e8f5a2c9d1b7e04f6a5c4b3d2e1f0a9b8c7d6e5f4a3b2c1d0e9f8a7b6c5d4e3"
                .to_string(),
            runner: Some(Runner::Vodka),
            started_at: "2026-12-17T14:05:12+01:00".to_string(),
            duration_s: 120.0,
            frame_source: Some(crate::metrics::FrameSourceKind::PresentMon),
            target_exe: "game_scarlett_master.exe".to_string(),
            build: crate::build_identity::BuildIdentity {
                git_describe: Some("v0.4.0-214-g9f2c1a7".to_string()),
                git_commit: Some("9f2c1a7e5b04d8c3".to_string()),
                git_dirty: false,
                exe_blake3: Some(
                    "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a9b0c1d2e3f4a5b6c7d8e9f0a1b2".to_string(),
                ),
                exe_size_bytes: Some(104857600),
                exe_modified: Some("2026-12-01T10:00:00+01:00".to_string()),
                label: Some("v0.4.0 release".to_string()),
            },
            hardware: wire_hardware(),
            driver_version: Some("GeForce 581.29".to_string()),
            settings_snapshot: {
                let mut v = std::collections::BTreeMap::new();
                v.insert("display_mode".to_string(), "1".to_string());
                v.insert("hdr".to_string(), "0".to_string());
                v.insert("hdr_peak_brightness".to_string(), "1000".to_string());
                v
            },
            effective_settings: Some(crate::run_record::EffectiveSettings {
                values: {
                    let mut v = std::collections::BTreeMap::new();
                    v.insert("display_mode".to_string(), "1".to_string());
                    v.insert("hdr".to_string(), "0".to_string());
                    v.insert("hdr_peak_brightness".to_string(), "1000".to_string());
                    // Launch-only (VODKA Resolution): never read from the file.
                    v.insert(
                        "resolution".to_string(),
                        crate::run_record::NO_DEFAULT_TEXT.to_string(),
                    );
                    v
                },
                settings_ini_path: Some("C:\\VODKA\\data\\settings.ini".to_string()),
                runner_root: Some("C:\\VODKA".to_string()),
                registry: crate::run_record::RegistrySource {
                    kind: crate::run_record::RegistryKind::Vendored,
                    source_url: None,
                    fetched_at: None,
                },
            }),
            launch_summary: Some("series-s · 1920x1080 · dlss default · rt hardware".to_string()),
            ab_test_id: ab_tagged.then(|| "2026-12-17_140512_build-compare".to_string()),
            arm_id: ab_tagged.then(|| "build-b".to_string()),
            stats: crate::run_record::Stats {
                sample_count: 7200,
                duration_s: 120.0,
                avg_fps: 87.5,
                min_fps: 61.25,
                max_fps: 102.75,
                low_1pct_fps: 55.5,
                low_0_1pct_fps: 48.25,
                frame_ms_p50: 11.5,
                frame_ms_p95: 16.25,
                frame_ms_p99: 18.75,
                avg_cpu_process_percent: 25.5,
                peak_cpu_process_percent: 42.5,
                avg_cpu_system_percent: 12.75,
                avg_vram_mb: 4096.5,
                peak_vram_mb: 6144.0,
                vram_available: true,
                avg_ram_process_mb: 2048.5,
                peak_ram_process_mb: 3072.0,
                hitch_count: 3,
                hitch_total_extra_ms: 45.5,
                worst_hitch_ms: 87.25,
            },
        }
    }

    fn wire_ab_test(
        axis: crate::ab_test::AbAxis,
        target_setting: Option<&str>,
    ) -> crate::ab_test::AbTest {
        crate::ab_test::AbTest {
            id: "2026-12-17_140512_build-compare".to_string(),
            axis,
            scene_name: "Mayhem".to_string(),
            scene_macro_hash: "3e8f5a2c9d1b7e04f6a5c4b3d2e1f0a9b8c7d6e5f4a3b2c1d0e9f8a7b6c5d4e3"
                .to_string(),
            scene_starting_checkpoint: "Downtown apartment".to_string(),
            settings_snapshot: {
                let mut v = crate::settings_ini::Values::new();
                v.insert("display_mode".to_string(), "1".to_string());
                v.insert("hdr".to_string(), "0".to_string());
                v
            },
            hardware: wire_hardware(),
            driver_version: Some("GeForce 581.29".to_string()),
            arms: vec![
                crate::ab_test::AbArm {
                    arm_id: "build-a".to_string(),
                    label: "Build A".to_string(),
                },
                crate::ab_test::AbArm {
                    arm_id: "build-b".to_string(),
                    label: "Build B".to_string(),
                },
            ],
            control_arm_id: "build-a".to_string(),
            repetitions: 3,
            created_at: "2026-12-17T14:05:12+01:00".to_string(),
            target_setting: target_setting.map(str::to_string),
        }
    }

    fn wire_onboarding() -> crate::telemetry::OnboardingState {
        crate::telemetry::OnboardingState {
            steps: vec![
                crate::app::OnboardingStep {
                    label: "Point VIceBench at your VODKA folder".to_string(),
                    done: true,
                    tab: "app",
                },
                crate::app::OnboardingStep {
                    label: "Record or install a scene".to_string(),
                    done: true,
                    tab: "scenes",
                },
                crate::app::OnboardingStep {
                    label: "Run a benchmark".to_string(),
                    done: false,
                    tab: "dashboard",
                },
            ],
            next_tab: Some("dashboard".to_string()),
        }
    }

    /// Every wire case, in file order: (case name, description, serde output).
    /// The shared vectors freeze exactly these serializations — see
    /// `wire_vectors_match_rust_serialization` and
    /// `frontend/src/test-vectors/wire.test.ts`.
    fn wire_cases() -> Vec<(&'static str, &'static str, serde_json::Value)> {
        let idle = crate::commands::AppState {
            config: AppConfig::default(),
            hardware: wire_hardware(),
            runner: crate::commands::RunnerInfo {
                pick: None,
                auto: None,
                options: wire_runner_options(),
            },
            scenes: Vec::new(),
            selected_scene: None,
            recording_name: String::new(),
            pending: None,
            selected_template: None,
            templates: vec![wire_template_row()],
            history: Arc::new(Vec::new()),
            ab_tests: Vec::new(),
            ab_tests_unreadable: 0,
            active_ab: None,
            settings: crate::commands::SettingsState {
                path: None,
                values: crate::settings_ini::Values::new(),
                pending: crate::settings_ini::Values::new(),
                registry: Vec::new(),
                launch_only: Vec::new(),
            },
            onboarding: None,
            suite: crate::telemetry::SuiteStatus {
                active: false,
                remaining: 0,
                total: 3,
                current_scene: None,
            },
            checkpoint_pending: false,
            auto_apply: None,
            checkpoint_settle_remaining_s: None,
            run: None,
            run_tail: crate::commands::RunTail {
                samples: Vec::new(),
                hitches: Vec::new(),
            },
            recording: crate::telemetry::RecordingStatus {
                active: false,
                elapsed_s: 0.0,
                event_count: 0,
            },
            playing: false,
            attached: false,
            frame_source: None,
            frame_time_column_missing: false,
            hotkey_label: None,
            hud_hotkey_label: None,
            listener_error: None,
            playback_error: None,
            hud_enabled: false,
            plugin_overlay_on: false,
            build_label: String::new(),
            driver_label: String::new(),
            message: Some(crate::telemetry::Toast {
                text: "Settings saved.".to_string(),
                kind: MessageKind::Info,
            }),
        };

        let run_active_config = AppConfig {
            runner: Some(Runner::Vodka),
            ..AppConfig::default()
        };
        let run_active = crate::commands::AppState {
            config: run_active_config,
            hardware: wire_hardware(),
            runner: crate::commands::RunnerInfo {
                pick: Some(Runner::Vodka),
                auto: Some(Runner::Vodka),
                options: wire_runner_options(),
            },
            scenes: vec![wire_scene_row()],
            selected_scene: Some(0),
            recording_name: String::new(),
            pending: None,
            selected_template: Some(1),
            templates: vec![wire_template_row()],
            history: Arc::new(vec![wire_run_record(false)]),
            ab_tests: Vec::new(),
            ab_tests_unreadable: 0,
            active_ab: None,
            settings: crate::commands::SettingsState {
                path: Some("C:\\Games\\VODKA\\settings.ini".to_string()),
                values: {
                    let mut v = crate::settings_ini::Values::new();
                    v.insert("display_mode".to_string(), "1".to_string());
                    v.insert("hdr".to_string(), "0".to_string());
                    v
                },
                pending: crate::settings_ini::Values::new(),
                registry: wire_setting_rows(),
                launch_only: vec![crate::commands::LaunchOnlyRow {
                    label: "Resolution".to_string(),
                    about: "Output size the title renders at: its window, its back buffers and the targets sized from the output (the render size is a part of it).".to_string(),
                    env: Some("LARP_RESOLUTION".to_string()),
                }],
            },
            onboarding: Some(wire_onboarding()),
            suite: crate::telemetry::SuiteStatus {
                active: false,
                remaining: 0,
                total: 3,
                current_scene: None,
            },
            checkpoint_pending: false,
            auto_apply: None,
            checkpoint_settle_remaining_s: None,
            run: Some(crate::telemetry::RunStatus {
                scene_name: "Mayhem".to_string(),
                scene_starting_checkpoint: "Downtown apartment".to_string(),
                scene_requires_mods: Vec::new(),
                elapsed_s: 60.0,
                target_s: 120.0,
                progress: 0.5,
                sample_count: 3600,
                hitch_count: 2,
            }),
            run_tail: crate::commands::RunTail {
                samples: vec![wire_snapshot(60000)],
                hitches: vec![wire_hitch(45000)],
            },
            recording: crate::telemetry::RecordingStatus {
                active: false,
                elapsed_s: 0.0,
                event_count: 0,
            },
            playing: false,
            attached: true,
            frame_source: Some(crate::metrics::FrameSourceKind::PresentMon),
            frame_time_column_missing: false,
            hotkey_label: Some("F10".to_string()),
            hud_hotkey_label: None,
            listener_error: None,
            playback_error: None,
            hud_enabled: true,
            plugin_overlay_on: true,
            build_label: "v0.4.0 release (v0.4.0-214-g9f2c1a7)".to_string(),
            driver_label: "GeForce 581.29".to_string(),
            message: Some(crate::telemetry::Toast {
                text: "Benchmark running.".to_string(),
                kind: MessageKind::Warn,
            }),
        };

        let suite_active = crate::commands::AppState {
            config: AppConfig::default(),
            hardware: wire_hardware(),
            runner: crate::commands::RunnerInfo {
                pick: None,
                auto: Some(Runner::LarpMoreBetter),
                options: wire_runner_options(),
            },
            scenes: vec![wire_scene_row()],
            selected_scene: Some(0),
            recording_name: String::new(),
            pending: None,
            selected_template: None,
            templates: vec![wire_template_row()],
            history: Arc::new(Vec::new()),
            ab_tests: vec![
                wire_ab_test(
                    crate::ab_test::AbAxis::Settings,
                    Some("hdr_peak_brightness"),
                ),
                wire_ab_test(crate::ab_test::AbAxis::Custom, None),
            ],
            ab_tests_unreadable: 0,
            active_ab: Some(crate::ab_test::ActiveAb {
                test_id: "2026-12-17_140512_build-compare".to_string(),
                arm_id: "build-b".to_string(),
            }),
            settings: crate::commands::SettingsState {
                path: Some("C:\\Games\\larp-more-better\\bin\\settings.ini".to_string()),
                values: {
                    let mut v = crate::settings_ini::Values::new();
                    v.insert("resolution".to_string(), "1920x1080".to_string());
                    v
                },
                pending: crate::settings_ini::Values::new(),
                registry: wire_setting_rows(),
                launch_only: Vec::new(),
            },
            onboarding: None,
            suite: crate::telemetry::SuiteStatus {
                active: true,
                remaining: 1,
                total: 3,
                current_scene: Some("Fast Highway Driving".to_string()),
            },
            checkpoint_pending: false,
            auto_apply: None,
            checkpoint_settle_remaining_s: None,
            run: Some(crate::telemetry::RunStatus {
                scene_name: "Fast Highway Driving".to_string(),
                scene_starting_checkpoint: "Highway bookmark".to_string(),
                scene_requires_mods: vec!["Kerosene".to_string()],
                elapsed_s: 30.0,
                target_s: 120.0,
                progress: 0.25,
                sample_count: 1800,
                hitch_count: 0,
            }),
            run_tail: crate::commands::RunTail {
                samples: vec![wire_snapshot(30000)],
                hitches: Vec::new(),
            },
            recording: crate::telemetry::RecordingStatus {
                active: false,
                elapsed_s: 0.0,
                event_count: 0,
            },
            playing: false,
            attached: true,
            frame_source: Some(crate::metrics::FrameSourceKind::WindowCaption),
            frame_time_column_missing: false,
            hotkey_label: None,
            hud_hotkey_label: None,
            listener_error: None,
            playback_error: None,
            hud_enabled: false,
            plugin_overlay_on: false,
            build_label: String::new(),
            driver_label: String::new(),
            message: Some(crate::telemetry::Toast {
                text: "Suite scene failed to start.".to_string(),
                kind: MessageKind::Error,
            }),
        };

        let telemetry = crate::telemetry::Telemetry {
            attached: true,
            run: None,
            latest: Some(wire_snapshot(60000)),
            new_samples: vec![wire_snapshot(59950)],
            new_hitches: vec![wire_hitch(45000)],
            recording: crate::telemetry::RecordingStatus {
                active: false,
                elapsed_s: 0.0,
                event_count: 0,
            },
            playing: false,
            pending: Some(crate::telemetry::PendingSummary {
                duration_s: 12.5,
                event_count: 37,
                category: "Mayhem (CPU-heavy, riot+explosives)".to_string(),
                requires_mods: Vec::new(),
                starting_checkpoint: "Downtown apartment".to_string(),
                scene_state: Some(wire_scene_state()),
            }),
            toast: Some(crate::telemetry::Toast {
                text: "Recording stopped — name it and save.".to_string(),
                kind: MessageKind::Info,
            }),
            onboarding: Some(wire_onboarding()),
            finished_run_id: Some("2026-12-17_140512_mayhem".to_string()),
            checkpoint_pending: true,
            auto_apply: Some(crate::telemetry::AutoApply {
                applied: false,
                error: Some("vicehook plugin is not responding".to_string()),
            }),
            checkpoint_settle_remaining_s: Some(3.5),
            suite: crate::telemetry::SuiteStatus {
                active: false,
                remaining: 0,
                total: 3,
                current_scene: None,
            },
        };

        let hud = serde_json::to_value(vec![
            crate::hud_config::HudConfig {
                corner: crate::hud_config::HudCorner::TopLeft,
                opacity: 1.0,
                scale: 1.0,
                tiles: crate::hud_config::HudTileId::ALL
                    .iter()
                    .map(|&id| crate::hud_config::HudTile { id, visible: true })
                    .collect(),
            },
            crate::hud_config::HudConfig {
                corner: crate::hud_config::HudCorner::TopRight,
                opacity: 0.8,
                scale: 1.25,
                tiles: vec![
                    crate::hud_config::HudTile {
                        id: crate::hud_config::HudTileId::Cpu,
                        visible: true,
                    },
                    crate::hud_config::HudTile {
                        id: crate::hud_config::HudTileId::Fps,
                        visible: true,
                    },
                    crate::hud_config::HudTile {
                        id: crate::hud_config::HudTileId::Frame,
                        visible: true,
                    },
                    crate::hud_config::HudTile {
                        id: crate::hud_config::HudTileId::Vram,
                        visible: true,
                    },
                    crate::hud_config::HudTile {
                        id: crate::hud_config::HudTileId::Ram,
                        visible: true,
                    },
                    crate::hud_config::HudTile {
                        id: crate::hud_config::HudTileId::Hitches,
                        visible: false,
                    },
                ],
            },
            crate::hud_config::HudConfig {
                corner: crate::hud_config::HudCorner::BottomLeft,
                opacity: 0.5,
                scale: 0.5,
                tiles: crate::hud_config::HudTileId::ALL
                    .iter()
                    .map(|&id| crate::hud_config::HudTile { id, visible: true })
                    .collect(),
            },
            crate::hud_config::HudConfig {
                corner: crate::hud_config::HudCorner::BottomRight,
                opacity: 0.2,
                scale: 2.0,
                tiles: crate::hud_config::HudTileId::ALL
                    .iter()
                    .map(|&id| crate::hud_config::HudTile { id, visible: true })
                    .collect(),
            },
        ])
        .unwrap();

        let run_detail = crate::commands::RunDetail {
            record: wire_run_record(true),
            samples: vec![wire_snapshot(0), wire_snapshot(1000)],
            hitches: vec![wire_hitch(45000)],
        };

        let adapters = serde_json::to_value(vec![
            crate::commands::AdapterRow {
                index: 0,
                name: "NVIDIA GeForce RTX 3080".to_string(),
                dedicated_vram_mb: 10240.0,
            },
            crate::commands::AdapterRow {
                index: 1,
                name: "Microsoft Basic Render Driver".to_string(),
                dedicated_vram_mb: 0.0,
            },
        ])
        .unwrap();

        vec![
            (
                "appstate-idle",
                "First launch: no layer picked, no scenes, no history, nothing running. Pins the empty/None shape of every AppState field.",
                serde_json::to_value(&idle).unwrap(),
            ),
            (
                "appstate-run-active",
                "A benchmark run in progress under a manual VODKA pick with PresentMon frame timing: one recorded scene, one finished run in History, a populated settings registry, and the onboarding checklist showing.",
                serde_json::to_value(&run_active).unwrap(),
            ),
            (
                "appstate-suite-active",
                "Reference suite running under an auto-detected larp-more-better with WindowCaption frame timing, two A/B sessions (Settings + Custom axes) and one arm active.",
                serde_json::to_value(&suite_active).unwrap(),
            ),
            (
                "telemetry",
                "One telemetry batch with everything populated: attached, sticky latest sample, fresh samples/hitches, a just-stopped recording awaiting its name/save, a toast, the onboarding checklist, a finished-run id, and a failed checkpoint auto-apply with its settle countdown.",
                serde_json::to_value(&telemetry).unwrap(),
            ),
            (
                "hud-config",
                "All four HUD corners; TopRight also pins tile reordering and a hidden tile.",
                hud,
            ),
            (
                "run-detail",
                "One finished run's detail — record + samples + hitches — with A/B session stamping.",
                serde_json::to_value(&run_detail).unwrap(),
            ),
            (
                "adapter-row",
                "The adapter rows list_adapters returns, one discrete GPU and one software adapter.",
                adapters,
            ),
        ]
    }

    /// The shared wire-shape vectors, frozen in
    /// `frontend/src/test-vectors/appstate-vectors.json` — the same file
    /// `frontend/src/test-vectors/wire.test.ts` asserts against the TS wire
    /// types in `frontend/src/lib/api.ts`. If a serde shape changes (a field
    /// renamed, an enum token changed, a value's type), this fails until the
    /// vectors are deliberately regenerated from `wire_cases()` above.
    const WIRE_VECTORS_JSON: &str =
        include_str!("../../frontend/src/test-vectors/appstate-vectors.json");

    #[test]
    fn wire_vectors_match_rust_serialization() {
        let doc: serde_json::Value =
            serde_json::from_str(WIRE_VECTORS_JSON).expect("appstate-vectors.json is valid JSON");
        let cases = doc["cases"].as_array().expect("`cases` is an array");
        let expected = wire_cases();
        assert_eq!(
            cases.len(),
            expected.len(),
            "vector case count drifted from the constructors"
        );
        for ((name, description, serialization), case) in expected.iter().zip(cases.iter()) {
            assert_eq!(case["name"], *name, "case name drifted");
            assert_eq!(
                case["description"], *description,
                "case description drifted"
            );
            assert_eq!(
                case["expected"], *serialization,
                "serde output of `{name}` drifted — regenerate the vectors only after an intentional shape change"
            );
        }
    }

    /// The fixture's exact bytes: the `$comment` header, then the cases in
    /// file order. Each case keeps its struct field order (serde_json's
    /// `to_value` preserves it), so the file matches what the original
    /// generator emitted. serde_json pretty (2-space indent, LF) plus the
    /// file's final newline — the same shape the registry-snapshot fixture
    /// uses.
    fn wire_vectors_json() -> String {
        let mut cases = Vec::new();
        for (name, description, serialization) in wire_cases() {
            cases.push(serde_json::json!({
                "name": name,
                "description": description,
                "expected": serialization,
            }));
        }
        let doc = serde_json::json!({
            "$comment": "Shared Rust↔TS wire-shape vectors for the Tauri bridge. Each case's `expected` is exactly what serde_json renders for the Rust struct it documents: src-tauri/src/app.rs (wire_vectors_match_rust_serialization) asserts this file against freshly constructed values, and frontend/src/test-vectors/wire.test.ts asserts the same file's key sets against the TS wire types in frontend/src/lib/api.ts. Drift on either side fails one of the two suites. Values are representative — they pin field names, enum tokens and value shapes, not a full world. Regenerate only after an intentional shape change, from the constructors in app.rs's test module.",
            "cases": cases,
        });
        let mut json = serde_json::to_string_pretty(&doc).expect("the vectors must serialize");
        json.push('\n');
        json
    }

    #[test]
    #[ignore = "writes the committed fixture; run deliberately: \
                cargo test write_wire_vectors_fixture -- --ignored"]
    fn write_wire_vectors_fixture() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../frontend/src/test-vectors/appstate-vectors.json");
        std::fs::write(path, wire_vectors_json()).unwrap();
    }
}

/// Multi-threaded integration tests for the run lifecycle: the checkpoint
/// gate races (finish vs confirm vs cancel), suite progression, recording
/// status transitions, and concurrent mutations under the state mutex.
/// Sibling of `tests` so it can reach the private `ActiveRun` fields and the
/// `pub(super)` suite/checkpoint helpers.
#[cfg(test)]
mod lifecycle_tests;
