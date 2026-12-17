//! Application state: persisted settings, the live monitor/input engine,
//! and everything each tab needs. This module owns the state machine only —
//! polling the monitor, advancing an active run, and the onboarding
//! checklist. Drawing and navigation live in the Tauri frontend; the
//! telemetry thread and the command surface drive the methods below.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};

use crate::{
    ab_test::{self, AbAxis, AbTestStore, ActiveAb},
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

// ── HUD overlay customization ────────────────────────────────────────────

/// Which screen corner the HUD overlay is anchored to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HudCorner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// A stat tile the HUD overlay can show. Declaration order is the default
/// arrangement; the persisted [`HudConfig::tiles`] carries the person's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HudTileId {
    Fps,
    Frame,
    Cpu,
    Vram,
    Ram,
    Hitches,
}

impl HudTileId {
    /// All tile ids in default order — the arrangement a fresh config gets,
    /// and the order missing tiles are appended in during `sanitize`.
    pub const ALL: [Self; 6] = [
        Self::Fps,
        Self::Frame,
        Self::Cpu,
        Self::Vram,
        Self::Ram,
        Self::Hitches,
    ];
}

/// One tile in the persisted arrangement: which tile, and whether it shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HudTile {
    pub id: HudTileId,
    pub visible: bool,
}

/// Opacity/scale bounds for the HUD overlay. `sanitize` clamps to these; the
/// App-settings NumberRows hardcode the same numbers on the frontend.
pub const HUD_OPACITY_MIN: f64 = 0.2;
pub const HUD_OPACITY_MAX: f64 = 1.0;
pub const HUD_SCALE_MIN: f64 = 0.5;
pub const HUD_SCALE_MAX: f64 = 2.0;

/// Everything configurable about the HUD overlay's appearance. Lives inside
/// [`AppConfig`]; the overlay window reads it when it opens, and
/// `save_app_config` re-applies it live — geometry directly, tiles/opacity
/// via the `"hud-config"` event the HUD frontend listens for.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HudConfig {
    pub corner: HudCorner,
    /// 0.2–1.0 — the overlay's opacity. CSS-side: the window itself is
    /// transparent, the content fades with this.
    pub opacity: f64,
    /// 0.5–2.0 — the overlay's scale. The window is resized to
    /// `base × scale` and the content is CSS-scaled to match.
    pub scale: f64,
    /// Tile arrangement + visibility, in display order.
    pub tiles: Vec<HudTile>,
}

impl Default for HudConfig {
    fn default() -> Self {
        Self {
            corner: HudCorner::default(),
            opacity: 1.0,
            scale: 1.0,
            tiles: HudTileId::ALL
                .iter()
                .map(|&id| HudTile { id, visible: true })
                .collect(),
        }
    }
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
    /// The HUD overlay's appearance: screen corner, opacity, scale, and
    /// which stat tiles show (and in what order).
    pub hud: HudConfig,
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
            checkpoint_settle_s: 5.0,
            vram_adapter_index: 0,
            recording_hotkey: Some("F10".to_string()),
            output_dir: PathBuf::from("benchmark-runs"),
            scenes_dir: PathBuf::from("scenes"),
            reference_scenes_dir: PathBuf::from("reference-scenes"),
            loop_scene_to_fill_duration: true,
            mid_recording_idle_trim_s: 0.0,
            hud: HudConfig::default(),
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

    /// Loads the config, returning it plus an optional warning for the case
    /// where the file EXISTS but couldn't be parsed (a corrupt/hand-edited
    /// file). A missing file is normal (first launch) and returns no warning;
    /// a corrupt one silently resetting to defaults would lose the person's
    /// paths/hotkey/durations without explanation, so we surface it.
    pub fn load() -> (Self, Option<String>) {
        let mut corrupt_warning: Option<String> = None;
        let mut config: Self = match std::fs::read_to_string(Self::config_path()) {
            // No file yet — first launch; defaults are correct, nothing lost.
            Err(_) => Self::default(),
            Ok(text) => match serde_json::from_str(&text) {
                Ok(cfg) => cfg,
                Err(e) => {
                    corrupt_warning = Some(format!(
                        "vicebench-config.json couldn't be read ({e}) — starting from default settings. \
                         Your previous settings may still be recoverable from that file."
                    ));
                    Self::default()
                }
            },
        };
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
        (config, corrupt_warning)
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
        Runner::ALL
            .into_iter()
            .find(|runner| runner.autodetect_root().is_some())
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
        if let Some(runner) = self.runner
            && self.root_slot(runner).is_none()
        {
            *self.root_slot(runner) = runner.autodetect_root();
        }
    }

