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
    config_snapshot, dxgi_vram, game_scan, hardware, input_macro, metrics,
    metrics::{Hitch, Snapshot},
    presentmon,
    run_record::{self, EffectiveSettings, RunRecord, RunStore, Stats},
    runner::Runner,
    settings_ini,
    watch::{Watch, WatchStore},
    wmi,
};

mod checkpoint;
mod onboarding;
pub mod relaunch;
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
    /// True when this run applied the scene creator's captured settings
    /// picture (see [`crate::input_macro::CreatorSettings`]) and ViceBench
    /// relaunched the layer itself, instead of running with the runner's own
    /// settings. Carried onto the [`RunRecord`] at stop.
    pub ran_with_creator_settings: bool,
    pub started_at: Instant,
    pub target_duration: Duration,
    pub samples: Vec<Snapshot>,
    pub hitches: Vec<Hitch>,
    hitch_detector: metrics::HitchDetector,
}

impl ActiveRun {
    /// Test-support constructor: an `ActiveRun` as if it had been running since
    /// now with the given samples. The `hitch_detector` field is private, so
    /// this lives in the `app` module; the lock-split regression tests stage a
    /// finished run this way (going through `start_benchmark` would need an
    /// attached process, which test binaries never have). Test-only, so it is
    /// gated like `Monitor::set_attached_for_test` to stay out of the lib build.
    #[cfg(test)]
    pub(crate) fn staged(scene_name: &str, samples: Vec<Snapshot>) -> ActiveRun {
        ActiveRun {
            scene_name: scene_name.to_string(),
            scene_starting_checkpoint: String::new(),
            scene_requires_mods: Vec::new(),
            scene_macro_hash: "0".repeat(64),
            runner: None,
            effective_settings: None,
            ran_with_creator_settings: false,
            started_at: Instant::now(),
            target_duration: Duration::from_secs(120),
            samples,
            hitches: Vec::new(),
            hitch_detector: metrics::HitchDetector::new(33.3, 2.0),
        }
    }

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

/// Where a scene-layer relaunch is in its lifecycle. ViceBench drives the
/// layer's own launcher per run (see [`crate::launch`]), so the start is not
/// instantaneous — the game may need to be closed first, and the relaunch
/// takes a moment to attach. Each phase is what [`App::poll_monitor`] waits
/// for before advancing.
///
/// On the wire (see [`crate::commands`]) the variants serialize verbatim
/// (PascalCase), like [`crate::ab_test::AbAxis`]: the Dashboard renders
/// `WaitGameClose` as "close the game" and `WaitAttach` as "relaunching".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum CreatorRunPhase {
    /// The game is still running: waiting for the user to close it. ViceBench
    /// never closes it itself — once it's gone, the scene's picture (when the
    /// scene carries one) is applied and the scene's layer relaunched.
    WaitGameClose,
    /// The scene's layer is relaunched (with its picture when present): waiting
    /// for the game process to attach, then the run starts. A non-attach here
    /// is just a slow (or failed) launch, never "the game exited" — restore
    /// only arms after the first attach.
    WaitAttach,
    /// The relaunched game is up and the run is active (or was stopped). The
    /// pending record now exists only so the runner's settings and the watcher
    /// can be restored the moment the game process exits.
    Running,
}

/// A scene-layer relaunch in flight (see [`CreatorRunPhase`]). Held on
/// [`App`] between the Start click and the run finishing, carrying everything
/// the relaunch, the start completion, and the restore-on-exit need. Covers
/// both a creator-settings run (a picture is applied and restored) and a
/// scene-dictated run on a layer other than the active pick (no picture — the
/// layer launches with its own settings; only the watcher is swapped back).
pub struct PendingCreatorRun {
    /// The scene being run, owned so the start can complete even if the
    /// scene list refreshes (re-sorting) while the relaunch is in flight.
    pub scene: input_macro::Macro,
    /// The layer being relaunched, captured at Start (not read back from
    /// config at finish) so the run can't be mis-attributed if the pick
    /// changes mid-relaunch. This is the scene's layer (see
    /// [`crate::input_macro::Macro::layer`]), which may differ from the
    /// active runner pick.
    pub runner: Runner,
    /// The layer's install folder, captured at Start for the same reason.
    pub root: PathBuf,
    /// The creator's captured settings picture being applied for this run, if
    /// the scene carries one. `None` for a scene-dictated run with no picture
    /// (the layer launches with its own settings — nothing to apply or restore).
    pub creator: Option<input_macro::CreatorSettings>,
    pub phase: CreatorRunPhase,
    /// Where the creator's picture was applied: the transient swap path for
    /// VODKA/LARPCity (restored when the game exits), or the throwaway copy's
    /// `settings.ini` for larp-more-better. Also the path `effective_settings`
    /// is captured from when the run starts. `None` until applied — and stays
    /// `None` for a no-picture run (nothing was applied).
    pub applied_ini: Option<PathBuf>,
    /// larp-more-better's throwaway `-DataRoot` folder, removed when the game
    /// exits. `None` for VODKA/LARPCity (their swap needs no folder to clean).
    pub data_root: Option<PathBuf>,
    /// True once the relaunched game has been seen attached. From then on the
    /// next detach is the end of the run and the settings must be restored;
    /// before that a non-attach is only a slow launch, never an exit.
    pub restore_armed: bool,
    /// True when the process watcher was pointed at this layer's exe for the
    /// run (because the scene's layer differs from the active runner pick).
    /// False until the relaunch happens. Restored to the active runner's
    /// target exe + caption marker when the game exits, so later runs watch
    /// the layer in effect again.
    pub watcher_switched: bool,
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
    /// The store handle that will perform the save, so the caller can do the
    /// post-save History rescan OFF the shared-state lock — the rescan is
    /// O(every saved run) and grows unboundedly, so it must not run under the
    /// lock (same split as `delete_run_inner`). Call BEFORE `save`, which
    /// consumes the struct.
    pub fn store(&self) -> RunStore {
        self.store.clone()
    }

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

/// Everything [`App::poll_monitor_extract`] pulls out under the lock for
/// [`App::poll_monitor`] (or the telemetry thread, with the lock released in
/// between) to finish: the rows this poll produced, and whatever relaunch-
/// lifecycle I/O ([`relaunch::apply_swap_recovery`] /
/// [`relaunch::apply_relaunch_transition`]) is due this tick, if any.
pub struct PollExtract {
    pub rows: Vec<Snapshot>,
    pub swap_sites: Option<Vec<relaunch::SwapRecoverySite>>,
    pub transition: Option<relaunch::RelaunchTransition>,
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
    /// Persisted regression watches (see [`crate::watch`]), kept in a
    /// `watches` folder inside the output dir — runs stay untouched by it.
    pub watch_store: WatchStore,

    pub active_run: Option<ActiveRun>,
    /// A creator-settings relaunch in flight (see [`PendingCreatorRun`]): the
    /// game being closed, the settings being applied, the layer being
    /// relaunched, or the run running with the creator's picture and waiting
    /// on the game's exit to restore the runner's settings. `None` for runs
    /// with the runner's own settings.
    pub pending_creator_run: Option<PendingCreatorRun>,
    /// True between [`Self::take_relaunch_transition`] taking
    /// `pending_creator_run` out for the unlocked half of a phase transition
    /// (see [`relaunch`]) and the matching [`Self::commit_relaunch_outcome`]
    /// putting the result back. `pending_creator_run` is briefly `None` during
    /// that window even though a relaunch is very much still in flight, so
    /// [`Self::start_benchmark`]'s re-entry guard checks this flag too — same
    /// role `checkpoint_apply_in_flight` plays for the checkpoint round-trip.
    pub relaunch_transition_in_flight: bool,
    /// One-shot startup crash recovery for a settings swap left in flight by
    /// a previous run that died between the swap and the restore. Runs on the
    /// first telemetry poll (once the monitor's attach state is real), and is
    /// deferred while the game process is still live — restoring then would
    /// let the game overwrite the backup when it exits.
    pub startup_swap_recovered: bool,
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
    /// How many runs the active suite has in total — the reference suite is
    /// always three, an A/B suite is the session's repetition count. The
    /// wire's "scene X of Y" needs it (the queue only holds what's LEFT).
    /// Set when the suite is queued, kept while it runs, cleared when it
    /// ends or is cancelled.
    pub suite_total: usize,
    /// The A/B session the active suite belongs to, when it's an A/B suite
    /// ("Run N×") rather than the reference suite. On completion the verdict
    /// for this session is computed and notified instead of the
    /// reference-suite line. Cleared when the suite ends or is cancelled.
    pub ab_suite_test_id: Option<String>,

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
    /// `true` once [`crate::commands::set_driver_label`] has stamped a
    /// user-typed label — from then on a hardware re-probe (adapter switch
    /// via [`Self::refresh_hardware`]-driven commands, or an App-settings
    /// save) must leave [`Self::driver_label`] alone instead of overwriting
    /// the manual value with its own WMI lookup. `false` means the label is
    /// still auto-detected (the common case, including right after
    /// [`Self::new`]'s startup probe) and free to refresh.
    pub driver_label_is_manual: bool,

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

    /// Cached copy of every persisted regression watch, newest first —
    /// mirrors `ab_tests`: read from disk once at startup and refreshed
    /// explicitly by [`Self::refresh_watches`] after a save or delete,
    /// instead of `commands::snapshot` re-reading the whole `watches`
    /// folder on *every* command dispatch.
    pub watches: Vec<Watch>,
    /// How many watch folders had an unreadable/unparseable `watch.json`
    /// at the last refresh — mirrors `watches`.
    pub watches_unreadable: usize,

    pub settings_values: settings_ini::Values,
    pub settings_pending: settings_ini::Values,
    pub settings_path: Option<PathBuf>,

    /// Cached result of the bounded game scan (see [`crate::game_scan`]):
    /// whether the game executable was found on disk. Computed once at
    /// startup and refreshed on user actions that change the layer in effect
    /// or its roots — never re-probed on the telemetry tick, so the 20 Hz path
    /// stays free of filesystem probing. The onboarding "game found" step
    /// reads this.
    pub game_scan: Option<game_scan::GameHit>,

    pub message: Option<(String, MessageKind, Instant)>,
}

impl App {
    // `new()` runs real startup work (config load, GPU probe, monitor and
    // store setup), so a `Default` impl would be misleading — allow the lint.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let (mut config, config_warning) = AppConfig::load();
        // Auto-pick the GPU to probe (Wave 3): with the toggle on and no
        // explicit choice yet (index 0 is the default), probe the largest-VRAM
        // adapter so multi-GPU laptops measure the discrete card instead of
        // the iGPU. A stored non-zero index is the user's explicit choice and
        // wins over the auto-pick. The pick is written back into the runtime
        // config — the UI shows it and the next settings save persists it —
        // but nothing is written to disk at startup.
        if config.auto_detect_vram_adapter
            && config.vram_adapter_index == 0
            && let Some(best) = dxgi_vram::largest_vram_adapter()
        {
            config.vram_adapter_index = best;
        }
        let hardware = hardware::probe(config.vram_adapter_index);
        let mut monitor = metrics::Monitor::new(
            config.target_exe.clone(),
            config
                .active_runner()
                .map(|r| r.caption_marker())
                .unwrap_or(Runner::Vodka.caption_marker()),
        );
        monitor.set_vram_adapter(config.vram_adapter_index);
        // PresentMon auto-locate (Wave 3): no path configured yet → search
        // PATH and the common install dirs. Best-effort; a miss just leaves
        // frame timing on the layer's summary line. Same as the adapter pick:
        // written back into the runtime config (the UI shows it, the next
        // save persists it), never to disk at startup.
        if config.presentmon_exe.is_none() {
            config.presentmon_exe = presentmon::find_presentmon();
        }
        monitor.set_presentmon(
            config.presentmon_exe.clone(),
            config.presentmon_template.clone(),
        );

