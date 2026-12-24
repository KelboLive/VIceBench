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
    background_load::BackgroundStats,
    build_identity::{self, BuildIdentity},
    checkpoint::CheckpointApply,
    config_snapshot, dxgi_vram, game_scan, hardware, input_macro, metrics,
    metrics::{Hitch, Snapshot},
    presentmon,
    run_record::{self, EffectiveSettings, RunRecord, RunStore, Stats},
    runner::LayerId,
    settings_ini,
    watch::{Watch, WatchStore},
    wmi,
};

mod checkpoint;
mod creator;
mod onboarding;
mod poll;
mod refresh;
pub mod relaunch;
mod run;
mod suite;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub enum MessageKind {
    Info,
    Warn,
    Error,
}

/// The App-settings deep-link a step click lands on: a card id (matching the
/// frontend's `FOCUS_CARDS` vocabulary), plus an optional row inside that card
/// (a layer id for the Paths card's folder rows, matching `layerRow`'s input).
/// `None` row = card-only jump (no row to scroll to).
#[derive(Clone, Debug, Serialize)]
pub struct StepFocus {
    pub card: &'static str,
    pub row: Option<&'static str>,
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
    /// The App-settings card (and optional row) the click deep-links to when
    /// the step's work lives in a card within that tab — `None` for steps
    /// whose destination is the whole tab (scenes / dashboard), where the
    /// plain tab jump is the landing.
    pub focus: Option<StepFocus>,
}

pub struct ActiveRun {
    pub scene_name: String,
    pub scene_starting_checkpoint: String,
    pub scene_requires_mods: Vec<String>,
    pub scene_macro_hash: String,
    /// `Macro::scene_fingerprint()` of the scene being run — the full
    /// comparability identity (input + route + start state), captured at
    /// start alongside `scene_macro_hash` and carried onto the [`RunRecord`]
    /// at stop.
    pub scene_fingerprint: String,
    /// The layer this run was started under, captured here (not at finish)
    /// so the record can't be mis-attributed if the pick changes mid-run.
    pub runner: Option<crate::runner::LayerId>,
    /// The full settings picture in effect at START (see
    /// [`EffectiveSettings`]), captured here so a mid-run settings save can't
    /// misattribute. `None` when no runner was in effect.
    pub effective_settings: Option<EffectiveSettings>,
    /// True when this run applied the scene creator's captured settings
    /// picture (see [`crate::input_macro::CreatorSettings`]) and ViceBench
    /// relaunched the layer itself, instead of running with the runner's own
    /// settings. Carried onto the [`RunRecord`] at stop.
    pub ran_with_creator_settings: bool,
    /// The same picture as the editor has it: only what isn't at its default.
    pub settings_snapshot: settings_ini::Values,
    /// The weather this run was taken under, when it's a pass of a run
    /// matrix or a weather × settings matrix — taken from
    /// [`App::pending_matrix_weather`] at start and carried onto the
    /// [`RunRecord`] at stop. `None` for an ordinary run or a settings-only
    /// sweep pass.
    pub matrix_weather: Option<String>,
    /// Background-load stats the telemetry thread's sampler has accumulated
    /// while this run was active (Phase 4b contamination detection). `None`
    /// until the first background sample lands; stamped onto the [`RunRecord`]
    /// at stop together with the derived `contaminated` flag.
    pub background_stats: Option<BackgroundStats>,
    /// The collector staging metrics directory for this run (Phase 5): a
    /// third-party probe writes `metrics/*.jsonl` here while the run is in
    /// flight, because the final run folder doesn't exist until save. `None`
    /// when the staging dir couldn't be created (the run proceeds without
    /// collector support). Merged into the run folder's `metrics/` at save.
    pub collector_staging: Option<PathBuf>,
    /// When measuring starts: the end of the lead-in, so in the future at
    /// first.
    pub started_at: Instant,
    pub target_duration: Duration,
    pub samples: Vec<Snapshot>,
    pub hitches: Vec<Hitch>,
    hitch_detector: metrics::HitchDetector,
    /// End with the scene instead of waiting out the target duration: the
    /// scene isn't repeated to fill it.
    ends_with_scene: bool,
    /// Whether the game has been seen running during this run, and since when
    /// it's been gone.
    seen_attached: bool,
    gone_since: Option<Instant>,
    /// The live 1%/0.1% low FPS, recomputed every
    /// [`LOW_PCT_RECOMPUTE_EVERY`] samples rather than on every `ingest`
    /// call — at the pump's ~20 Hz sample rate a full re-sort every tick is
    /// cheap for an ordinary few-minute run, but this bounds the cost for an
    /// arbitrarily long one instead of letting it grow unchecked. Read
    /// directly by `telemetry.rs`/`commands::run_status` (no recomputation
    /// on that path at all); updated here, in `ingest`, where the new
    /// samples actually land.
    cached_low_pcts: (f64, f64),
    /// How many samples were in `self.samples` the last time
    /// `cached_low_pcts` was recomputed — `ingest` recomputes once this
    /// falls `LOW_PCT_RECOMPUTE_EVERY` or more samples behind.
    cached_low_pcts_at: usize,
}