    /// Points the watched process at the layer in effect's default, but
    /// only while it's still on some layer's default — a name the person
    /// typed by hand is never overwritten by a switch.
    pub fn sync_target_exe_to_runner(&mut self) {
        if let Some(runner) = self.active_runner()
            && Runner::ALL
                .iter()
                .any(|r| self.target_exe == r.default_target_exe())
        {
            self.target_exe = runner.default_target_exe().to_string();
        }
    }

    /// Persists the config to disk. Returns an error if serialization or the
    /// write fails (e.g. a locked file, a full disk, or a non-finite float
    /// that `serde_json` can't represent) so callers can tell the user their
    /// settings didn't actually save — instead of silently pretending they did.
    pub fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Couldn't save settings: {e}"))?;
        std::fs::write(Self::config_path(), text)
            .map_err(|e| format!("Couldn't write the settings file: {e}"))?;
        Ok(())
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
        // `0.0` means "no settle wait — start right away" and stays 0; NaN/inf
        // fall back to the default. Capped at a minute: a longer wait is just
        // dead time before every checkpointed run, and the point of the window
        // is to cover teleport streaming, not to idle indefinitely.
        self.checkpoint_settle_s = clamp_secs(self.checkpoint_settle_s, 0.0, 60.0, 5.0);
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
    /// The layer this run was started under, captured here (not at finish)
    /// so the record can't be mis-attributed if the pick changes mid-run.
    pub runner: Option<crate::runner::Runner>,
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
    /// ([`apply_checkpoint`]) is actively teleporting the player. Both start
    /// paths set this just before the round-trip and [`Self::checkpoint_finish`]
    /// clears it when the round-trip returns. [`crate::commands::confirm_checkpoint`]
    /// refuses while it's set: starting the benchmark now would let the
    /// in-flight teleport land mid-run and corrupt the recording.
    pub checkpoint_apply_in_flight: bool,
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
        input.set_hotkey(config.recording_hotkey.as_deref());
        input.set_mid_idle_trim_ms((config.mid_recording_idle_trim_s.max(0.0) * 1000.0) as u64);

        let run_store = RunStore::new(config.output_dir_abs());
        let ab_store = AbTestStore::new(config.output_dir_abs().join("ab-tests"));
        let history = run_store.list();
        let scenes = input_macro::Macro::list(&config.scenes_dir_abs());