        let input = input_macro::Engine::new();
        // Sweep `-DataRoot` throwaway copies a crashed/killed previous session
        // left behind under the OS temp dir (see
        // `launch::sweep_orphaned_data_roots`'s doc comment) — the Job 2 half
        // of the relaunch-lock audit, alongside `recover_pending_swaps`'
        // marker-based recovery below for the other two layers' mechanism.
        // Best-effort and silent beyond the error log: a person never asked
        // for this folder, so there's nothing for them to act on.
        let swept = crate::launch::sweep_orphaned_data_roots();
        if !swept.is_empty() {
            eprintln!(
                "app: removed {} orphaned -DataRoot copy folder(s) left by a previous session: {}",
                swept.len(),
                swept
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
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
        let watch_store = WatchStore::new(config.output_dir_abs().join("watches"));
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
        let (watches, watches_unreadable) = watch_store.list_with_failures();
        if watches_unreadable > 0 {
            startup_warnings.push(format!(
                "{watches_unreadable} saved watch(es) couldn't be read (a corrupt watch.json) and are missing."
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

        // Driver version: read once at startup through WMI (best-effort —
        // a failed query just leaves the label empty). Runtime-only; the
        // next settings save persists it like any other field.
        let driver_label = wmi::driver_version_label(&hardware.gpu_name);
        // Bounded game scan: find the game exe on disk once at startup, and
        // probe near it for any layer root still unset (the find sticks, like
        // the root autodetect `AppConfig::load` already ran). Cached for the
        // onboarding "game found" step; never re-probed on the telemetry tick.
        let game_scan = game_scan::startup_scan(&mut config);
        let mut app = Self {
            config,
            monitor,
            input,
            hardware,
            run_store,
            ab_store,
            watch_store,
            active_run: None,
            pending_creator_run: None,
            relaunch_transition_in_flight: false,
            startup_swap_recovered: false,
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
            suite_total: 0,
            ab_suite_test_id: None,
            hud_enabled: false,
            plugin_overlay_on: false,
            plugin_install_in_flight: false,
            build_label: String::new(),
            driver_label,
            driver_label_is_manual: false,
            history,
            ab_tests,
            ab_tests_unreadable,
            watches,
            watches_unreadable,
            settings_values: settings_values.clone(),
            settings_pending: settings_values,
            settings_path,
            game_scan,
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
        let text = text.into();
        // Every non-Info message also lands in the error log: the toast is
        // ephemeral (the telemetry thread expires the slot after a few
        // seconds), the log is durable. Info confirmations are not logged —
        // only things that went wrong or are degraded.
        match kind {
            MessageKind::Warn => {
                crate::error_log::record(crate::error_log::LogLevel::Warn, "app", &text);
            }
            MessageKind::Error => {
                crate::error_log::record(crate::error_log::LogLevel::Error, "app", &text);
            }
            MessageKind::Info => {}
        }
        self.message = Some((text, kind, Instant::now()));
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

    /// Re-reads the `watches` folder and replaces the cached `watches`/
    /// `watches_unreadable` — call after anything that adds or removes a
    /// watch (`set_baseline_inner`, `delete_baseline_inner`). Nothing else
    /// changes the on-disk set, so no other command needs to call this.
    pub fn refresh_watches(&mut self) {
        let (watches, failed) = self.watch_store.list_with_failures();
        self.watches = watches;
        self.watches_unreadable = failed;
    }

    /// Re-runs the bounded game scan and replaces the cached result — call
    /// after anything that changes the layer in effect or its roots (a runner
    /// pick, a settings save), so the onboarding "game found" step stays
    /// truthful. This is the cache-only half of [`crate::game_scan::scan`]:
    /// it does NOT write newly-found roots back into the config (that is the
    /// startup [`crate::game_scan::startup_scan`]'s job), so a root the person
    /// deliberately cleared is never silently re-filled behind their back.
    /// Bounded probing only — never called on the telemetry tick.
    pub fn refresh_game_scan(&mut self) {
        self.game_scan = game_scan::scan(&self.config);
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

        // A scene-layer relaunch already in flight owns the settings file (or
        // the throwaway copy) and the watcher; starting another run now would
        // measure under the wrong label. Let it finish (close the game) first.
        if self.pending_creator_run.is_some() || self.relaunch_transition_in_flight {
            self.notify(
                "A scene-layer relaunch is still in flight — close the game (or let the run finish) before starting another one.",
                MessageKind::Warn,
            );
            return;
        }

        let active = self.config.active_runner();
        // The layer this scene was recorded on (the scene dictates the layer):
        // `created_on` when present, else the picture's layer for legacy
        // scenes, else `None` (no signal — run against the layer in effect).
        let scene_layer = scene.layer();
        // The picture only applies when it was captured on the scene's own
        // layer — settings map 1:1 onto the same layer only (see
        // [`crate::input_macro::CreatorSettings`]).
        let picture =
            scene_layer.and_then(|l| scene.creator_settings.clone().filter(|c| c.runner == l));
        // Relaunch when the scene names a layer other than the one in effect,
        // or carries a picture for the layer in effect (the creator flow).
        let relaunch = scene_layer.is_some() && (picture.is_some() || scene_layer != active);

        if relaunch {
            let layer = scene_layer.expect("relaunch implies a scene layer");
            let Some(root) = self.resolve_layer_root(layer) else {
                let name = layer.display_name();
                self.notify(
                    format!(
                        "Scene \"{}\" was recorded on {}, which isn't set up here — point ViceBench at your {} folder in App settings → Paths to run it.",
                        scene.name, name, name
                    ),
                    MessageKind::Error,
                );
                return;
            };
            // A relaunch leaves the A/B session's pinned environment (and, for
            // a picture run, the pinned settings), so it's refused rather than
            // silently unfair.
            if self.active_ab.is_some() {
                self.notify(
                    "A/B session pins the environment for a fair comparison — a scene-layer relaunch would change it mid-session. Stop the A/B session first.",
                    MessageKind::Error,
                );
                return;
            }
            self.begin_layer_run(scene, layer, root, picture, active != Some(layer));
            return;
        }

        // No relaunch: run against the layer in effect, as before.
        if !self.monitor.is_attached() {
            let layer = active.map(|r| r.display_name()).unwrap_or("'coming soon'");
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
            match self.ab_store.load_result(&ab.test_id) {
                Ok(None) => {
                    // The session was deleted out from under us — drop the tag
                    // so the run proceeds unattributed instead of failing forever.
                    self.active_ab = None;
                    self.notify(
                        format!("A/B session {} no longer exists — its tag was cleared; this run won't be attributed.", ab.test_id),
                        MessageKind::Warn,
                    );
                }
                Err(e) => {
                    // The session exists but its ab.json is unreadable/corrupt.
                    // Same graceful drop as a deletion (the run proceeds
                    // unattributed), but the toast says what's actually wrong
                    // instead of claiming the session is gone.
                    self.active_ab = None;
                    self.notify(
                        format!("{e} — its tag was cleared; this run won't be attributed."),
                        MessageKind::Warn,
                    );
                }
                Ok(Some(test)) => {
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
            ran_with_creator_settings: false,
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

    // ── Scene-layer relaunch ──────────────────────────────────────────────
    //
    // A scene dictates the layer it was recorded on (see
    // [`crate::input_macro::Macro::layer`]). When that layer isn't the one in
    // effect — or the scene carries the creator's captured settings picture —
    // the run is 1:1: ViceBench launches that layer itself (applying the
    // picture when present), watches its own process, then restores the
    // runner's own settings and the watcher the moment the game exits — never
    // keeping the creator's values or leaving the watcher pointed elsewhere.
    // The lifecycle is driven from [`App::poll_monitor`] (the telemetry loop's
    // 20 Hz tick): wait for the game to close, apply + relaunch, wait for
    // attach, start the run, and restore on exit. See [`PendingCreatorRun`] /
    // [`CreatorRunPhase`].

    /// Resolves the scene layer's install folder, giving it one auto-detect try
    /// when it's still unset (so a freshly-installed layer just works instead of
    /// demanding a browse). `None` when the layer isn't installed / its root is
    /// unset — the caller refuses the run and points the person at App settings
    /// → Paths.
    fn resolve_layer_root(&mut self, layer: Runner) -> Option<PathBuf> {
        if let Some(root) = self.config.root_for(layer) {
            return Some(root.to_path_buf());
        }
        let found = layer.autodetect_root()?;
        self.config.set_root(layer, found.clone());
        // Best-effort persist: the root is in memory for this run either way,
        // but a failed save means the find won't stick across restarts.
        if let Err(e) = self.config.save() {
            self.notify(
                format!(
                    "Found {}'s folder at {} but couldn't save it: {e}",
                    layer.display_name(),
                    found.display()
                ),
                MessageKind::Warn,
            );
        }
        Some(found)
    }

    /// Begins a scene-layer run: arms the `WaitGameClose` phase and returns —
    /// cheap and lock-safe either way. If a game is still running, the person
    /// is asked to close it (ViceBench never closes it itself); if it's
    /// already closed, the phase is armed silently and the very next relaunch
    /// tick ([`Self::take_relaunch_transition`] / [`relaunch`]) sees
    /// `WaitGameClose` with nothing to wait for and proceeds straight to the
    /// apply + relaunch, UNLOCKED — same as the "ask to close it, then it
    /// exits" path converges on. This used to call straight into
    /// `apply_and_relaunch` here when the game was already closed, which ran
    /// the data-root copy / settings swap and the process spawn synchronously
    /// inside whatever lock hold reached `start_benchmark` (H-Critical of the
    /// relaunch-lock audit); unifying both cases onto the poll-driven path
    /// means `start_benchmark` itself never does slow I/O. `watcher_switch` is
    /// true when the scene's layer differs from the active pick, so the
    /// process watcher must be pointed at the scene layer's exe + caption
    /// marker for the run and restored afterwards — decided fresh at the
    /// actual relaunch (the pick may change while this phase waits), so it's
    /// not threaded through here.
    fn begin_layer_run(
        &mut self,
        scene: input_macro::Macro,
        runner: Runner,
        root: PathBuf,
        creator: Option<input_macro::CreatorSettings>,
        _watcher_switch: bool,
    ) {
        let currently_attached = self.monitor.is_attached();
        // Only needed for the "still running" notify below; grabbed before
        // `scene` moves into the pending record so that doesn't need a full
        // clone (it can carry a long recorded-input list).
        let scene_name = scene.name.clone();
        self.pending_creator_run = Some(PendingCreatorRun {
            scene,
            runner,
            root,
            creator,
            phase: CreatorRunPhase::WaitGameClose,
            applied_ini: None,
            data_root: None,
            restore_armed: false,
            // Not switched yet — the relaunch (driven from poll) decides and
            // records it, since the pick may still change while this waits.
            watcher_switched: false,
        });
        if currently_attached {
            // A game is running: ask the user to close it; the relaunch
            // happens once it's gone. The running game is the layer in
            // effect (that's what the watcher points at), which may differ
            // from the scene's.
            let running = self.config.active_runner().unwrap_or(runner);
            self.notify(
                format!(
                    "Close {} — ViceBench will relaunch {} for \"{}\" as soon as it exits.",
                    running.display_name(),
                    runner.display_name(),
                    scene_name
                ),
                MessageKind::Info,
            );
        }
        // Already closed: silent — the relaunch tick's own "Relaunching..."
        // notify (see `commit_relaunch_outcome`) is the one true toast, same
        // as it already was for the "game exits" path.
    }

    /// Locked, cheap: decides whether a relaunch-lifecycle phase transition is
    /// due this tick, and if so takes `pending_creator_run` (and whatever else
    /// the unlocked step needs) out of `self` so the caller can do the slow
    /// I/O — [`relaunch::apply_relaunch_transition`]'s data-root copy / settings
    /// swap / process spawn, `capture_effective`'s settings-in-effect read, or
    /// the restore-on-exit's remove/rename — with the global lock RELEASED.
    /// `None` when nothing is due this tick (still attached in
    /// `WaitGameClose`, not yet attached in `WaitAttach`, no restore armed yet
    /// in `Running`, or no relaunch pending at all) — `pending_creator_run` is
    /// left untouched then. Sets `relaunch_transition_in_flight` so
    /// `start_benchmark`'s re-entry guard still refuses a second run while the
    /// record is briefly absent for the unlocked step; the matching
    /// [`Self::commit_relaunch_outcome`] clears it and puts a result back.
    pub fn take_relaunch_transition(&mut self) -> Option<relaunch::RelaunchTransition> {
        let phase = self.pending_creator_run.as_ref()?.phase;
        let attached = self.monitor.is_attached();
        let transition = match phase {
            CreatorRunPhase::WaitGameClose => {
                if attached {
                    return None; // still running; wait for the user to close it
                }
                let pending = self.pending_creator_run.take()?;
                let PendingCreatorRun {
                    scene,
                    runner,
                    root,
                    creator,
                    ..
                } = pending;
                // Whether the watcher must be pointed at the scene's layer is
                // decided HERE, not at Start: the pick may have changed while
                // the game was closing, and the watcher follows the pick.
                let watcher_switch = self.config.active_runner() != Some(runner);
                relaunch::RelaunchTransition::Relaunch {
                    scene,
                    runner,
                    root,
                    creator,
                    watcher_switch,
                    settings_ini_override: self.config.settings_ini_override.clone(),
                }
            }
            CreatorRunPhase::WaitAttach => {
                if !attached {
                    // Not up yet (slow launch, or a failed one) — never treated
                    // as "the game exited": restore only arms after the first
                    // attach.
                    return None;
                }
                let pending = self.pending_creator_run.take()?;
                relaunch::RelaunchTransition::CompleteStart { pending }
            }
            CreatorRunPhase::Running => {
                if attached
                    || !self
                        .pending_creator_run
                        .as_ref()
                        .is_some_and(|p| p.restore_armed)
                {
                    return None;
                }
                // The game exited: restore the runner's settings and the watcher.
                let pending = self.pending_creator_run.take()?;
                relaunch::RelaunchTransition::Restore { pending }
            }
        };
        self.relaunch_transition_in_flight = true;
        Some(transition)
    }

    /// Locked: applies the outcome [`relaunch::apply_relaunch_transition`]
    /// (run UNLOCKED, in between) handed back — sets the new pending
    /// record/phase, updates the watcher, starts the run when the relaunched
    /// game just attached, and notifies. Clears
    /// `relaunch_transition_in_flight`. Mirrors [`Self::checkpoint_finish`]'s
    /// role for the checkpoint round-trip.
    pub fn commit_relaunch_outcome(&mut self, outcome: relaunch::RelaunchOutcome) {
        self.relaunch_transition_in_flight = false;
        match outcome {
            relaunch::RelaunchOutcome::Relaunched {
                pending,
                watcher_switch,
            } => {
                // Point the watcher at the scene layer's exe + caption marker
                // for the run (only when it differs from the active pick), so
                // attach/detach and frame timing track the layer actually
                // being benchmarked.
                if watcher_switch {
                    self.monitor
                        .set_exe_name(pending.runner.default_target_exe());
                    self.monitor
                        .set_caption_marker(pending.runner.caption_marker());
                }
                let scene_name = pending.scene.name.clone();
                let runner = pending.runner;
                self.pending_creator_run = Some(pending);
                self.notify(
                    format!(
                        "Relaunching {} for \"{}\" — the run starts as soon as the game is detected.",
                        runner.display_name(),
                        scene_name
                    ),
                    MessageKind::Info,
                );
            }
            relaunch::RelaunchOutcome::RelaunchFailed {
                message,
                watcher_switch,
            } => {
                // Whatever was applied before the failure was already undone
                // unlocked (see `relaunch::apply_relaunch_transition`); only
                // the watcher — an `App`-owned field — is this caller's job,
                // and only if it was actually switched before the failure.
                if watcher_switch {
                    self.restore_watcher();
                }
                self.notify(message, MessageKind::Error);
            }
            relaunch::RelaunchOutcome::CompleteStartReady {
                pending,
                effective_settings,
            } => {
                self.finish_complete_layer_start(pending, effective_settings);
            }
            relaunch::RelaunchOutcome::Restored { pending, warn } => {
                // Same "last write wins" message-slot behavior the old
                // monolithic `poll_creator_relaunch` had: a restore failure's
                // warn/error is overwritten by the unconditional "Run ended"
                // below — the slot is one-shot by design (see the module
                // docs), not a log; `notify` still durably logs non-Info
                // messages either way.
                if let Some((text, kind)) = warn {
                    self.notify(text, kind);
                }
                if pending.watcher_switched {
                    self.restore_watcher();
                }
                let detail = if pending.creator.is_some() {
                    match pending.runner {
                        Runner::LarpMoreBetter => "the temporary settings copy was removed.",
                        Runner::Vodka | Runner::LarpCity => "your settings.ini was restored.",
                    }
                } else {
                    "the layer in effect was restored."
                };
                self.notify(format!("Run ended — {detail}"), MessageKind::Info);
            }
        }
    }

    /// The locked second half of [`relaunch::RelaunchOutcome::CompleteStartReady`]:
    /// replays the scene (spawning the playback thread — not slow I/O, so this
    /// stays locked, same as every other Start path) and, on success, builds
    /// the active run from the settings-in-effect [`relaunch::apply_relaunch_transition`]
    /// already captured unlocked. On a playback failure the pending record
    /// stays (restore armed) so the runner's settings and the watcher still
    /// come back when the game exits — mirrors the old `complete_layer_start`
    /// exactly, just fed a pre-computed `effective_settings` instead of
    /// capturing it here under the lock.
    fn finish_complete_layer_start(
        &mut self,
        pending: PendingCreatorRun,
        effective_settings: Result<EffectiveSettings, String>,
    ) {
        let PendingCreatorRun {
            scene,
            runner,
            root,
            creator,
            applied_ini,
            data_root,
            watcher_switched,
            ..
        } = pending;

        // Replay the scene now that the relaunched game is detected — the
        // benchmark measures the scripted drive, not idle gameplay. The window
        // is still loading (the process only just came up), so the handle is
        // usually None here; these layers take focus on launch and the pre-roll
        // gives the window a moment to settle before the first event.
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
            // Playback couldn't start, but the game is already running. Don't
            // measure a run that would never receive any input; keep the
            // pending record (restore armed) so the runner's settings and the
            // watcher still come back when the game exits.
            self.notify(
                format!("Could not start playback: {e:#}"),
                MessageKind::Error,
            );
            self.pending_creator_run = Some(PendingCreatorRun {
                scene,
                runner,
                root,
                creator,
                phase: CreatorRunPhase::Running,
                applied_ini,
                data_root,
                restore_armed: true,
                watcher_switched,
            });
            return;
        }

        let effective_settings = match effective_settings {
            Ok(eff) => Some(eff),
            Err(e) => {
                self.notify(
                    format!("Could not capture the settings in effect for reproducibility: {e:#}"),
                    MessageKind::Warn,
                );
                None
            }
        };

        self.active_run = Some(ActiveRun {
            scene_name: scene.name.clone(),
            scene_starting_checkpoint: scene.starting_checkpoint.clone(),
            scene_requires_mods: scene.requires_mods.clone(),
            scene_macro_hash: scene.content_hash(),
            runner: Some(runner),
            effective_settings,
            ran_with_creator_settings: creator.is_some(),
            started_at: Instant::now(),
            target_duration,
            samples: Vec::new(),
            hitches: Vec::new(),
            hitch_detector: metrics::HitchDetector::new(
                self.config.hitch_floor_ms,
                self.config.hitch_multiplier,
            ),
        });

        // Keep the pending record (Running phase, restore armed) so the exit
        // hook restores the runner's settings and the watcher when the game
        // exits.
        let ran_with_creator = creator.is_some();
        self.pending_creator_run = Some(PendingCreatorRun {
            scene,
            runner,
            root,
            creator,
            phase: CreatorRunPhase::Running,
            applied_ini,
            data_root,
            restore_armed: true,
            watcher_switched,
        });
        self.notify(
            if ran_with_creator {
                "Benchmark started (creator's settings applied)."
            } else {
                "Benchmark started."
            },
            MessageKind::Info,
        );
    }

    /// Convenience, fully-synchronous wrapper around
    /// [`Self::take_relaunch_transition`] / [`relaunch::apply_relaunch_transition`]
    /// / [`Self::commit_relaunch_outcome`] — exactly equivalent to calling the
    /// three in order with nothing else touching `self` in between, which is
    /// what direct `App`-level tests (no `Mutex` in sight, so there's no lock
    /// to hold) do implicitly by calling this. The telemetry thread (the only
    /// place a real `Mutex<App>` is involved) does NOT call this — it calls
    /// the three steps itself with the lock released across the middle one,
    /// which is the actual fix (see `crate::telemetry`).
    pub fn poll_creator_relaunch(&mut self) {
        if let Some(transition) = self.take_relaunch_transition() {
            let outcome = relaunch::apply_relaunch_transition(transition);
            self.commit_relaunch_outcome(outcome);
        }
    }

    /// Escape hatch for a scene-layer relaunch that hasn't produced a run yet —
    /// the manual counterpart of [`App::cancel_suite`]'s relaunch handling.
    /// Without it, a relaunch that never attaches (a failed or abandoned
    /// launch) wedges the app: the settings stay swapped, the watcher stays
    /// switched, Start stays refused, and the only escape is a restart.
    /// WaitGameClose hasn't applied anything yet, so the record is simply
    /// dropped and nothing changes; WaitAttach keeps the record so the
    /// runner's settings and the watcher still come back when the game exits
    /// (or immediately, on the next poll, if it never attaches), with the run
    /// start suppressed. The game itself is never closed by ViceBench.
    pub fn cancel_relaunch(&mut self) {
        match self.pending_creator_run.as_ref().map(|p| p.phase) {
            Some(CreatorRunPhase::WaitGameClose) => {
                self.pending_creator_run = None;
                self.notify(
                    "Relaunch cancelled — the game is still running; nothing was changed.",
                    MessageKind::Info,
                );
            }
            Some(CreatorRunPhase::WaitAttach) => {
                if let Some(p) = self.pending_creator_run.as_mut() {
                    p.phase = CreatorRunPhase::Running;
                    p.restore_armed = true;
                }
                self.notify(
                    "Relaunch cancelled — the run won't start; your settings come back when the game exits.",
                    MessageKind::Info,
                );
            }
            _ => {
                self.notify("No relaunch in progress.", MessageKind::Warn);
            }
        }
    }

    /// Locked, cheap: decides whether the one-shot startup crash recovery
    /// (a previous run died between a settings swap and its restore, leaving a
    /// marker in flight) is due, and if so claims it (`startup_swap_recovered`,
    /// so it can never fire twice) and returns the per-layer settings.ini paths
    /// to check — the actual read/write ([`crate::settings_apply::recover_pending_swap`])
    /// is real file I/O, so the caller does it UNLOCKED via
    /// [`relaunch::apply_swap_recovery`] and commits the result via
    /// [`Self::commit_swap_recovery`]. Deferred while the game process is still
    /// live — restoring then would let the game overwrite the backup when it
    /// exits — and skipped while a creator-settings relaunch has its own swap
    /// in flight: that marker belongs to the live run, not to a crash.
    pub fn take_swap_recovery_sites(&mut self) -> Option<Vec<relaunch::SwapRecoverySite>> {
        if self.startup_swap_recovered
            || self.monitor.is_attached()
            || self
                .pending_creator_run
                .as_ref()
                .is_some_and(|p| p.applied_ini.is_some())
        {
            return None;
        }
        self.startup_swap_recovered = true;
        Some(
            [Runner::Vodka, Runner::LarpMoreBetter, Runner::LarpCity]
                .into_iter()
                .filter_map(|runner| {
                    self.settings_ini_for(runner)
                        .map(|ini| relaunch::SwapRecoverySite { runner, ini })
                })
                .collect(),
        )
    }

    /// Locked: notifies the outcome of [`relaunch::apply_swap_recovery`] (run
    /// UNLOCKED) for each site [`Self::take_swap_recovery_sites`] handed out.
    pub fn commit_swap_recovery(&mut self, results: Vec<relaunch::SwapRecoveryResult>) {
        for result in results {
            match result.outcome {
                Ok(true) => self.notify(
                    format!(
                        "Restored {}'s settings.ini — a previous run didn't finish restoring it.",
                        result.runner.display_name()
                    ),
                    MessageKind::Warn,
                ),
                Ok(false) => {}
                Err(e) => self.notify(
                    format!(
                        "Couldn't restore {}'s settings.ini after an interrupted run: {e}",
                        result.runner.display_name()
                    ),
                    MessageKind::Error,
                ),
            }
        }
    }

    /// Points the process watcher back at the layer in effect (after a
    /// scene-layer run swapped it to the scene's layer). The watched exe name
    /// is the config's (synced to the layer in effect); the caption marker
    /// follows the active runner, mirroring [`App::new`].
    fn restore_watcher(&mut self) {
        let marker = self
            .config
            .active_runner()
            .map(|r| r.caption_marker())
            .unwrap_or(Runner::Vodka.caption_marker());
        self.monitor.set_exe_name(self.config.target_exe.clone());
        self.monitor.set_caption_marker(marker);
    }

    /// The resolved `settings.ini` for `runner`, if its install root is set and
    /// the path resolves. Owned result so no borrow of `self` spans a notify.
    fn settings_ini_for(&self, runner: Runner) -> Option<PathBuf> {
        let root = match runner {
            Runner::Vodka => self.config.vodka_root.as_ref(),
            Runner::LarpMoreBetter => self.config.larp_more_better_root.as_ref(),
            Runner::LarpCity => self.config.larp_root.as_ref(),
        }?;
        runner.resolve_settings_ini(root)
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
        // A creator-settings run ends with the game process exiting, which
        // drives the restore in [`App::poll_monitor`]; a manual stop here
        // still has the game running, so the restore record must stay armed
        // until that exit. Nothing to undo on the stop itself.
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
            ran_with_creator_settings: run.ran_with_creator_settings,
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
    /// `history` is the post-save rescan the caller did OFF the lock (the
    /// rescan is O(every saved run) and grows unboundedly, so it must not run
    /// under this lock — same split as `delete_run_inner`); `Some` iff the save
    /// succeeded. The A/B verdict in the suite advance reads the cached
    /// History, so the rescan must land before the advance — both happen here,
    /// in this one hold, in order. The suite only advances when nothing else
    /// took the run slot during the unlocked save; a manual Start that slipped
    /// in would otherwise get a second scene started on top of it.
    pub fn publish_run_save(
        &mut self,
        record: RunRecord,
        result: Result<PathBuf, String>,
        history: Option<(Vec<RunRecord>, usize)>,
    ) {
        match result {
            Ok(dir) => {
                self.notify(format!("Run saved to {}", dir.display()), MessageKind::Info);
                self.last_finished_run = Some(record);
                if let Some((records, failed)) = history {
                    self.publish_history(records, failed);
                }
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

    /// Locked half of [`Self::poll_monitor`]: polls the monitor, surfaces the
    /// PresentMon/VRAM one-shot warnings, and extracts whatever relaunch-
    /// lifecycle I/O is due this tick ([`Self::take_swap_recovery_sites`] /
    /// [`Self::take_relaunch_transition`]) WITHOUT performing it — that's real
    /// file I/O or a process spawn, so the caller does it UNLOCKED (see
    /// [`relaunch::apply_swap_recovery`] / [`relaunch::apply_relaunch_transition`])
    /// and commits the result via [`Self::poll_monitor_commit`]. Split out so
    /// the telemetry thread (see `crate::telemetry`) can release the global
    /// lock across that unlocked window; [`Self::poll_monitor`] itself just
    /// calls this, then the unlocked step, then the commit, back to back, for
    /// direct `App`-level callers (tests — there's no `Mutex` in sight there,
    /// so there's no lock to hold open in the first place).
    pub fn poll_monitor_extract(&mut self) -> PollExtract {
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
        let swap_sites = self.take_swap_recovery_sites();
        let transition = self.take_relaunch_transition();
        PollExtract {
            rows,
            swap_sites,
            transition,
        }
    }

    /// Locked half 2 of [`Self::poll_monitor`]: applies the (unlocked) swap-
    /// recovery and relaunch-transition results — in that order, matching the
    /// original monolithic `poll_monitor`'s call order exactly, since a
    /// relaunch transition can start a run this same tick's rows must still
    /// reach — then ingests the rows into whatever `active_run` is current
    /// and auto-stops it when the target duration is reached.
    pub fn poll_monitor_commit(
        &mut self,
        rows: Vec<Snapshot>,
        swap_results: Option<Vec<relaunch::SwapRecoveryResult>>,
        relaunch_outcome: Option<relaunch::RelaunchOutcome>,
    ) -> Option<PendingRunSave> {
        if let Some(results) = swap_results {
            self.commit_swap_recovery(results);
        }
        if let Some(outcome) = relaunch_outcome {
            self.commit_relaunch_outcome(outcome);
        }
        let mut pending = None;
        if let Some(run) = &mut self.active_run {
            run.ingest(rows);
            if run.is_finished() {
                pending = self.stop_benchmark(true);
            }
        }
        pending
    }

    /// Polls the monitor once and feeds whatever it produced into the
    /// active run (auto-stopping it when the target duration is reached).
    /// Returns the rows this poll produced, so the telemetry thread can
    /// stream them to the frontend even while no run is active, plus — when
    /// the auto-stop finished a run — the [`PendingRunSave`] the caller
    /// completes OFF the lock and publishes via [`App::publish_run_save`].
    ///
    /// A fully-synchronous convenience wrapper around
    /// [`Self::poll_monitor_extract`] / the relaunch module's unlocked apply
    /// functions / [`Self::poll_monitor_commit`] — see
    /// [`Self::poll_creator_relaunch`]'s doc comment for why that's safe to do
    /// here (direct `App`-level callers) but not in the telemetry thread.
    pub fn poll_monitor(&mut self) -> (Vec<Snapshot>, Option<PendingRunSave>) {
        let PollExtract {
            rows,
            swap_sites,
            transition,
        } = self.poll_monitor_extract();
        let swap_results = swap_sites.map(relaunch::apply_swap_recovery);
        let relaunch_outcome = transition.map(relaunch::apply_relaunch_transition);
        let pending = self.poll_monitor_commit(rows.clone(), swap_results, relaunch_outcome);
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

/// A minimal `App` for exercising the checkpoint epoch counter without
/// `App::new`'s startup side effects (config load, hardware probe). The
/// input engine still spawns its listener thread — the only way to get an
/// `Engine` — which is harmless in a test binary: it never records (the
/// recording flag stays false) and dies with the process.
///
/// Shared test builder: `app::tests`, `app::lifecycle_tests`, and
/// `commands::tests` all build their hermetic `App` from this one (and from
/// `checkpointed_epoch_app` below), so a new `App` field is written in
/// exactly one place. `tests/rehearsal.rs` can't reuse it — an integration
/// test is a separate crate, where `#[cfg(test)]` items don't exist — so it
/// keeps its own field-by-field literal (compile-checked against `App`
/// either way).
#[cfg(test)]
pub(crate) fn epoch_app() -> App {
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
        watch_store: crate::watch::WatchStore::new(std::path::PathBuf::new()),
        active_run: None,
        pending_creator_run: None,
        relaunch_transition_in_flight: false,
        startup_swap_recovered: false,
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
        suite_total: 0,
        ab_suite_test_id: None,
        hud_enabled: false,
        plugin_overlay_on: false,
        plugin_install_in_flight: false,
        build_label: String::new(),
        driver_label: String::new(),
        driver_label_is_manual: false,
        history: Arc::new(Vec::new()),
        ab_tests: Vec::new(),
        ab_tests_unreadable: 0,
        watches: Vec::new(),
        watches_unreadable: 0,
        settings_values: crate::settings_ini::Values::new(),
        settings_pending: crate::settings_ini::Values::new(),
        settings_path: None,
        game_scan: None,
        message: None,
    }
}

/// `epoch_app` with a selected scene carrying a captured starting state
/// and a plugin folder configured — the minimum for `checkpoint_prepare`
/// to have something to attempt.
#[cfg(test)]
pub(crate) fn checkpointed_epoch_app() -> App {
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::settings_apply;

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

    /// With the global auto-confirm toggle on, a failed apply no longer waits
    /// on the manual gate: the settle window runs and the telemetry thread
    /// starts the run on its own once it expires (the person opted into
    /// skipping the gate).
    #[test]
    fn checkpoint_finish_arms_settle_on_a_failed_apply_when_auto_confirm_is_on() {
        let mut app = checkpointed_epoch_app();
        app.config.auto_confirm_checkpoint = true;
        let apply = app.checkpoint_prepare().unwrap();
        app.checkpoint_finish(apply.epoch, Err("plugin unreachable".into()));
        assert!(matches!(app.scene_state_auto_apply_result, Some(Err(_))));
        assert!(app.checkpoint_confirm_pending);
        assert!(app.checkpoint_settle_until.is_some());
    }

    /// The toggle also converges both nothing-to-attempt prepare paths onto
    /// the settle window: no captured scene state at all, and a captured state
    /// with no plugin folder configured to act on it. Either way the gate stays
    /// armed and the telemetry thread starts the run on its own.
    #[test]
    fn checkpoint_prepare_arms_settle_on_the_nothing_to_attempt_paths_when_auto_confirm_is_on() {
        // No captured scene state at all.
        let mut app = epoch_app();
        app.config.auto_confirm_checkpoint = true;
        let scene = crate::input_macro::Macro {
            starting_checkpoint: "Downtown".to_string(),
            ..Default::default()
        };
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
        app.selected_scene = Some(0);
        assert!(app.checkpoint_prepare().is_none());
        assert!(app.checkpoint_confirm_pending);
        assert!(app.checkpoint_settle_until.is_some());

        // A captured state but no plugin folder configured to act on it.
        let mut app = checkpointed_epoch_app();
        app.config.auto_confirm_checkpoint = true;
        app.config.vicehook_plugin_dir = None;
        assert!(app.checkpoint_prepare().is_none());
        assert!(app.checkpoint_confirm_pending);
        assert!(app.checkpoint_settle_until.is_some());
    }

    /// `checkpoint_prepare` resolves a name-authored weapon into the scene
    /// state's `weapon_hash` so the bare-plugin scene-state step gives it
    /// unchanged — no separate weapon step, no plugin-wire change.
    #[test]
    fn checkpoint_prepare_resolves_an_authored_weapon_name_into_the_scene_state() {
        let mut app = checkpointed_epoch_app();
        let expected = crate::weapon_catalog::resolve("Duke 1922").unwrap();
        app.scenes[0]
            .1
            .scene_state
            .get_or_insert_with(Default::default)
            .weapon_name = Some("Duke 1922".to_string());
        let apply = app.checkpoint_prepare().unwrap();
        assert_eq!(
            apply.scene_state.weapon_hash,
            Some(expected),
            "the name resolves into the scene state's weapon_hash"
        );
        assert!(apply.weapon_unavailable.is_none());
    }

    /// An unresolvable weapon name is carried as a reason (not silently
    /// skipped), and the scene state's `weapon_hash` stays `None` so nothing is
    /// given.
    #[test]
    fn checkpoint_prepare_reports_an_unresolvable_weapon_name() {
        let mut app = checkpointed_epoch_app();
        app.scenes[0]
            .1
            .scene_state
            .get_or_insert_with(Default::default)
            .weapon_name = Some("not_a_real_weapon_xyz".to_string());
        let apply = app.checkpoint_prepare().unwrap();
        assert!(apply.scene_state.weapon_hash.is_none());
        assert!(
            apply.weapon_unavailable.is_some(),
            "an unresolvable weapon name must be reported, not silently skipped"
        );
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

    // ── Creator-settings relaunch lifecycle ───────────────────────────────

    /// A scene carrying the creator's captured picture for `runner`.
    fn creator_scene(runner: Runner, values: &[(&str, &str)]) -> crate::input_macro::Macro {
        crate::input_macro::Macro {
            name: "Creator Scene".to_string(),
            creator_settings: Some(crate::input_macro::CreatorSettings {
                runner,
                values: values
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                registry: crate::run_record::RegistrySource {
                    kind: crate::run_record::RegistryKind::Vendored,
                    source_url: None,
                    fetched_at: None,
                },
                captured_at: "2026-12-19T12:00:00-05:00".to_string(),
            }),
            ..Default::default()
        }
    }

    /// Pins the vendored registry branch for tests that assert
    /// `effective_settings` values: `registry_update`'s own disk round-trip
    /// test writes a vodka override file, and a lazy load after that file
    /// exists would resolve these values against the override instead. No
    /// test calls `set_overrides` concurrently, so forcing the empty store is
    /// safe.
    fn force_vendored_registry() {
        crate::registry_update::set_overrides(crate::registry_update::OverrideStore::new());
    }

    /// The full VODKA lifecycle with the game already closed: apply + relaunch
    /// right away, the run starts on attach carrying the creator's picture, and
    /// the runner's settings.ini comes back the moment the game exits.
    #[test]
    fn creator_run_carries_the_full_relaunch_lifecycle() {
        force_vendored_registry();
        crate::launch::capture_spawns_begin();

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vodka");
        std::fs::create_dir_all(&root).unwrap();
        let ini = dir.path().join("settings.ini");
        std::fs::write(&ini, "hdr=off\r\nframe_rate=30\r\n").unwrap();

        let mut app = epoch_app();
        app.config.runner = Some(Runner::Vodka);
        app.config.vodka_root = Some(root.clone());
        app.config.settings_ini_override = Some(ini.clone());
        let scene = creator_scene(Runner::Vodka, &[("hdr", "on"), ("frame_rate", "60")]);
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
        app.selected_scene = Some(0);

        // Game closed: Start arms WaitGameClose (cheap, no I/O); the very next
        // relaunch tick sees it already closed and applies the creator's
        // picture + relaunches the layer.
        app.start_benchmark();
        app.poll_creator_relaunch();
        let pending = app.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
        assert_eq!(pending.applied_ini.as_deref(), Some(ini.as_path()));
        assert!(!pending.restore_armed);
        // The runner's file carries the creator's picture for the run, with the
        // backup and marker in flight beside it.
        assert_eq!(
            std::fs::read_to_string(&ini).unwrap(),
            "hdr=on\r\nframe_rate=60\r\n"
        );
        assert!(settings_apply::marker_path(&ini).exists());
        assert!(settings_apply::backup_path(&ini).exists());
        // The layer was relaunched with its own launcher (captured, not spawned).
        let spawns = crate::launch::capture_spawns_take();
        assert_eq!(spawns.len(), 1);
        assert_eq!(spawns[0].program, root.join("larp-launcher.exe"));
        assert_eq!(spawns[0].args, ["--play"]);

        // The relaunched game attaches: the run starts with the creator's picture.
        app.monitor.set_attached_for_test(true);
        app.poll_creator_relaunch();
        let run = app.active_run.as_ref().unwrap();
        assert!(run.ran_with_creator_settings);
        let eff = run.effective_settings.as_ref().unwrap();
        assert_eq!(eff.values["hdr"], "on");
        assert_eq!(eff.values["frame_rate"], "60");
        assert_eq!(
            eff.settings_ini_path.as_deref(),
            Some(ini.to_str().unwrap())
        );
        let pending = app.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::Running);
        assert!(pending.restore_armed);

        // The game exits: the runner's settings come back, marker and backup gone.
        app.monitor.set_attached_for_test(false);
        app.poll_creator_relaunch();
        assert!(app.pending_creator_run.is_none());
        assert_eq!(
            std::fs::read_to_string(&ini).unwrap(),
            "hdr=off\r\nframe_rate=30\r\n"
        );
        assert!(!settings_apply::marker_path(&ini).exists());
        assert!(!settings_apply::backup_path(&ini).exists());
    }

    /// larp-more-better runs from a throwaway `-DataRoot` copy: the copy carries
    /// the creator's picture and the runner's saves, the install is untouched,
    /// and the copy is removed when the game exits.
    #[test]
    fn creator_run_launches_larp_more_better_from_a_dataroot_copy() {
        force_vendored_registry();
        crate::launch::capture_spawns_begin();

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lmb");
        let title = root.join("data").join("abcd1234");
        std::fs::create_dir_all(title.join("saves")).unwrap();
        std::fs::write(title.join("settings.ini"), "hdr=off\r\n").unwrap();
        std::fs::write(title.join("saves").join("slot1.bin"), "save").unwrap();

        let mut app = epoch_app();
        app.config.runner = Some(Runner::LarpMoreBetter);
        app.config.larp_more_better_root = Some(root.clone());
        let scene = creator_scene(Runner::LarpMoreBetter, &[("hdr", "on")]);
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
        app.selected_scene = Some(0);

        app.start_benchmark();
        app.poll_creator_relaunch();
        let dest = app
            .pending_creator_run
            .as_ref()
            .unwrap()
            .data_root
            .clone()
            .unwrap();
        // The throwaway copy lives under the system temp dir: remove it even if
        // an assertion below fails, so a red test never leaves litter behind.
        struct CopyGuard(std::path::PathBuf);
        impl Drop for CopyGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = CopyGuard(dest.clone());

        // The copy carries the creator's picture and the runner's saves...
        assert_eq!(
            std::fs::read_to_string(dest.join("data").join("abcd1234").join("settings.ini"))
                .unwrap(),
            "hdr=on\r\n"
        );
        assert_eq!(
            std::fs::read_to_string(
                dest.join("data")
                    .join("abcd1234")
                    .join("saves")
                    .join("slot1.bin")
            )
            .unwrap(),
            "save"
        );
        // ...while the install is untouched.
        assert_eq!(
            std::fs::read_to_string(title.join("settings.ini")).unwrap(),
            "hdr=off\r\n"
        );

        // The launch carries -DataRoot pointing at the copy.
        let spawns = crate::launch::capture_spawns_take();
        assert_eq!(spawns.len(), 1);
        assert_eq!(
            spawns[0].program,
            std::path::PathBuf::from("powershell.exe")
        );
        assert!(spawns[0].args.contains(&"-DataRoot".to_string()));
        assert!(spawns[0].args.contains(&dest.display().to_string()));

        // The run starts on attach; the copy is removed when the game exits.
        app.monitor.set_attached_for_test(true);
        app.poll_creator_relaunch();
        assert!(app.active_run.as_ref().unwrap().ran_with_creator_settings);
        assert!(dest.exists());
        app.monitor.set_attached_for_test(false);
        app.poll_creator_relaunch();
        assert!(app.pending_creator_run.is_none());
        assert!(!dest.exists());
    }

    /// Regression for the relaunch-lock audit's Critical finding: the
    /// data-root copy (`settings_apply::prepare_data_root_copy` → `copy_tree`)
    /// used to run synchronously while the global `Mutex<App>` was held —
    /// driven straight out of `start_benchmark` when the game was already
    /// closed, or out of the telemetry thread's own lock acquisition every
    /// ~50 ms otherwise. This pins that the lock is free for the whole
    /// UNLOCKED window between `take_relaunch_transition` and
    /// `commit_relaunch_outcome` — the exact split the telemetry thread (see
    /// `crate::telemetry`) now uses — by polling the lock from a second
    /// thread WHILE a large data-root copy runs.
    ///
    /// Mirrors `commands::tests::save_settings_releases_the_lock_during_the_ini_write`
    /// / `..._delete_run_releases_the_lock_during_the_history_rescan` /
    /// `..._capture_vehicle_releases_the_lock_during_the_file_read`: a wide
    /// copy source (here, enough saved-game files to make the recursive copy
    /// take a perceptible moment) widens the unlocked window so the poller
    /// reliably observes the lock free mid-copy, even under the ~300-test
    /// parallel suite's scheduling noise.
    ///
    /// Before the fix the lock is held for the entire copy, so the poller can
    /// never acquire it and the count stays 0; the assertion fails. After the
    /// fix the lock is free during the copy, so the poller observes it and
    /// the count is >= 1.
    #[test]
    fn relaunch_releases_the_lock_during_the_data_root_copy() {
        use std::sync::Barrier;
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::time::Duration;

        force_vendored_registry();
        crate::launch::capture_spawns_begin();

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lmb");
        let title = root.join("data").join("abcd1234");
        std::fs::create_dir_all(&title).unwrap();
        // Enough saved-game files to widen the unlocked copy window — the
        // margin `save_settings_releases_the_lock_during_the_ini_write` uses
        // the same way, just with files instead of one big one (`copy_tree`
        // copies file-by-file).
        let filler = vec![0u8; 256 * 1024];
        for i in 0..80 {
            std::fs::write(title.join(format!("save{i}.bin")), &filler).unwrap();
        }

        let mut app = epoch_app();
        app.config.runner = Some(Runner::LarpMoreBetter);
        app.config.larp_more_better_root = Some(root.clone());
        let scene = creator_scene(Runner::LarpMoreBetter, &[("hdr", "on")]);
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
        app.selected_scene = Some(0);
        // Arms WaitGameClose — cheap, no I/O (the game isn't attached, so the
        // very next relaunch tick proceeds straight to the copy).
        app.start_benchmark();
        let app = Arc::new(Mutex::new(app));

        let stop = Arc::new(AtomicBool::new(false));
        let count = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(Barrier::new(2));
        let (stop2, count2, barrier2, app2) = (
            Arc::clone(&stop),
            Arc::clone(&count),
            Arc::clone(&barrier),
            Arc::clone(&app),
        );
        let poller = std::thread::spawn(move || {
            barrier2.wait();
            while !stop2.load(Ordering::SeqCst) {
                if app2.try_lock().is_ok() {
                    count2.fetch_add(1, Ordering::SeqCst);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        });

        barrier.wait();
        // The exact three-step split the telemetry thread uses: locked
        // extract, UNLOCKED apply (the poller should observe the lock free
        // somewhere in here), locked commit.
        let transition = {
            let mut guard = app.lock().unwrap();
            guard.take_relaunch_transition()
        }
        .expect("the game is already closed: a relaunch transition is due");
        let outcome = relaunch::apply_relaunch_transition(transition);
        {
            let mut guard = app.lock().unwrap();
            guard.commit_relaunch_outcome(outcome);
        }

        stop.store(true, Ordering::SeqCst);
        poller.join().unwrap();

        assert!(
            count.load(Ordering::SeqCst) >= 1,
            "the lock was never observed free during the data-root copy — it is \
             still held across the whole relaunch (the pre-fix behavior this \
             regression pins)"
        );
        let guard = app.lock().unwrap();
        let pending = guard.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
        let dest = pending.data_root.clone();
        assert!(dest.as_ref().is_some_and(|d| d.exists()));
        drop(guard);
        // The throwaway copy lives under the system temp dir: remove it so a
        // red test never leaves litter behind.
        if let Some(dest) = dest {
            let _ = std::fs::remove_dir_all(dest);
        }
    }

    /// A scene recorded on another layer dictates that layer: the run asks the
    /// person to close the game in effect, relaunches the scene's layer (watcher
    /// pointed at it), applies its picture, and restores the layer in effect —
    /// settings and watcher — the moment the game exits.
    #[test]
    fn a_scene_dictates_its_layer_and_relaunches_it() {
        force_vendored_registry();
        crate::launch::capture_spawns_begin();

        let dir = tempfile::tempdir().unwrap();
        let larp_root = dir.path().join("larp-city");
        std::fs::create_dir_all(&larp_root).unwrap();
        let vodka_root = dir.path().join("vodka");
        std::fs::create_dir_all(&vodka_root).unwrap();
        let ini = dir.path().join("settings.ini");
        std::fs::write(&ini, "hdr=off\r\n").unwrap();

        let mut app = epoch_app();
        app.config.runner = Some(Runner::LarpCity);
        app.config.larp_root = Some(larp_root);
        // The scene layer's root is set explicitly (no auto-detect needed).
        app.config.vodka_root = Some(vodka_root.clone());
        // The override keeps the settings path on one temp file for both layers.
        app.config.settings_ini_override = Some(ini.clone());
        // Recorded with VODKA's picture; LARPCity is in effect. No `created_on`
        // on this scene — the picture's layer is the fallback.
        let scene = creator_scene(Runner::Vodka, &[("hdr", "on")]);
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
        app.selected_scene = Some(0);
        // The layer in effect is running: the run waits for it to close.
        app.monitor.set_attached_for_test(true);

        app.start_benchmark();
        let (text, kind, _) = app.message.as_ref().unwrap();
        assert_eq!(*kind, MessageKind::Info);
        assert!(text.contains("Close LARPCity"), "{text}");
        assert!(text.contains("relaunch VODKA"), "{text}");
        let pending = app.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::WaitGameClose);
        assert!(!pending.watcher_switched);
        assert!(crate::launch::capture_spawns_take().is_empty());
        // `take` disarms the seam — re-arm it for the relaunch's spawn.
        crate::launch::capture_spawns_begin();

        // The game exits: the picture is applied, VODKA is relaunched, and the
        // watcher is pointed at VODKA's exe + caption marker for the run.
        app.monitor.set_attached_for_test(false);
        app.poll_creator_relaunch();
        let pending = app.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
        assert!(pending.watcher_switched);
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=on\r\n");
        let spawns = crate::launch::capture_spawns_take();
        assert_eq!(spawns.len(), 1);
        assert_eq!(spawns[0].program, vodka_root.join("larp-launcher.exe"));
        assert_eq!(spawns[0].args, ["--play"]);
        assert_eq!(app.monitor.exe_name(), Runner::Vodka.default_target_exe());
        assert_eq!(app.monitor.caption_marker(), Runner::Vodka.caption_marker());

        // The relaunched game attaches: the run starts with the creator's
        // picture, on the scene's layer.
        app.monitor.set_attached_for_test(true);
        app.poll_creator_relaunch();
        let run = app.active_run.as_ref().unwrap();
        assert!(run.ran_with_creator_settings);
        assert_eq!(run.runner, Some(Runner::Vodka));

        // The game exits: the layer in effect is restored — settings and watcher.
        app.monitor.set_attached_for_test(false);
        app.poll_creator_relaunch();
        assert!(app.pending_creator_run.is_none());
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
        assert_eq!(app.monitor.exe_name(), app.config.target_exe);
        assert_eq!(
            app.monitor.caption_marker(),
            Runner::LarpCity.caption_marker()
        );
    }

    /// Without an override, the picture lands in the *scene layer's* own
    /// settings.ini — not the layer in effect's — so a cross-layer run is 1:1
    /// even when the two layers resolve different paths. (Regression: the
    /// picture used to follow the active layer's resolution, landing in the
    /// wrong file — and restoring the wrong one.)
    #[test]
    fn a_cross_layer_picture_lands_in_the_scene_layers_own_settings() {
        force_vendored_registry();
        crate::launch::capture_spawns_begin();

        let dir = tempfile::tempdir().unwrap();
        // Hermetic: LARPCity's resolution falls back to the real
        // `%LOCALAPPDATA%` copy when no bundled file exists. Point it at an
        // empty temp folder so a regression can never touch the machine's
        // real settings file.
        crate::runner::set_localappdata_for_test(&dir.path().join("empty-localappdata"));
        let larp_root = dir.path().join("larp-city");
        std::fs::create_dir_all(&larp_root).unwrap();
        let vodka_root = dir.path().join("vodka");
        std::fs::create_dir_all(&vodka_root).unwrap();
        // VODKA's settings path comes from its launcher's own config:
        // <vodka_root>\game\data\<title-id>\settings.ini. No override — each
        // layer resolves its own file.
        let vodka_data = vodka_root.join("game").join("data");
        let config = serde_json::json!({ "paths": { "dataDir": vodka_data.to_str().unwrap() } });
        std::fs::write(
            vodka_root.join(crate::runner::contracts::LAUNCHER_CONFIG_JSON),
            serde_json::to_string(&config).unwrap(),
        )
        .unwrap();
        let vodka_ini = vodka_data
            .join(crate::config_snapshot::SETTINGS_SUBDIR)
            .join(crate::runner::contracts::SETTINGS_INI);

        let mut app = epoch_app();
        app.config.runner = Some(Runner::LarpCity);
        app.config.larp_root = Some(larp_root);
        // The scene layer's root is set explicitly (no auto-detect needed).
        app.config.vodka_root = Some(vodka_root.clone());
        // Recorded with VODKA's picture; LARPCity is in effect. No `created_on`
        // on this scene — the picture's layer is the fallback.
        let scene = creator_scene(Runner::Vodka, &[("hdr", "on")]);
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
        app.selected_scene = Some(0);
        // The layer in effect is running: the run waits for it to close.
        app.monitor.set_attached_for_test(true);

        app.start_benchmark();
        let (text, kind, _) = app.message.as_ref().unwrap();
        assert_eq!(*kind, MessageKind::Info);
        assert!(text.contains("Close LARPCity"), "{text}");
        assert!(text.contains("relaunch VODKA"), "{text}");
        let pending = app.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::WaitGameClose);

        // The game exits: the picture is applied into VODKA's own settings.ini
        // (the swap marker lands beside it), and VODKA is relaunched.
        app.monitor.set_attached_for_test(false);
        app.poll_creator_relaunch();
        let pending = app.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
        assert_eq!(pending.applied_ini.as_deref(), Some(vodka_ini.as_path()));
        assert!(settings_apply::marker_path(&vodka_ini).exists());
        // The file didn't exist before the swap, so the picture lands under a
        // generated section (nothing to update in place).
        assert_eq!(
            std::fs::read_to_string(&vodka_ini).unwrap(),
            "[ViceBench]\r\nhdr=on\r\n"
        );
        let spawns = crate::launch::capture_spawns_take();
        assert_eq!(spawns.len(), 1);
        assert_eq!(spawns[0].program, vodka_root.join("larp-launcher.exe"));
        assert_eq!(spawns[0].args, ["--play"]);

        // The relaunched game attaches: the run starts with the creator's
        // picture, on the scene's layer.
        app.monitor.set_attached_for_test(true);
        app.poll_creator_relaunch();
        let run = app.active_run.as_ref().unwrap();
        assert!(run.ran_with_creator_settings);
        assert_eq!(run.runner, Some(Runner::Vodka));

        // The game exits: VODKA's settings.ini is back to its pre-swap state
        // (it didn't exist before the swap, so it's removed), and the watcher
        // points at the layer in effect again.
        app.monitor.set_attached_for_test(false);
        app.poll_creator_relaunch();
        assert!(app.pending_creator_run.is_none());
        assert!(!vodka_ini.exists());
        assert!(!settings_apply::marker_path(&vodka_ini).exists());
        assert_eq!(app.monitor.exe_name(), app.config.target_exe);
        assert_eq!(
            app.monitor.caption_marker(),
            Runner::LarpCity.caption_marker()
        );
    }

    /// A scene-layer relaunch is refused during an A/B session: the session pins
    /// the environment for a fair comparison, and relaunching another layer
    /// mid-session would change it silently.
    #[test]
    fn a_creator_run_is_refused_during_an_ab_session() {
        force_vendored_registry();
        crate::launch::capture_spawns_begin();

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vodka");
        std::fs::create_dir_all(&root).unwrap();
        let ini = dir.path().join("settings.ini");
        std::fs::write(&ini, "hdr=off\r\n").unwrap();

        let mut app = epoch_app();
        app.config.runner = Some(Runner::Vodka);
        app.config.vodka_root = Some(root);
        app.config.settings_ini_override = Some(ini.clone());
        let scene = creator_scene(Runner::Vodka, &[("hdr", "on")]);
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene.clone())];
        app.selected_scene = Some(0);

        // A real session on disk, pinned to this exact scene.
        let test = crate::ab_test::AbTest {
            id: "2026-12-17_140512_test".to_string(),
            axis: crate::ab_test::AbAxis::Custom,
            scene_name: scene.name.clone(),
            scene_macro_hash: scene.content_hash(),
            scene_starting_checkpoint: scene.starting_checkpoint.clone(),
            settings_snapshot: Default::default(),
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
            driver_version: None,
            arms: vec![crate::ab_test::AbArm {
                arm_id: "a".to_string(),
                label: "Build A".to_string(),
            }],
            control_arm_id: "a".to_string(),
            repetitions: 1,
            created_at: "2026-12-17T12:00:00-05:00".to_string(),
            target_setting: None,
        };
        app.ab_store = crate::ab_test::AbTestStore::new(dir.path().join("ab"));
        app.ab_store.save(&test).unwrap();
        app.active_ab = Some(crate::ab_test::ActiveAb {
            test_id: test.id.clone(),
            arm_id: "a".to_string(),
        });

        app.start_benchmark();
        let (text, kind, _) = app.message.as_ref().unwrap();
        assert_eq!(*kind, MessageKind::Error);
        assert!(text.contains("A/B session pins the environment"), "{text}");
        assert!(app.pending_creator_run.is_none());
        assert!(app.active_run.is_none());
        assert!(crate::launch::capture_spawns_take().is_empty());
        // The runner's file was never touched.
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
    }

    /// Starting another benchmark while a creator-settings relaunch is in flight
    /// is refused: the relaunch owns the settings file (or the throwaway copy),
    /// and a new run now would measure under the wrong label.
    #[test]
    fn start_benchmark_is_guarded_while_a_relaunch_is_in_flight() {
        force_vendored_registry();
        crate::launch::capture_spawns_begin();

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vodka");
        std::fs::create_dir_all(&root).unwrap();

        let mut app = epoch_app();
        app.config.runner = Some(Runner::Vodka);
        app.config.vodka_root = Some(root.clone());
        let scene = creator_scene(Runner::Vodka, &[("hdr", "on")]);
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene.clone())];
        app.selected_scene = Some(0);
        // A relaunch already in flight: waiting for the game to close.
        let creator = scene.creator_settings.clone().unwrap();
        app.pending_creator_run = Some(PendingCreatorRun {
            scene,
            runner: Runner::Vodka,
            root,
            creator: Some(creator),
            phase: CreatorRunPhase::WaitGameClose,
            applied_ini: None,
            data_root: None,
            restore_armed: false,
            watcher_switched: false,
        });

        app.start_benchmark();
        let (text, kind, _) = app.message.as_ref().unwrap();
        assert_eq!(*kind, MessageKind::Warn);
        assert!(text.contains("still in flight"), "{text}");
        // Nothing changed: the pending relaunch is untouched, no run started.
        let pending = app.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::WaitGameClose);
        assert!(app.active_run.is_none());
        assert!(crate::launch::capture_spawns_take().is_empty());
    }

    /// Startup crash recovery is deferred while the game process is live —
    /// restoring then would let the game overwrite the backup when it exits —
    /// and runs the moment the process is gone.
    #[test]
    fn startup_recovery_is_deferred_while_the_game_is_live() {
        force_vendored_registry();

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("larp-city");
        let ini = root.join("data").join("7952987A").join("settings.ini");
        std::fs::create_dir_all(ini.parent().unwrap()).unwrap();
        std::fs::write(&ini, "hdr=off\r\n").unwrap();
        // A swap marker in flight from a run that died before restoring.
        settings_apply::begin_swap(Runner::LarpCity, &ini, &crate::settings_ini::Values::new())
            .unwrap();

        let mut app = epoch_app();
        app.config.runner = Some(Runner::LarpCity);
        app.config.larp_root = Some(root);

        // Game still live: recovery is deferred, the marker stays in flight.
        app.monitor.set_attached_for_test(true);
        app.poll_monitor();
        assert!(!app.startup_swap_recovered);
        assert!(settings_apply::marker_path(&ini).exists());

        // Game gone: recovery runs — the runner's file is back, marker cleared.
        app.monitor.set_attached_for_test(false);
        app.poll_monitor();
        assert!(app.startup_swap_recovered);
        assert!(!settings_apply::marker_path(&ini).exists());
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
    }

    /// Cancelling a suite handles each relaunch phase: a WaitGameClose relaunch
    /// is dropped (nothing was applied); a WaitAttach one keeps its record so
    /// the settings still restore on exit, but the run start is suppressed.
    #[test]
    fn cancel_suite_handles_each_relaunch_phase() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vodka");
        std::fs::create_dir_all(&root).unwrap();
        let ini = dir.path().join("settings.ini");
        std::fs::write(&ini, "hdr=off\r\n").unwrap();

        // WaitGameClose: nothing applied yet — the record is dropped.
        let mut app = epoch_app();
        let scene = creator_scene(Runner::Vodka, &[("hdr", "on")]);
        let creator = scene.creator_settings.clone().unwrap();
        app.pending_creator_run = Some(PendingCreatorRun {
            scene,
            runner: Runner::Vodka,
            root: root.clone(),
            creator: Some(creator),
            phase: CreatorRunPhase::WaitGameClose,
            applied_ini: None,
            data_root: None,
            restore_armed: false,
            watcher_switched: false,
        });
        app.cancel_suite();
        assert!(app.pending_creator_run.is_none());

        // WaitAttach: the relaunch already happened — keep the record (restore
        // on exit), but suppress the run start.
        let mut app = epoch_app();
        let scene = creator_scene(Runner::Vodka, &[("hdr", "on")]);
        let creator = scene.creator_settings.clone().unwrap();
        app.pending_creator_run = Some(PendingCreatorRun {
            scene,
            runner: Runner::Vodka,
            root: root.clone(),
            creator: Some(creator),
            phase: CreatorRunPhase::WaitAttach,
            applied_ini: Some(ini.clone()),
            data_root: None,
            restore_armed: false,
            watcher_switched: false,
        });
        app.cancel_suite();
        let pending = app.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::Running);
        assert!(pending.restore_armed);
    }

    /// Cancelling a WaitGameClose relaunch drops the record — nothing was
    /// applied yet, so nothing needs restoring — and Start is unblocked again
    /// (its guard reads `pending_creator_run`). The running game is left alone.
    #[test]
    fn cancel_relaunch_drops_a_wait_game_close_relaunch_and_unblocks_start() {
        crate::launch::capture_spawns_begin();

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vodka");
        std::fs::create_dir_all(&root).unwrap();
        let ini = dir.path().join("settings.ini");
        std::fs::write(&ini, "hdr=off\r\n").unwrap();

        let mut app = epoch_app();
        app.config.runner = Some(Runner::Vodka);
        app.config.vodka_root = Some(root.clone());
        app.config.settings_ini_override = Some(ini.clone());
        let scene = creator_scene(Runner::Vodka, &[("hdr", "on")]);
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
        app.selected_scene = Some(0);

        // Game running: Start arms WaitGameClose (nothing applied yet).
        app.monitor.set_attached_for_test(true);
        app.start_benchmark();
        let pending = app.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::WaitGameClose);

        // Cancel: the record is dropped, the running game untouched.
        app.cancel_relaunch();
        assert!(app.pending_creator_run.is_none());
        let (text, kind, _) = app.message.as_ref().unwrap();
        assert_eq!(*kind, MessageKind::Info);
        assert!(text.contains("Relaunch cancelled"), "{text}");
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
        assert!(!settings_apply::marker_path(&ini).exists());

        // Start works again: with the game gone, a fresh Start proceeds to the
        // relaunch (WaitAttach) instead of being refused.
        app.monitor.set_attached_for_test(false);
        app.start_benchmark();
        app.poll_creator_relaunch();
        let pending = app.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
    }

    /// A WaitAttach relaunch that never attaches (a failed or abandoned
    /// launch) would otherwise wedge the app. Cancelling suppresses the run
    /// start and arms the restore: the next poll puts the runner's settings
    /// back and clears the record, so Start works again.
    #[test]
    fn cancel_relaunch_escapes_a_wait_attach_relaunch_that_never_attaches() {
        crate::launch::capture_spawns_begin();

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vodka");
        std::fs::create_dir_all(&root).unwrap();
        let ini = dir.path().join("settings.ini");
        std::fs::write(&ini, "hdr=off\r\nframe_rate=30\r\n").unwrap();

        let mut app = epoch_app();
        app.config.runner = Some(Runner::Vodka);
        app.config.vodka_root = Some(root.clone());
        app.config.settings_ini_override = Some(ini.clone());
        let scene = creator_scene(Runner::Vodka, &[("hdr", "on"), ("frame_rate", "60")]);
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
        app.selected_scene = Some(0);

        // Game closed: the picture is applied and the layer relaunched — now
        // waiting on an attach that never comes.
        app.start_benchmark();
        app.poll_creator_relaunch();
        let pending = app.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::WaitAttach);
        assert_eq!(
            std::fs::read_to_string(&ini).unwrap(),
            "hdr=on\r\nframe_rate=60\r\n"
        );

        // Cancel: the start is suppressed, the record stays for the restore.
        app.cancel_relaunch();
        let pending = app.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::Running);
        assert!(pending.restore_armed);

        // The game never attaches: the next poll restores the runner's
        // settings and clears the record — the wedge is gone.
        app.monitor.set_attached_for_test(false);
        app.poll_creator_relaunch();
        assert!(app.pending_creator_run.is_none());
        assert_eq!(
            std::fs::read_to_string(&ini).unwrap(),
            "hdr=off\r\nframe_rate=30\r\n"
        );
        assert!(!settings_apply::marker_path(&ini).exists());
        assert!(!settings_apply::backup_path(&ini).exists());
    }

    /// Cancelling a WaitAttach relaunch suppresses the start even when the
    /// game attaches later (a slow launch): the record waits in Running with
    /// the restore armed, and the runner's settings come back on exit.
    #[test]
    fn cancel_relaunch_suppresses_the_start_when_a_cancelled_relaunch_still_attaches() {
        crate::launch::capture_spawns_begin();

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vodka");
        std::fs::create_dir_all(&root).unwrap();
        let ini = dir.path().join("settings.ini");
        std::fs::write(&ini, "hdr=off\r\n").unwrap();

        let mut app = epoch_app();
        app.config.runner = Some(Runner::Vodka);
        app.config.vodka_root = Some(root.clone());
        app.config.settings_ini_override = Some(ini.clone());
        let scene = creator_scene(Runner::Vodka, &[("hdr", "on")]);
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
        app.selected_scene = Some(0);

        app.start_benchmark();
        app.poll_creator_relaunch(); // game already closed: relaunches straight to WaitAttach
        app.cancel_relaunch();

        // The game attaches late: no run starts (the start is suppressed).
        app.monitor.set_attached_for_test(true);
        app.poll_creator_relaunch();
        assert!(app.active_run.is_none());
        let pending = app.pending_creator_run.as_ref().unwrap();
        assert_eq!(pending.phase, CreatorRunPhase::Running);

        // The game exits: the runner's settings come back.
        app.monitor.set_attached_for_test(false);
        app.poll_creator_relaunch();
        assert!(app.pending_creator_run.is_none());
        assert_eq!(std::fs::read_to_string(&ini).unwrap(), "hdr=off\r\n");
    }

    /// Cancelling with no relaunch in flight is a no-op that says so.
    #[test]
    fn cancel_relaunch_with_no_pending_relaunch_says_so() {
        let mut app = epoch_app();
        app.cancel_relaunch();
        assert!(app.pending_creator_run.is_none());
        let (text, kind, _) = app.message.as_ref().unwrap();
        assert_eq!(*kind, MessageKind::Warn);
        assert!(text.contains("No relaunch"), "{text}");
    }

    /// A creator-settings start doesn't produce a run immediately — the relaunch
    /// is in flight — so a pending record means the Start is still progressing,
    /// not failed, and the suite must not be cleared.
    #[test]
    fn fail_suite_if_start_failed_keeps_the_suite_when_a_relaunch_is_pending() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("vodka");
        std::fs::create_dir_all(&root).unwrap();

        let mut app = epoch_app();
        app.suite_active = true;
        app.suite_queue = ["Scene B".to_string()].into();
        let scene = creator_scene(Runner::Vodka, &[("hdr", "on")]);
        let creator = scene.creator_settings.clone().unwrap();
        app.pending_creator_run = Some(PendingCreatorRun {
            scene,
            runner: Runner::Vodka,
            root,
            creator: Some(creator),
            phase: CreatorRunPhase::WaitGameClose,
            applied_ini: None,
            data_root: None,
            restore_armed: false,
            watcher_switched: false,
        });

        app.fail_suite_if_start_failed();
        assert!(app.suite_active);
        assert_eq!(app.suite_queue.len(), 1);
    }

    // ── A/B suite bookkeeping ("Run N×") ──────────────────────────────────

    /// Empty hardware for the A/B-suite tests — the verdict's fairness checks
    /// compare the run's hardware against the session's, and both-empty matches.
    fn empty_hardware() -> crate::hardware::HardwareInfo {
        crate::hardware::HardwareInfo {
            cpu_name: String::new(),
            logical_cores: 0,
            physical_cores: 0,
            ram_total_mb: 0.0,
            os: String::new(),
            gpu_name: String::new(),
            gpu_vram_total_mb: 0.0,
            tool_version: String::new(),
        }
    }

    /// A two-arm session (control "a", challenger "b") pinned to a scene, for
    /// driving the A/B-suite completion path. `repetitions` sets how many runs
    /// per arm the verdict wants (the call needs `max(repetitions, 3)`).
    fn verdict_session(repetitions: u32) -> AbTest {
        AbTest {
            id: "2026-12-17_140512_build-compare".to_string(),
            axis: AbAxis::Custom,
            scene_name: "Downtown Drive".to_string(),
            scene_macro_hash: "9f2c7ab1".to_string(),
            scene_starting_checkpoint: "Downtown bookmark".to_string(),
            settings_snapshot: Default::default(),
            hardware: empty_hardware(),
            driver_version: None,
            arms: vec![
                crate::ab_test::AbArm {
                    arm_id: "a".to_string(),
                    label: "Build A".to_string(),
                },
                crate::ab_test::AbArm {
                    arm_id: "b".to_string(),
                    label: "Build B".to_string(),
                },
            ],
            control_arm_id: "a".to_string(),
            repetitions,
            created_at: "2026-12-17T12:00:00-05:00".to_string(),
            target_setting: None,
        }
    }

    /// A run tagged with the session and arm, replaying the session's pinned
    /// scene with the given avg-FPS — enough for `compute_verdict` to aggregate
    /// it. Hardware/driver/settings mirror the session so the fairness checks
    /// pass and only the run-count gate matters.
    fn verdict_run(test: &AbTest, arm_id: &str, avg_fps: f64, id: &str) -> RunRecord {
        RunRecord {
            id: id.to_string(),
            scene_name: test.scene_name.clone(),
            scene_starting_checkpoint: test.scene_starting_checkpoint.clone(),
            scene_requires_mods: Vec::new(),
            scene_macro_hash: test.scene_macro_hash.clone(),
            runner: None,
            started_at: "2026-12-17T12:00:00-05:00".to_string(),
            duration_s: 60.0,
            frame_source: None,
            target_exe: "test.exe".to_string(),
            build: BuildIdentity {
                git_describe: None,
                git_commit: None,
                git_dirty: false,
                exe_blake3: None,
                exe_size_bytes: None,
                exe_modified: None,
                label: None,
            },
            hardware: empty_hardware(),
            driver_version: None,
            settings_snapshot: test.settings_snapshot.clone(),
            effective_settings: None,
            ran_with_creator_settings: false,
            launch_summary: None,
            ab_test_id: Some(test.id.clone()),
            arm_id: Some(arm_id.to_string()),
            stats: Stats {
                sample_count: 600,
                duration_s: 60.0,
                avg_fps,
                min_fps: avg_fps,
                max_fps: avg_fps,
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
                vram_available: true,
                avg_ram_process_mb: 4000.0,
                peak_ram_process_mb: 5000.0,
                hitch_count: 2,
                hitch_total_extra_ms: 30.0,
                worst_hitch_ms: 15.0,
            },
        }
    }

    /// `queue_ab_suite` queues the session's repetitions of its pinned scene and
    /// marks the suite as an A/B suite (`ab_suite_test_id`) so the completion
    /// line is the verdict. The pinned scene carries a starting checkpoint, so
    /// the first advance arms the gate instead of starting blind (the monitor is
    /// never attached in a test binary) and the suite stays active.
    #[test]
    fn queue_ab_suite_queues_the_repetitions_and_marks_the_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = epoch_app();
        app.ab_store = crate::ab_test::AbTestStore::new(dir.path().join("ab"));
        let scene = crate::input_macro::Macro {
            name: "Downtown Drive".to_string(),
            starting_checkpoint: "Downtown bookmark".to_string(),
            ..Default::default()
        };
        app.scenes = vec![(std::path::PathBuf::from("scene.vmacro.json"), scene)];
        let test = verdict_session(3);

        app.queue_ab_suite(&test);

        assert!(
            app.suite_active,
            "the suite stays active — the checkpointed first scene armed the gate"
        );
        assert_eq!(app.suite_total, 3, "suite_total tracks the repetitions");
        assert_eq!(
            app.ab_suite_test_id.as_deref(),
            Some("2026-12-17_140512_build-compare"),
            "the session id marks this as an A/B suite"
        );
        // The first scene was popped and advanced; the remaining queue holds N-1.
        assert_eq!(app.suite_queue.len(), 2);
        assert!(
            app.checkpoint_confirm_pending,
            "the checkpointed first scene arms the gate"
        );
    }

    /// An A/B suite's completion notifies the session's verdict, not the
    /// reference-suite line. With enough runs per arm (the call needs
    /// `max(repetitions, 3)`), the verdict is ready and its summary goes out as
    /// an Info toast.
    #[test]
    fn an_ab_suite_completion_notifies_the_verdict_not_the_reference_line() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = epoch_app();
        app.ab_store = crate::ab_test::AbTestStore::new(dir.path().join("ab"));
        let test = verdict_session(2);
        app.ab_store.save(&test).unwrap();
        // need = max(2, 3) = 3 → give each arm 3 runs so the verdict is ready.
        let mut runs = Vec::new();
        for i in 0..3 {
            runs.push(verdict_run(&test, "a", 80.0, &format!("run-a-{i}")));
            runs.push(verdict_run(&test, "b", 80.0, &format!("run-b-{i}")));
        }
        app.publish_history(runs, 0);

        // Drive the completion branch: empty queue + active suite + A/B id.
        app.suite_active = true;
        app.suite_queue = std::collections::VecDeque::new();
        app.ab_suite_test_id = Some(test.id.clone());
        app.advance_suite_if_active();

        assert!(!app.suite_active);
        assert_eq!(app.suite_total, 0);
        assert!(
            app.ab_suite_test_id.is_none(),
            "the A/B id is taken on completion"
        );
        let (text, kind, _) = app.message.as_ref().unwrap();
        assert_eq!(*kind, MessageKind::Info);
        assert_ne!(
            text, "Reference suite complete — all three scenes recorded in History.",
            "an A/B suite must not report the reference-suite line"
        );
        // Identical avg-FPS on both arms → within noise.
        assert!(text.contains("noise"), "{text}");
    }

    /// When the verdict isn't ready yet (an arm is short of runs), the completion
    /// line warns and names the arms still missing runs, instead of pretending a
    /// call exists.
    #[test]
    fn an_ab_suite_completion_warns_which_arms_are_short_of_runs() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = epoch_app();
        app.ab_store = crate::ab_test::AbTestStore::new(dir.path().join("ab"));
        let test = verdict_session(3);
        app.ab_store.save(&test).unwrap();
        // Only the control arm has runs; arm "b" has none → InsufficientData.
        let mut runs = Vec::new();
        for i in 0..3 {
            runs.push(verdict_run(&test, "a", 80.0, &format!("run-a-{i}")));
        }
        app.publish_history(runs, 0);

        app.suite_active = true;
        app.suite_queue = std::collections::VecDeque::new();
        app.ab_suite_test_id = Some(test.id.clone());
        app.advance_suite_if_active();

        let (text, kind, _) = app.message.as_ref().unwrap();
        assert_eq!(*kind, MessageKind::Warn);
        assert!(text.contains("not enough runs"), "{text}");
        // Arm "b" is short of runs and listed with its count (0 of 3).
        assert!(text.contains("Build B (0/3)"), "{text}");
    }