/// How many new samples `ingest` waits for before recomputing the live
/// 1%/0.1% low — at ~20 Hz this is roughly once a second, well under what a
/// person would notice as "stale," while keeping the per-tick cost of a long
/// run bounded instead of re-sorting every sample on every poll.
const LOW_PCT_RECOMPUTE_EVERY: usize = 20;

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
            scene_fingerprint: String::new(),
            runner: None,
            effective_settings: None,
            ran_with_creator_settings: false,
            settings_snapshot: settings_ini::Values::new(),
            matrix_weather: None,
            background_stats: None,
            collector_staging: None,
            started_at: Instant::now(),
            target_duration: Duration::from_secs(120),
            cached_low_pcts: crate::run_record::live_fps_percentile_lows(&samples),
            cached_low_pcts_at: samples.len(),
            samples,
            hitches: Vec::new(),
            hitch_detector: metrics::HitchDetector::new(33.3, 2.0),
            ends_with_scene: false,
            seen_attached: false,
            gone_since: None,
        }
    }

    /// The live 1%/0.1% low FPS — see [`Self::cached_low_pcts`]'s doc
    /// comment. Pub(crate): read by `telemetry.rs` and
    /// `commands::run_status` instead of recomputing from `self.samples`
    /// themselves.
    pub(crate) fn low_pcts(&self) -> (f64, f64) {
        self.cached_low_pcts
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

    /// Whether the game has closed under the run. It takes a moment to be
    /// sure: one missed look at the process list isn't an exit.
    fn game_gone(&mut self, attached: bool) -> bool {
        if attached {
            self.seen_attached = true;
            self.gone_since = None;
            return false;
        }
        self.seen_attached
            && self.gone_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(1)
    }

    /// Nothing counts before `started_at`: the lead-in is the player standing
    /// still, which would flatter every scene.
    pub fn ingest(&mut self, rows: Vec<Snapshot>) {
        if Instant::now() < self.started_at {
            return;
        }
        for row in rows {
            if let Some(hitch) = self.hitch_detector.observe(row.t_ms, row.frame_ms) {
                self.hitches.push(hitch);
            }
            self.samples.push(row);
        }
        // It sorts every sample so far: less often as there are more, or a long
        // run would spend more and more of the CPU it's measuring.
        let every = LOW_PCT_RECOMPUTE_EVERY.max(self.samples.len() / 100);
        if self.samples.len().saturating_sub(self.cached_low_pcts_at) >= every {
            self.cached_low_pcts = crate::run_record::live_fps_percentile_lows(&self.samples);
            self.cached_low_pcts_at = self.samples.len();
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
    /// The game is up and the scene is being put in place: the "in position?"
    /// gate is armed, and confirming it (by hand or by itself) starts the run.
    SettingUp,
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
    pub runner: LayerId,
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
    /// True when nothing was attached at the moment this relaunch was armed
    /// (see [`App::begin_layer_run`]) — a full cold boot (engine/shader/asset
    /// init on top of process spawn), not a relaunch into an already-warm
    /// engine. Drives a longer settle window in `WaitAttach` (see
    /// [`App::take_relaunch_transition`]) before the run actually starts, so
    /// a cold boot's early frames aren't scored as contaminated samples.
    pub cold_launch: bool,
    /// When `cold_launch`, the deadline the settle window runs to — armed on
    /// the tick `WaitAttach` first sees the process attached, `None` before
    /// that (or whenever `cold_launch` is false: no settle applies).
    pub cold_launch_settle_until: Option<Instant>,
    /// When the game was launched, so a launch that never comes up is given
    /// up on. `None` until then.
    pub launched_at: Option<Instant>,
    /// The scene has been put in place since the game came up (or the game was
    /// already right for it), so attaching is all that's left to wait for.
    pub setup_done: bool,
    /// A run has been measured in this session, or the reason there won't be
    /// one has been told. Otherwise the game closing has to say so.
    pub explained: bool,
}

impl PendingCreatorRun {
    /// Whether something has to be put back once the game closes. When not,
    /// the record is of no more use as soon as the game is up.
    fn has_to_restore(&self) -> bool {
        self.creator.is_some() || self.watcher_switched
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
    launcher_runner: Option<LayerId>,
    launcher_root: Option<PathBuf>,
    probe_exe: Option<PathBuf>,
    build_label: Option<String>,
    /// The collector staging metrics directory (Phase 5), merged into the run
    /// folder's `metrics/` at save. `None` when the run had no staging dir.
    collector_staging: Option<PathBuf>,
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
        // Phase 5: merge the collector staging metrics into the run folder's
        // `metrics/` subdirectory, now that the run folder exists. Best-effort:
        // a failed merge doesn't fail the run save (the run's own CSVs + run.json
        // are already committed); the collector output is supplementary. On a
        // FAILED save there is no run folder to merge into, so the staging dir
        // would orphan — remove it best-effort so it doesn't leak.
        if let Some(staging) = self.collector_staging.as_deref() {
            match result.as_ref() {
                Ok(run_dir) => {
                    let _ = crate::collector::merge_staging_metrics(staging, run_dir);
                }
                Err(_) => {
                    let _ = std::fs::remove_dir_all(staging.parent().unwrap_or(staging));
                }
            }
        }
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

/// One queued suite entry: the scene to run and, for a run-matrix suite, the
/// weather to apply (frozen) before it starts, or for a settings-sweep
/// suite, the one `(setting key, value token)` pair to apply live before it
/// starts. The reference and A/B suites queue entries with `weather: None`
/// and `sweep_setting: None` (the scene's own captured state applies as
/// usual); a matrix entry carries `Some(weather)` so the suite sets that
/// weather through the checkpoint path before the run; a sweep entry carries
/// `Some((key, value))` so the suite applies that one setting value (via the
/// same live-apply path the Game Settings UI uses) before the run — no
/// checkpoint/teleport involved, unlike the matrix. Names (not indices)
/// because `refresh_scenes` re-sorts by `created_at`, which would shift indices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SuiteEntry {
    pub scene_name: String,
    pub weather: Option<String>,
    pub sweep_setting: Option<(String, String)>,
}

/// Which kind of back-to-back suite is driving the Dashboard, carried on
/// [`App::suite_kind`] whenever one is active. Replaces a boolean trio
/// (`suite_is_matrix` / `suite_is_custom` / a separate `ab_suite_test_id`
/// used as an implicit A/B marker) whose "true meaning" — reference suite /
/// A/B suite / matrix / custom queue — was only ever the implicit result of
/// checking which combination of flags was set. An exhaustive `match` on
/// this enum (see [`App::advance_suite_if_active`]) makes the compiler
/// enforce completeness instead, and a future suite kind is a new variant
/// rather than yet another independent boolean.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuiteKind {
    /// "Run full reference suite" — the reference scenes back to back.
    Reference,
    /// An A/B session's "Run N×" (see [`App::queue_ab_suite`]), carrying the
    /// session id so the completion line can compute its verdict.
    AbTest(String),
    /// A run matrix (weather × repetitions) queued by
    /// [`App::queue_matrix_suite`].
    Matrix,
    /// A user-built run queue queued by [`App::queue_custom_suite`].
    Custom,
    /// A settings sweep — one scene replayed across a set of values of one
    /// `Now`/`Reset` setting — queued by [`App::queue_settings_sweep`].
    /// Carries the setting key so the completion line can name it.
    Sweep(String),
    /// A weather × settings matrix — one scene replayed under every
    /// (weather, setting value) pair — queued by
    /// [`App::queue_weather_settings_matrix`]. Carries the setting key so the
    /// completion line can name it, the same way `Sweep` does.
    WeatherSettingsMatrix(String),
}

impl SuiteKind {
    /// The Dashboard's "now running" status-strip heading for this suite
    /// kind — the same names used by each suite's own builder UI (Run
    /// Matrix's button, the sweep report card's title, the queue builder's
    /// "Run queue"), so the strip never invents a new name for something the
    /// user just built under a different one. `match`ed exhaustively so a new
    /// variant forces a decision here instead of silently falling through to
    /// a wrong default (see the enum's doc comment for why that matters).
    pub fn status_label(&self) -> &'static str {
        match self {
            SuiteKind::Reference => "Reference suite",
            SuiteKind::AbTest(_) => "A/B suite",
            SuiteKind::Matrix => "Run matrix",
            SuiteKind::Custom => "Run queue",
            SuiteKind::Sweep(_) => "Settings sweep",
            SuiteKind::WeatherSettingsMatrix(_) => "Weather matrix",
        }
    }
}

#[cfg(test)]
mod suite_kind_label_tests {
    use super::SuiteKind;

    /// Every `SuiteKind` variant must map to its own distinct, correct
    /// status-strip label. Listed by hand (not generated) so that adding a
    /// new variant without extending this list — or without extending the
    /// `match` in `status_label` — fails here rather than silently
    /// defaulting to the wrong label the way `is_custom` once did.
    #[test]
    fn every_variant_has_a_distinct_label() {
        let cases = [
            (SuiteKind::Reference, "Reference suite"),
            (SuiteKind::AbTest("session".into()), "A/B suite"),
            (SuiteKind::Matrix, "Run matrix"),
            (SuiteKind::Custom, "Run queue"),
            (SuiteKind::Sweep("setting".into()), "Settings sweep"),
            (
                SuiteKind::WeatherSettingsMatrix("setting".into()),
                "Weather matrix",
            ),
        ];
        let mut seen = std::collections::HashSet::new();
        for (kind, expected) in &cases {
            assert_eq!(kind.status_label(), *expected);
            assert!(seen.insert(*expected), "duplicate label: {expected}");
        }
        assert_eq!(
            cases.len(),
            6,
            "update this test when adding a SuiteKind variant"
        );
    }
}

impl SuiteEntry {
    /// A plain scene entry with no weather or setting override (reference /
    /// A/B suites).
    pub fn plain(scene_name: impl Into<String>) -> Self {
        Self {
            scene_name: scene_name.into(),
            weather: None,
            sweep_setting: None,
        }
    }

    /// A matrix entry: run `scene_name` under `weather` (applied frozen before
    /// the run starts).
    pub fn matrix(scene_name: impl Into<String>, weather: impl Into<String>) -> Self {
        Self {
            scene_name: scene_name.into(),
            weather: Some(weather.into()),
            sweep_setting: None,
        }
    }

    /// A sweep entry: run `scene_name` after applying `value` for
    /// `setting_key` live (applied before the run starts — no checkpoint
    /// teleport, unlike [`Self::matrix`]).
    pub fn sweep(
        scene_name: impl Into<String>,
        setting_key: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        Self {
            scene_name: scene_name.into(),
            weather: None,
            sweep_setting: Some((setting_key.into(), value.into())),
        }
    }

    /// A weather × settings matrix entry: run `scene_name` under `weather`
    /// (applied frozen through the checkpoint path, like [`Self::matrix`])
    /// AFTER applying `value` for `setting_key` live (like [`Self::sweep`]).
    /// `advance_suite_if_active` already applies `sweep_setting` before
    /// `weather` for every entry, so carrying both on one entry — rather than
    /// needing a third apply path — is enough to cross the two conditions.
    pub fn weather_sweep(
        scene_name: impl Into<String>,
        weather: impl Into<String>,
        setting_key: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        Self {
            scene_name: scene_name.into(),
            weather: Some(weather.into()),
            sweep_setting: Some((setting_key.into(), value.into())),
        }
    }
}

pub struct App {
    pub config: AppConfig,
    /// Per-install promotion state for the bundled [`crate::location_catalog`]
    /// — which rows have earned ViceBench's own Confirmed status. Loaded
    /// once at startup like `config`, but kept in its own file/struct since
    /// it's unrelated app state, not configuration (see
    /// `crate::location_confirmations`'s module docs).
    pub location_confirmations: crate::location_confirmations::ConfirmedLocations,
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
    /// Suite entries still to run, when a suite ("Run full reference suite",
    /// an A/B "Run N×", or a run matrix) is driving the Dashboard rather than a
    /// single manual Start. Each entry carries the scene NAME (not an index —
    /// `refresh_scenes` re-sorts by `created_at`, which would shift indices and
    /// run the wrong scenes) and, for a matrix entry, the weather to apply.
    /// Empty when no suite is in progress.
    pub suite_queue: std::collections::VecDeque<SuiteEntry>,
    /// True for the whole suite, from the first scene through the last
    /// — distinct from `suite_queue` being momentarily empty between
    /// queuing and the first scene actually starting.
    pub suite_active: bool,
    /// How many runs the active suite has in total — the reference suite is
    /// always three, an A/B suite is the session's repetition count, a run
    /// matrix is weather-count × repetitions. The wire's "scene X of Y" needs
    /// it (the queue only holds what's LEFT). Set when the suite is queued,
    /// kept while it runs, cleared when it ends or is cancelled.
    pub suite_total: usize,
    /// Which kind of suite is active (see [`SuiteKind`]) — `None` whenever
    /// `suite_active` is `false`. On completion the notify text is picked by
    /// matching this (the A/B variant's session id drives its verdict
    /// computation instead of the reference-suite line). Cleared when the
    /// suite ends or is cancelled.
    pub suite_kind: Option<SuiteKind>,
    /// The settings of the sweep pass that's running or next, and only that
    /// one value of them. The game is launched with it.
    pub sweep_pass: Option<input_macro::CreatorSettings>,
    /// By when the game should have closed for the next scene of a suite.
    pub suite_close_by: Option<Instant>,
    /// What the settings file looked like when it was last read, and when it
    /// was last looked at. See [`App::follow_settings_file`].
    pub settings_seen: Option<(PathBuf, Option<std::time::SystemTime>)>,
    pub settings_looked_at: Option<Instant>,
    /// It has changed since the frontend was last told.
    pub settings_changed: bool,
    /// Settings were saved with the game open. It doesn't know them yet.
    pub settings_saved_in_game: bool,
    /// The suite is waiting for the game to close: the next scene can't run in
    /// the session that's open.
    pub suite_waiting: bool,
    /// A scene ended while its replay was still winding down: advance as soon
    /// as it has.
    pub suite_advance_due: bool,

    /// The weather a matrix/weather-settings-matrix pass is about to apply
    /// (or just applied), staged by [`Self::advance_suite_if_active`] right
    /// before the checkpoint-with-weather call and taken by
    /// [`Self::start_benchmark`] (or [`Self::begin_layer_run`]) onto
    /// [`ActiveRun::matrix_weather`] — the same hand-off `active_ab` does for
    /// `ab_test_id`/`arm_id`, just staged a step earlier since the weather
    /// apply/teleport happens before Start is actually called. `None` for
    /// every other suite kind and for ordinary runs; cleared (taken) the
    /// moment a run actually starts, so a later non-weather start never
    /// inherits a stale value.
    pub pending_matrix_weather: Option<String>,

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
    /// An install found the game's files in use. It's finished once the game is
    /// closed (see [`crate::layer_finder`]).
    pub setup_waiting: bool,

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

    /// True once [`Self::reopen_onboarding`] has brought the dismissed banner
    /// back this session. Runtime-only (never persisted, never on the wire):
    /// it suppresses [`Self::onboarding_tick`]'s auto-dismiss so the banner the
    /// person explicitly asked for stays until they ✕ it again, instead of
    /// flashing back on and off every tick while all steps are done.
    pub onboarding_reopened: bool,

    pub message: Option<(String, MessageKind, Instant)>,
}

impl App {
    /// A relaunch on its way to a run, as opposed to one that only waits for
    /// the game to close so it can put things back.
    pub(crate) fn relaunching(&self) -> bool {
        self.relaunch_transition_in_flight
            || self
                .pending_creator_run
                .as_ref()
                .is_some_and(|p| p.phase != CreatorRunPhase::Running)
    }

    /// True when ANY run-affecting work is in flight: an active benchmark, a
    /// replay/recording, an active suite, a pending creator run, or a
    /// checkpoint apply. The auto-apply gate ([`crate::layer_freshness`]) uses
    /// this — deliberately stricter than the plain "is a benchmark running"
    /// check the Start/Stop gates use — because a registry swap landing
    /// between suite items would silently break suite comparability (exactly
    /// what the A/B fairness enforcement protects).
    pub(crate) fn is_busy(&self) -> bool {
        self.active_run.is_some()
            || self.input.is_playing()
            || self.suite_active
            || self.pending_creator_run.is_some()
            || self.checkpoint_apply_in_flight
            || self.pending_checkpoint_apply.is_some()
    }

    // `new()` runs real startup work (config load, GPU probe, monitor and
    // store setup), so a `Default` impl would be misleading — allow the lint.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let (mut config, config_warning) = AppConfig::load();
        let location_confirmations = crate::location_confirmations::ConfirmedLocations::load();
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
                .unwrap_or(LayerId::VODKA.caption_marker()),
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
        monitor.set_presentmon(config.presentmon(), config.presentmon_template.clone());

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
        // Sweep collector staging dirs a crashed/killed previous session left
        // behind under the output dir (see
        // `collector::sweep_orphaned_collector_staging`'s doc comment) — the
        // save/discard paths clean their own staging dir, but none runs if the
        // process dies mid-run. No run is active at startup, so every staging
        // dir present belongs to a previous session. Best-effort and silent
        // beyond the error log, like the -DataRoot sweep above.
        let staging_swept =
            crate::collector::sweep_orphaned_collector_staging(&config.output_dir_abs());
        if !staging_swept.is_empty() {
            eprintln!(
                "app: removed {} orphaned collector staging dir(s) left by a previous session: {}",
                staging_swept.len(),
                staging_swept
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
        if let Some(msg) = input.set_game_menu_hotkey(config.game_menu_hotkey.as_deref()) {
            startup_warnings.push(msg);
        }
        if let Some(msg) = input.set_cam_waypoint_hotkey(config.cam_waypoint_hotkey.as_deref()) {
            startup_warnings.push(msg);
        }
        if let Some(msg) =
            input.set_undo_cam_waypoint_hotkey(config.undo_cam_waypoint_hotkey.as_deref())
        {
            startup_warnings.push(msg);
        }
        if let Some(msg) = input.set_cam_waypoint_leg_increase_hotkey(
            config.cam_waypoint_leg_increase_hotkey.as_deref(),
        ) {
            startup_warnings.push(msg);
        }
        if let Some(msg) = input.set_cam_waypoint_leg_decrease_hotkey(
            config.cam_waypoint_leg_decrease_hotkey.as_deref(),
        ) {
            startup_warnings.push(msg);
        }
        if let Some(msg) =
            input.set_freecam_overlay_detail_hotkey(config.freecam_overlay_detail_hotkey.as_deref())
        {
            startup_warnings.push(msg);
        }
        input.set_mid_idle_trim_ms((config.mid_recording_idle_trim_s.max(0.0) * 1000.0) as u64);
        // Scout-mode waypoint sampling polls this plugin dir during recordings;
        // `None` (plugin not installed) just means recordings carry no waypoints.
        input.set_scout_plugin_dir(config.vicehook_plugin_dir.clone());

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
            location_confirmations,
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
            suite_kind: None,
            sweep_pass: None,
            suite_close_by: None,
            settings_seen: None,
            settings_looked_at: None,
            settings_changed: false,
            settings_saved_in_game: false,
            suite_waiting: false,
            suite_advance_due: false,
            pending_matrix_weather: None,
            hud_enabled: false,
            plugin_overlay_on: false,
            plugin_install_in_flight: false,
            setup_waiting: false,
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
            onboarding_reopened: false,
            message: None,
        };
        // A corrupt config file reset everything to defaults — tell the person
        // instead of letting them wonder where their settings went. Bad
        // hotkey names and an unreadable settings.ini join the same warning.
        if let Some(warning) = config_warning {
            startup_warnings.push(warning);
        }
        // A corrupt/invalid runtime layer list (see `runtime_registry`) joins
        // the same warning, so a bad hand-edit of `layers.json` is surfaced
        // instead of silently dropping the layer.
        for warning in crate::runtime_registry::take_startup_warnings() {
            startup_warnings.push(warning);
        }
        if !startup_warnings.is_empty() {
            app.notify(startup_warnings.join(" "), MessageKind::Warn);
        }
        app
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
        location_confirmations: crate::location_confirmations::ConfirmedLocations::default(),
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
        suite_kind: None,
        sweep_pass: None,
        suite_close_by: None,
        settings_seen: None,
        settings_looked_at: None,
        settings_changed: false,
        settings_saved_in_game: false,
        suite_waiting: false,
        suite_advance_due: false,
        pending_matrix_weather: None,
        hud_enabled: false,
        plugin_overlay_on: false,
        plugin_install_in_flight: false,
        setup_waiting: false,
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
        onboarding_reopened: false,
        message: None,
    }
}

/// `epoch_app` with a selected scene carrying a captured starting state
/// and a plugin folder configured — the minimum for `checkpoint_prepare`
/// to have something to attempt — with the game open.
#[cfg(test)]
pub(crate) fn checkpointed_epoch_app() -> App {
    let mut app = epoch_app();
    app.monitor.set_attached_for_test(true);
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
mod tests;

/// Multi-threaded integration tests for the run lifecycle: the checkpoint
/// gate races (finish vs confirm vs cancel), suite progression, recording
/// status transitions, and concurrent mutations under the state mutex.
/// Sibling of `tests` so it can reach the private `ActiveRun` fields and the
/// `pub(super)` suite/checkpoint helpers.
#[cfg(test)]
mod lifecycle_tests;