        let settings_path = config.resolve_settings_ini_path();
        let settings_values = match (config.active_runner(), settings_path.as_deref()) {
            (Some(runner), Some(path)) => settings_ini::load(runner, path).unwrap_or_default(),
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
            checkpoint_settle_until: None,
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
        };
        // A corrupt config file reset everything to defaults — tell the person
        // instead of letting them wonder where their settings went.
        if let Some(warning) = config_warning {
            app.notify(warning, MessageKind::Warn);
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
        self.history = self.run_store.list();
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
                .unwrap_or("the game");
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
        self.active_run = Some(ActiveRun {
            scene_name: scene.name.clone(),
            scene_starting_checkpoint: scene.starting_checkpoint.clone(),
            scene_requires_mods: scene.requires_mods.clone(),
            scene_macro_hash: scene.content_hash(),
            runner: self.config.active_runner(),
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

    pub fn stop_benchmark(&mut self, save: bool) {
        self.input.stop_playback();
        let Some(run) = self.active_run.take() else {
            return;
        };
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
        let launch_summary = launcher_config_path
            .as_deref()
            .and_then(config_snapshot::read)
            .and_then(|c| config_snapshot::summarize_launch_options(&c.launch))
            .or_else(|| {
                self.config
                    .active_runner()
                    .and_then(|r| {
                        self.config
                            .active_root()
                            .and_then(|root| r.resolve_settings_ini(root))
                    })
                    .and_then(|p| config_snapshot::summarize_settings_ini(&p))
            });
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
            runner: run.runner,
            started_at: chrono::Local::now().to_rfc3339(),
            duration_s: run.elapsed().as_secs_f64(),
            frame_source: self.monitor.frame_source_kind(),
            target_exe: self.config.target_exe.clone(),
            build,
            driver_version: (!self.driver_label.trim().is_empty())
                .then(|| self.driver_label.trim().to_string()),
            hardware: self.hardware.clone(),
            settings_snapshot: self.settings_values.clone(),
            launch_summary,
            ab_test_id: self.active_ab.as_ref().map(|ab| ab.test_id.clone()),
            arm_id: self.active_ab.as_ref().map(|ab| ab.arm_id.clone()),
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
            // Check that the scene exists, but queue the name (not the index)
            // so the queue survives a refresh_scenes re-sort.
            if !self.scenes.iter().any(|(_, m)| m.name == tpl.name) {
                self.notify(
                    format!(
                        "Can't start the reference suite — no saved scene named \"{}\" yet.",
                        tpl.name
                    ),
                    MessageKind::Warn,
                );
                return;
            }
            queue.push_back(tpl.name.to_string());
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
        self.checkpoint_settle_until = None;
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
        let Some(name) = self.suite_queue.pop_front() else {
            self.suite_active = false;
            self.notify(
                "Reference suite complete — all three scenes recorded in History.",
                MessageKind::Info,
            );
            return;
        };
        // Resolve the name to the current index (the list may have re-sorted
        // since the suite was queued). If the scene was deleted mid-suite,
        // skip it and try the next one.
        let Some(i) = self.scenes.iter().position(|(_, m)| m.name == name) else {
            self.notify(
                format!("Scene \"{name}\" was deleted mid-suite — skipping."),
                MessageKind::Warn,
            );
            self.advance_suite_if_active(); // recurse to try the next scene
            return;
        };
        self.selected_scene = Some(i);
        let needs_checkpoint = self
            .scenes
            .get(i)
            .is_some_and(|(_, m)| !m.starting_checkpoint.trim().is_empty());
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
        let repo_relative = self
            .config
            .active_root()
            .map(|root| root.join(&self.config.reference_scenes_dir));
        let pack_dir = if exe_relative.is_dir() {
            exe_relative
        } else if let Some(repo_dir) = repo_relative.filter(|d| d.is_dir()) {
            repo_dir
        } else {
            exe_relative
        };
        match crate::scene_templates::install_reference_pack(
            &pack_dir,
            &self.config.scenes_dir_abs(),
        ) {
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
                    format!(
                        "Installed {installed} reference scene(s); kept your own version of: {}.",
                        skipped.join(", ")
                    )
                };
                self.notify(msg, MessageKind::Info);
            }
            Err(e) => self.notify(
                format!("Couldn't install the reference scene pack: {e:#}"),
                MessageKind::Error,
            ),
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
        // A fresh attempt supersedes any settle window a previous one armed.
        self.checkpoint_settle_until = None;
        // Start a fresh checkpoint epoch and carry it inside the apply, so a
        // cancel landing during the unlocked plugin round-trip can invalidate
        // it (see `checkpoint_finish`). Bumping here (not just on cancel) also
        // makes a double-Start keep only the latest attempt's outcome: the
        // superseded attempt carries the OLD epoch, which no longer matches.
        self.checkpoint_gen += 1;
        let state = self
            .selected_scene
            .and_then(|i| self.scenes.get(i))
            .and_then(|(_, m)| m.scene_state.clone())?;
        let vicehook_dir = self.config.vicehook_plugin_dir.clone();
        let addon_dir = self.config.kerosene_addon_dir.clone();

        // Resolve the scene's vehicle and pair it with the addon folder (see
        // `resolve_checkpoint_vehicle`); the result feeds the apply below.
        let (vehicle, vehicle_unavailable) = resolve_checkpoint_vehicle(&state, addon_dir);

        // Nothing to attempt at all: no plugin folder, no vehicle, and no
        // vehicle problem to report. (A scene that declares an unspawnable
        // vehicle still returns `Some` so `apply_checkpoint` surfaces the
        // explicit warning rather than silently skipping it.)
        if vicehook_dir.is_none() && vehicle.is_none() && vehicle_unavailable.is_none() {
            return None;
        }
        Some(CheckpointApply {
            epoch: self.checkpoint_gen,
            vicehook_dir,
            scene_state: state,
            vehicle,
            vehicle_unavailable,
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
        // A verified landing auto-confirms: instead of leaving the manual
        // "in position?" gate armed for a click, arm a settle window. The world
        // streams in around the teleport during it and those samples are never
        // scored (no `active_run` exists yet), so post-teleport asset loading
        // can't skew the results; the telemetry thread then starts the measured
        // run on its own once the window expires. A failed apply leaves the
        // manual gate so the person can set the scene up by hand. Captured
        // before the move so `result` isn't borrowed after it's stored.
        let landed = matches!(result, Ok(()));
        self.scene_state_auto_apply_result = Some(result);
        if landed {
            self.checkpoint_settle_until = Some(Instant::now() + self.config.checkpoint_settle());
        }
    }

    /// True when a verified checkpoint's settle window has expired and the gate
    /// is still armed — i.e. the moment the auto-confirm path should start the
    /// measured run. The telemetry thread checks this each tick. False when no
    /// settle is pending, the gate was already confirmed/cancelled, or the
    /// window hasn't elapsed yet.
    pub fn checkpoint_settle_due(&self) -> bool {
        self.checkpoint_confirm_pending
            && self
                .checkpoint_settle_until
                .is_some_and(|t| Instant::now() >= t)
    }

    /// The auto-confirm half of a checkpointed Start, driven by the telemetry
    /// thread once the settle window expires: starts the measured run on its
    /// own, mirroring [`crate::commands::confirm_checkpoint`]'s start path
    /// (same re-entry guard, same suite bookkeeping). A no-op if the gate isn't
    /// armed or a benchmark/replay is already going, so a stale tick can never
    /// double-start.
    pub fn settle_complete_start(&mut self) {
        if !self.checkpoint_confirm_pending {
            return;
        }
        if self.active_run.is_some() || self.input.is_playing() {
            return;
        }
        self.checkpoint_settle_until = None;
        self.checkpoint_confirm_pending = false;
        // `start_benchmark` raises its own "Benchmark started." toast, so no
        // separate notify here — the countdown banner disappearing and the run
        // appearing is the feedback.
        self.start_benchmark();
        self.fail_suite_if_start_failed();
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
    }

    // ── Onboarding ──────────────────────────────────────────────────────
    // The thin, three-step "getting started" strip: point at the layer,
    // get a scene, run a benchmark. The frontend renders it as a banner;
    // navigation is frontend-owned, so steps carry tab-id strings rather
    // than a Rust enum.

    /// The three steps, each with its done-flag and the tab id a click
    /// should jump to.
    pub fn onboarding_steps(&self) -> Vec<OnboardingStep> {
        let layer = self
            .config
            .active_runner()
            .map(|r| r.display_name())
            .unwrap_or("the game");
        vec![
            OnboardingStep {
                label: format!("Point VIceBench at your {layer} folder"),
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
        self.onboarding_steps()
            .iter()
            .find(|s| !s.done)
            .map(|s| s.tab)
    }

    /// Locks in a permanent dismissal the moment all three steps are done,
    /// so the banner never flickers back on later (e.g. if history were
    /// ever cleared). Called by the telemetry thread each tick.
    pub fn onboarding_tick(&mut self) {
        if !self.config.onboarding_dismissed && self.onboarding_steps().iter().all(|s| s.done) {
            self.config.onboarding_dismissed = true;
            if let Err(e) = self.config.save() {
                self.notify(e, MessageKind::Error);
            }
        }
    }

    /// The banner's ✕: hide it for good.
    pub fn dismiss_onboarding(&mut self) {
        self.config.onboarding_dismissed = true;
        if let Err(e) = self.config.save() {
            self.notify(e, MessageKind::Error);
        }
    }
}

/// Resolves a checkpointed scene's vehicle to a model key and pairs it with
/// the Kerosene addon folder — the pure half of [`App::checkpoint_prepare`]'s
/// vehicle handling, kept free of `App` state so it can be unit-tested.
///
/// A captured key wins over an authored name; the name goes through the
/// verified catalog ([`crate::vehicle_catalog::resolve`], cheap enough to run
/// under the state lock). A name that can't be resolved is a hard error,
/// recorded so the confirm row reports it instead of silently spawning
/// nothing. A resolved key with no addon folder configured is reported the
/// same way — the spawn can't happen, and the bare-plugin scene-state step
/// is unaffected either way. The two outputs are mutually exclusive: a
/// spawnable `vehicle` and a `vehicle_unavailable` reason never coexist.
/// A resolved vehicle ready to spawn: (addon_dir, model_key, x, y, z, heading).
type VehicleSpawn = (PathBuf, u64, f32, f32, f32, f32);

fn resolve_checkpoint_vehicle(
    state: &crate::input_macro::SceneState,
    addon_dir: Option<PathBuf>,
) -> (Option<VehicleSpawn>, Option<String>) {
    let mut vehicle_unavailable: Option<String> = None;
    let mut resolved_key = state.vehicle_model_key;
    if resolved_key.is_none()
        && let Some(name) = state
            .vehicle_name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
    {
        match crate::vehicle_catalog::resolve(name) {
            Ok(key) => resolved_key = Some(key),
            Err(e) => {
                vehicle_unavailable = Some(format!(
                    "the scene's vehicle \"{name}\" couldn't be resolved: {e}"
                ))
            }
        }
    }

    let vehicle = match resolved_key {
        Some(key) => {
            if vehicle_unavailable.is_none() && addon_dir.is_none() {
                vehicle_unavailable = Some(
                    "this scene needs a vehicle, but no Kerosene addon folder is configured — set one in App settings, or spawn + Capture Vehicle"
                        .to_string(),
                );
            }
            addon_dir.map(|dir| (dir, key, state.x, state.y, state.z, state.heading))
        }
        None => None,
    };
    (vehicle, vehicle_unavailable)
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
    pub vehicle: Option<VehicleSpawn>,
    /// Set when the scene declares a vehicle that can't be spawned this attempt:
    /// either its authored name didn't resolve to a model key, or the Kerosene
    /// addon folder isn't configured. Carried so [`apply_checkpoint`] turns the
    /// otherwise-`Ok` result into a clear `Err` instead of silently skipping the
    /// vehicle (the bare-plugin scene-state step is unaffected).
    pub vehicle_unavailable: Option<String>,
}

/// Replays a checkpointed scene's captured starting state into the game:
/// position/weather/wanted level/weapon/god mode via the bare ViceBenchNatives
/// plugin, then — if the scene also captured a vehicle — respawns that exact
/// vehicle via the Kerosene addon. Stops at the first failure, same as
/// [`crate::vicehook_plugin::apply_scene_state`]. This is the blocking file-poll
/// half of a checkpointed start; callers run it with the App lock RELEASED so a
/// slow/absent plugin can't freeze telemetry and the rest of the command surface.
///
/// After the scene-state call succeeds it also verifies the landing actually
/// took (Gap #5): the plugin reporting success isn't proof the teleport landed,
/// so the player's position is read back and compared against the captured spot
/// within tolerance. That verification is NON-FATAL for the vehicle step — a
/// failed landing is still reported as the apply's `Err`, but the vehicle spawn
/// (independent of where the player ended up) still runs. A scene that declares
/// a vehicle that can't be spawned (unresolved name, or no addon folder) is
/// reported explicitly via [`CheckpointApply::vehicle_unavailable`] instead of
/// being silently skipped.
pub fn apply_checkpoint(apply: &CheckpointApply) -> Result<(), String> {
    let mut result: Result<(), String> = Ok(());
    // Whether the bare-plugin scene-state call itself failed. It gates the
    // vehicle step (stop-at-first-failure ordering); a position-verification
    // failure does NOT gate it, since the spawn is independent of where the
    // player ended up.
    let mut scene_state_failed = false;
    if let Some(dir) = &apply.vicehook_dir {
        match crate::vicehook_plugin::apply_scene_state(dir, &apply.scene_state) {
            Ok(()) => result = verify_scene_landed(dir, &apply.scene_state),
            Err(e) => {
                scene_state_failed = true;
                result = Err(format!("{e:#}"));
            }
        }
    }
    // Vehicle step. Skipped only when the scene-state call itself failed; a
    // verification failure does not skip it.
    if !scene_state_failed {
        // The scene declares a vehicle that can't be spawned this attempt
        // (unresolved name, or no addon folder configured): report it explicitly
        // rather than silently skipping the vehicle.
        if let Some(reason) = &apply.vehicle_unavailable
            && result.is_ok()
        {
            result = Err(reason.clone());
        }
        if let Some((addon_dir, key, x, y, z, heading)) = &apply.vehicle {
            let spawned =
                crate::kerosene_addon_plugin::spawn_vehicle(addon_dir, *key, *x, *y, *z, *heading)
                    .map_err(|e| format!("{e:#}"));
            if result.is_ok() {
                result = spawned;
            }
        }
    }
    result
}

/// Position tolerance for the "did the scene actually land?" check (Gap #5).
/// The plugin's teleport is instant, so a landed player should be essentially
/// exactly at the captured spot; 2.0 units of slack absorbs f32 round-trip
/// noise and a nudge from the game's own physics on the first frame.
const POSITION_TOLERANCE: f32 = 2.0;
/// Heading slack in radians (~8.6°): the game's heading can drift slightly
/// between the teleport and the read-back, and a capture a hair off still reads
/// as "facing the right way".
const HEADING_TOLERANCE: f32 = 0.15;

/// 3D distance between two (x, y, z) positions; the heading component of the
/// tuples is ignored.
fn position_distance(a: &(f32, f32, f32, f32), b: &(f32, f32, f32, f32)) -> f32 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    let dz = a.2 - b.2;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Smallest absolute angle between two headings, wrapping across ±π so that
/// e.g. 3.1 and -3.1 read as ~0.2 apart rather than ~6.2.
fn heading_delta(a: f32, b: f32) -> f32 {
    let tau = 2.0 * std::f32::consts::PI;
    let d = (a - b).abs() % tau;
    if d > std::f32::consts::PI { tau - d } else { d }
}

/// True when the player's actual (x, y, z, heading) is within tolerance of the
/// scene's captured (x, y, z, heading): position within [`POSITION_TOLERANCE`]
/// units AND heading within [`HEADING_TOLERANCE`] radians.
fn position_landed(expected: &(f32, f32, f32, f32), actual: &(f32, f32, f32, f32)) -> bool {
    position_distance(expected, actual) <= POSITION_TOLERANCE
        && heading_delta(expected.3, actual.3) <= HEADING_TOLERANCE
}

/// Reads the player's position back through the bare plugin and confirms it
/// matches the scene's captured start (Gap #5). Turns an otherwise-`Ok` scene
/// apply into a clear `Err` when the player didn't actually land where the scene
/// says it should.
fn verify_scene_landed(dir: &Path, scene: &crate::input_macro::SceneState) -> Result<(), String> {
    let expected = (scene.x, scene.y, scene.z, scene.heading);
    match crate::vicehook_plugin::get_position(dir) {
        Ok(actual) => {
            if position_landed(&expected, &actual) {
                Ok(())
            } else {
                let d = position_distance(&expected, &actual);
                Err(format!(
                    "scene setup didn't land — player is {d:.1} units from the captured position; set it up manually"
                ))
            }
        }
        Err(e) => Err(format!(
            "scene setup didn't land — couldn't read the player's position back to verify: {e:#}"
        )),
    }
}

#[cfg(test)]
mod tests {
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
    #[test]
    fn duration_getters_never_panic_on_bad_config() {
        let mut config = AppConfig::default();
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, 1e30] {
            config.benchmark_duration_s = bad;
            config.pre_roll_s = bad;
            config.checkpoint_settle_s = bad;
            let _ = config.benchmark_duration();
            let _ = config.pre_roll();
            let _ = config.checkpoint_settle();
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
            checkpoint_settle_until: None,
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

    /// Gap #5 tolerance check: a player who landed essentially at the captured
    /// spot (within f32 noise) counts as landed.
    #[test]
    fn position_landed_accepts_a_spot_within_tolerance() {
        let expected = (100.0, 200.0, 30.0, 1.5);
        // ~0.8 units away and 0.05 rad off — well inside both tolerances.
        let actual = (100.5, 200.5, 30.4, 1.55);
        assert!(position_landed(&expected, &actual));
    }

    /// A player who landed far from the captured position is NOT landed.
    #[test]
    fn position_landed_rejects_a_spot_beyond_tolerance() {
        let expected = (100.0, 200.0, 30.0, 1.5);
        let actual = (110.0, 200.0, 30.0, 1.5); // 10 units away, heading fine
        assert!(!position_landed(&expected, &actual));
    }

    /// Position within tolerance but heading off by more than the slack is NOT
    /// landed — the scene faces the wrong way.
    #[test]
    fn position_landed_rejects_a_heading_beyond_tolerance() {
        let expected = (100.0, 200.0, 30.0, 1.5);
        let actual = (100.0, 200.0, 30.0, 2.0); // 0.5 rad off (> 0.15)
        assert!(!position_landed(&expected, &actual));
    }

    /// Heading wraps across ±π: 3.0 and -3.0 sit on opposite sides of the
    /// boundary but point the same way, so the gap is ~0.28 rad, not ~6.0.
    #[test]
    fn heading_delta_wraps_across_pi() {
        let d = heading_delta(3.0, -3.0);
        assert!(d > 0.2 && d < 0.3, "expected ~0.28, got {d}");
        // Identical headings are zero apart.
        assert_eq!(heading_delta(1.0, 1.0), 0.0);
    }

    /// The distance helper measures the 3D gap and ignores heading.
    #[test]
    fn position_distance_is_3d_and_ignores_heading() {
        let a = (0.0, 0.0, 0.0, 9.9);
        let b = (3.0, 4.0, 0.0, 0.1);
        assert_eq!(position_distance(&a, &b), 5.0);
    }

    // ── checkpoint vehicle resolution ───────────────────────────────────

    /// A captured key is taken as-is — the authored name is never consulted,
    /// so even a garbage name alongside a captured key changes nothing.
    #[test]
    fn a_captured_vehicle_key_wins_over_the_authored_name() {
        let addon_dir = PathBuf::from("kerosene-addons");
        let state = crate::input_macro::SceneState {
            vehicle_model_key: Some(0x96F79E5E3405B7E9),
            vehicle_name: Some("definitely not a vehicle".to_string()),
            x: 1.0,
            y: 2.0,
            z: 3.0,
            heading: 0.5,
            ..Default::default()
        };

        let (vehicle, unavailable) = resolve_checkpoint_vehicle(&state, Some(addon_dir.clone()));
        assert_eq!(
            vehicle,
            Some((addon_dir, 0x96F79E5E3405B7E9, 1.0, 2.0, 3.0, 0.5))
        );
        assert!(
            unavailable.is_none(),
            "a captured key never needs a name lookup, so nothing can fail"
        );
    }

    /// A name-only scene resolves through the verified catalog — trimmed and
    /// case-insensitive — and the resolved key pairs with the addon folder.
    #[test]
    fn an_authored_name_resolves_through_the_verified_catalog() {
        let addon_dir = PathBuf::from("kerosene-addons");
        let state = crate::input_macro::SceneState {
            vehicle_name: Some("  COQUETTE4  ".to_string()),
            ..Default::default()
        };

        let (vehicle, unavailable) = resolve_checkpoint_vehicle(&state, Some(addon_dir.clone()));
        let expected_key = crate::vehicle_catalog::resolve("coquette4").unwrap();
        assert_eq!(
            vehicle.map(|v| v.1),
            Some(expected_key),
            "the name resolves to the catalog's verified key"
        );
        assert!(unavailable.is_none());
    }

    /// A name that isn't in the catalog at all is a hard error, not a silent
    /// skip: no spawn, and a reason carrying the name.
    #[test]
    fn an_unresolvable_vehicle_name_is_reported_not_spawned() {
        let state = crate::input_macro::SceneState {
            vehicle_name: Some("not_a_real_vehicle_xyz".to_string()),
            ..Default::default()
        };

        let (vehicle, unavailable) =
            resolve_checkpoint_vehicle(&state, Some(PathBuf::from("kerosene-addons")));
        assert!(vehicle.is_none());
        let reason = unavailable.expect("an unresolvable name must be reported");
        assert!(
            reason.contains("not_a_real_vehicle_xyz"),
            "the reason carries the name: {reason}"
        );
    }

    /// A name that IS in the catalog but has no verified key is reported too
    /// (only explicit-override rows carry verified keys — see the catalog's
    /// module docs).
    #[test]
    fn a_catalog_name_without_a_verified_key_is_reported() {
        // Self-verifying: the test only makes sense while the catalog really
        // can't resolve this name.
        assert!(
            crate::vehicle_catalog::resolve("emerus").is_err(),
            "emerus must be a keyless catalog row"
        );
        let state = crate::input_macro::SceneState {
            vehicle_name: Some("emerus".to_string()),
            ..Default::default()
        };

        let (vehicle, unavailable) =
            resolve_checkpoint_vehicle(&state, Some(PathBuf::from("kerosene-addons")));
        assert!(vehicle.is_none());
        assert!(
            unavailable.is_some(),
            "a keyless catalog name must be reported, not spawned"
        );
    }

    /// A resolved key with no addon folder configured can't spawn: reported
    /// explicitly (the bare-plugin scene-state step is unaffected).
    #[test]
    fn a_resolved_key_without_an_addon_folder_is_reported() {
        let state = crate::input_macro::SceneState {
            vehicle_model_key: Some(0x96F79E5E3405B7E9),
            ..Default::default()
        };

        let (vehicle, unavailable) = resolve_checkpoint_vehicle(&state, None);
        assert!(vehicle.is_none());
        let reason = unavailable.expect("a missing addon folder must be reported");
        assert!(
            reason.contains("Kerosene addon folder"),
            "the reason says what's missing: {reason}"
        );
    }

    /// No vehicle declared at all — including a blank/whitespace-only name,
    /// which is not a vehicle — spawns nothing and reports nothing, whether
    /// or not the addon folder is configured.
    #[test]
    fn no_declared_vehicle_yields_neither_a_spawn_nor_a_reason() {
        let mut state = crate::input_macro::SceneState::default();
        let (vehicle, unavailable) =
            resolve_checkpoint_vehicle(&state, Some(PathBuf::from("kerosene-addons")));
        assert!(vehicle.is_none());
        assert!(unavailable.is_none());

        state.vehicle_name = Some("   ".to_string());
        let (vehicle, unavailable) = resolve_checkpoint_vehicle(&state, None);
        assert!(vehicle.is_none());
        assert!(unavailable.is_none(), "a blank name is no vehicle at all");
    }

    /// The two outputs are mutually exclusive in every case: a spawnable
    /// vehicle and an unavailability reason never coexist.
    #[test]
    fn a_spawn_and_an_unavailability_reason_never_coexist() {
        let addon_dir = Some(PathBuf::from("kerosene-addons"));
        let cases = [
            // (captured key, authored name)
            (Some(0x96F79E5E3405B7E9), None::<&str>),
            (None, Some("coquette4")),
            (None, Some("not_a_real_vehicle_xyz")),
            (None, None),
        ];
        for (key, name) in cases {
            let state = crate::input_macro::SceneState {
                vehicle_model_key: key,
                vehicle_name: name.map(str::to_string),
                ..Default::default()
            };
            let (vehicle, unavailable) = resolve_checkpoint_vehicle(&state, addon_dir.clone());
            assert!(
                vehicle.is_none() || unavailable.is_none(),
                "a spawn and an unavailability reason must never coexist (key {key:?}, name {name:?})"
            );
        }
        // The addon-folder-missing case too: exactly one of the two is set.
        let state = crate::input_macro::SceneState {
            vehicle_model_key: Some(0x96F79E5E3405B7E9),
            ..Default::default()
        };
        let (vehicle, unavailable) = resolve_checkpoint_vehicle(&state, None);
        assert!(vehicle.is_none() && unavailable.is_some());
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
                    ChoiceRow { text: "borderless", value: 1.0 },
                    ChoiceRow { text: "windowed", value: 0.0 },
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
                    ChoiceRow { text: "off", value: 0.0 },
                    ChoiceRow { text: "on", value: 1.0 },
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
                    ChoiceRow { text: "low", value: 0.0 },
                    ChoiceRow { text: "medium", value: 1.0 },
                    ChoiceRow { text: "high", value: 2.0 },
                    ChoiceRow { text: "ultra", value: 3.0 },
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
            history: Vec::new(),
            ab_tests: Vec::new(),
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
            listener_error: None,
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
            history: vec![wire_run_record(false)],
            ab_tests: Vec::new(),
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
            listener_error: None,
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
            history: Vec::new(),
            ab_tests: vec![
                wire_ab_test(
                    crate::ab_test::AbAxis::Settings,
                    Some("hdr_peak_brightness"),
                ),
                wire_ab_test(crate::ab_test::AbAxis::Custom, None),
            ],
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
            listener_error: None,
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
            crate::app::HudConfig {
                corner: crate::app::HudCorner::TopLeft,
                opacity: 1.0,
                scale: 1.0,
                tiles: crate::app::HudTileId::ALL
                    .iter()
                    .map(|&id| crate::app::HudTile { id, visible: true })
                    .collect(),
            },
            crate::app::HudConfig {
                corner: crate::app::HudCorner::TopRight,
                opacity: 0.8,
                scale: 1.25,
                tiles: vec![
                    crate::app::HudTile {
                        id: crate::app::HudTileId::Cpu,
                        visible: true,
                    },
                    crate::app::HudTile {
                        id: crate::app::HudTileId::Fps,
                        visible: true,
                    },
                    crate::app::HudTile {
                        id: crate::app::HudTileId::Frame,
                        visible: true,
                    },
                    crate::app::HudTile {
                        id: crate::app::HudTileId::Vram,
                        visible: true,
                    },
                    crate::app::HudTile {
                        id: crate::app::HudTileId::Ram,
                        visible: true,
                    },
                    crate::app::HudTile {
                        id: crate::app::HudTileId::Hitches,
                        visible: false,
                    },
                ],
            },
            crate::app::HudConfig {
                corner: crate::app::HudCorner::BottomLeft,
                opacity: 0.5,
                scale: 0.5,
                tiles: crate::app::HudTileId::ALL
                    .iter()
                    .map(|&id| crate::app::HudTile { id, visible: true })
                    .collect(),
            },
            crate::app::HudConfig {
                corner: crate::app::HudCorner::BottomRight,
                opacity: 0.2,
                scale: 2.0,
                tiles: crate::app::HudTileId::ALL
                    .iter()
                    .map(|&id| crate::app::HudTile { id, visible: true })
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
}