    /// A session deleted out from under the suite: the completion line says the
    /// session is gone (the runs are saved either way), not a verdict.
    #[test]
    fn an_ab_suite_completion_warns_when_the_session_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = epoch_app();
        app.ab_store = crate::ab_test::AbTestStore::new(dir.path().join("ab"));
        // No session saved → load_result returns Ok(None).
        app.suite_active = true;
        app.suite_queue = std::collections::VecDeque::new();
        app.ab_suite_test_id = Some("2026-12-17_140512_gone".to_string());
        app.advance_suite_if_active();

        let (text, kind, _) = app.message.as_ref().unwrap();
        assert_eq!(*kind, MessageKind::Warn);
        assert!(text.contains("no longer exists"), "{text}");
        assert!(app.ab_suite_test_id.is_none());
    }

    /// Cancelling an A/B suite clears its bookkeeping (total + session id) so a
    /// later reference suite doesn't inherit the verdict branch.
    #[test]
    fn cancel_suite_clears_the_ab_suite_bookkeeping() {
        let mut app = epoch_app();
        app.suite_active = true;
        app.suite_total = 3;
        app.ab_suite_test_id = Some("2026-12-17_140512_build-compare".to_string());
        app.suite_queue = ["Scene".to_string()].into();

        app.cancel_suite();

        assert!(!app.suite_active);
        assert_eq!(app.suite_total, 0);
        assert!(app.ab_suite_test_id.is_none());
        assert!(app.suite_queue.is_empty());
    }

    /// A suite whose Start failed is cleared along with its A/B bookkeeping — no
    /// verdict is notified for a suite that never ran.
    #[test]
    fn fail_suite_if_start_failed_clears_the_ab_suite_bookkeeping() {
        let mut app = epoch_app();
        app.suite_active = true;
        app.suite_total = 3;
        app.ab_suite_test_id = Some("2026-12-17_140512_build-compare".to_string());
        app.suite_queue = ["Scene".to_string()].into();
        // No active_run, no pending_creator_run → the start "failed".

        app.fail_suite_if_start_failed();

        assert!(!app.suite_active);
        assert_eq!(app.suite_total, 0);
        assert!(app.ab_suite_test_id.is_none());
        assert!(app.suite_queue.is_empty());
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
            weapon_name: None,
            invincible: true,
        }
    }

    /// A creator-settings picture carried on a scene: the whole VODKA registry
    /// resolved to the creator's values, a vendored registry, and the capture
    /// stamp. The vectors pin its shape (runner / values / registry /
    /// captured_at) — the machine-specific paths are deliberately absent.
    fn wire_creator_settings() -> crate::input_macro::CreatorSettings {
        crate::input_macro::CreatorSettings {
            runner: Runner::Vodka,
            values: {
                let mut v = std::collections::BTreeMap::new();
                v.insert("display_mode".to_string(), "1".to_string());
                v.insert("hdr".to_string(), "0".to_string());
                v
            },
            registry: crate::run_record::RegistrySource {
                kind: crate::run_record::RegistryKind::Vendored,
                source_url: None,
                fetched_at: None,
            },
            captured_at: "2026-12-10T18:25:00+01:00".to_string(),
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
            creator_settings: Some(wire_creator_settings()),
            recorded_at: Some("2026-12-10T18:30:00+01:00".to_string()),
            layer: Some(Runner::Vodka),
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
            ran_with_creator_settings: false,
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

    fn wire_watch() -> crate::watch::Watch {
        crate::watch::Watch {
            id: "2026-12-18_093000_mayhem".to_string(),
            scene_name: "Mayhem".to_string(),
            scene_macro_hash: "3e8f5a2c9d1b7e04f6a5c4b3d2e1f0a9b8c7d6e5f4a3b2c1d0e9f8a7b6c5d4e3"
                .to_string(),
            baseline_run_id: "2026-12-17_140512_mayhem".to_string(),
            created_at: "2026-12-18T09:30:00+01:00".to_string(),
            note: Some("after driver 581.29".to_string()),
        }
    }

    /// The drift verdict for [`wire_watch`]: its baseline run is the only run
    /// of that scene in the history, so there's nothing to compare against yet.
    fn wire_drift_verdict() -> crate::watch::DriftVerdict {
        crate::watch::DriftVerdict {
            watch_id: "2026-12-18_093000_mayhem".to_string(),
            scene_name: "Mayhem".to_string(),
            scene_macro_hash: "3e8f5a2c9d1b7e04f6a5c4b3d2e1f0a9b8c7d6e5f4a3b2c1d0e9f8a7b6c5d4e3"
                .to_string(),
            baseline_run_id: "2026-12-17_140512_mayhem".to_string(),
            baseline_avg_fps: 87.5,
            comparison_run_count: 0,
            comparison_avg_fps_median: 0.0,
            avg_fps_delta: 0.0,
            avg_fps_delta_pct: 0.0,
            noise_band: 0.0,
            call: crate::watch::DriftCall::NoComparison,
            summary: "No runs of \"Mayhem\" recorded since the baseline — nothing to compare yet."
                .to_string(),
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
            watches: Vec::new(),
            watches_unreadable: 0,
            drift: Vec::new(),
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
            creator_relaunch: None,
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
            watches: Vec::new(),
            watches_unreadable: 0,
            drift: Vec::new(),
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
            creator_relaunch: Some(CreatorRunPhase::Running),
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
            watches: vec![wire_watch()],
            watches_unreadable: 0,
            drift: vec![wire_drift_verdict()],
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
            creator_relaunch: None,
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
            creator_relaunch: None,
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
