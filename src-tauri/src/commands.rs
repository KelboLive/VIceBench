//! The command surface the React frontend drives. Every mutation ends
//! with a fresh [`AppState`] snapshot, so the frontend never has to guess
//! what changed — it just replaces its state. The telemetry thread
//! (see [`crate::telemetry`]) streams the live bits in between clicks.
//!
//! The egui UI's own state (selected history rows, histogram toggle,
//! settings-group expansion, filter text) is frontend-owned now and
//! deliberately absent from [`App`] — only the pieces the backend itself
//! needs live here.

use std::sync::atomic::{AtomicBool, Ordering};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

use crate::{
    ab_test::{AbTest, ActiveAb},
    app::{App, CreatorRunPhase},
    app_config::AppConfig,
    hardware::HardwareInfo,
    hud_config::{HudConfig, HudCorner},
    input_macro::{CreatorSettings, Hotkey, Macro, SceneState},
    metrics::{FrameSourceKind, Hitch, Snapshot},
    run_record::RunRecord,
    runner::LayerId,
    scene_templates::SCENE_TEMPLATES,
    settings_ini::{self, SettingView, Values, When},
    telemetry::{
        AutoApply, CamWaypointRow, OnboardingState, PendingSummary, RecordingStatus,
        RouteWaypointRow, RunStatus, SuiteStatus, Toast,
    },
};

mod ab_test;
mod hardware;
mod misc;
mod runs;
pub(crate) mod scenes;
mod settings;
mod watch;

pub use ab_test::*;
pub use hardware::*;
pub use misc::*;
pub use runs::*;
pub use scenes::*;
pub use settings::*;
pub use watch::*;

#[cfg(test)]
pub(crate) mod tests;

/// The shared application state, behind a mutex: every command locks it,
/// mutates, and snapshots.
pub type SharedApp = Arc<Mutex<App>>;

/// Locks `app`, recovering from poisoning the same way [`crate::telemetry`]
/// already does: a panic in one command (or in telemetry) must not
/// permanently brick every later command with "state lock poisoned" while
/// telemetry itself carries on self-healing. Poisoning means some thread
/// panicked while holding the lock, so the guarded state may be mid-update,
/// but recovering it keeps the app usable; the recovery is never silent.
pub(crate) fn lock_app(app: &SharedApp) -> std::sync::MutexGuard<'_, App> {
    app.lock().unwrap_or_else(|e| {
        eprintln!("commands: app state lock was poisoned — continuing with the recovered state");
        e.into_inner()
    })
}

/// How many live samples the frontend seeds its rolling graph buffer with
/// on mount (the telemetry stream keeps it topped up afterwards).
const RUN_TAIL_LEN: usize = 600;

// ── Wire payloads ───────────────────────────────────────────────────────

/// Everything the frontend needs to render all five tabs from scratch.
#[derive(Clone, Serialize)]
pub struct AppState {
    pub config: AppConfig,
    /// An install is waiting for the game to close, and then finishes itself.
    pub setup_waiting: bool,
    /// What the plugins of the layer in effect need, if anything.
    pub plugin_need: Option<crate::plugin_need::PluginNeed>,
    pub hardware: HardwareInfo,
    pub runner: RunnerInfo,
    pub scenes: Vec<SceneRow>,
    pub selected_scene: Option<usize>,
    pub recording_name: String,
    pub pending: Option<PendingSummary>,
    pub selected_template: Option<usize>,
    pub templates: Vec<TemplateRow>,
    /// Always empty: the window keeps the list it has until `history_rev` is
    /// another one, and gets it with `list_history` then
    /// (`frontend/src/lib/history-cache.ts`). It's by far the largest part, and
    /// every click is answered with all of this.
    pub history: Arc<Vec<RunRecord>>,
    pub history_rev: u64,
    /// Every persisted A/B session, newest first (see [`crate::ab_test`]).
    pub ab_tests: Vec<AbTest>,
    /// How many A/B session folders exist with an `ab.json` that couldn't be
    /// read or parsed (a crash mid-write, or a hand-edited file) — `0` when
    /// everything readable loaded. The frontend shows a warning instead of
    /// the list silently coming back shorter than it should.
    pub ab_tests_unreadable: usize,
    /// Every persisted regression watch, newest first (see [`crate::watch`]).
    pub watches: Vec<crate::watch::Watch>,
    /// How many watch folders exist with a `watch.json` that couldn't be read
    /// or parsed — mirrors `ab_tests_unreadable`.
    pub watches_unreadable: usize,
    /// The drift verdict for every watch, computed fresh from the history on
    /// each snapshot (history changes every run; the verdict is pure
    /// in-memory math, so it's always current).
    pub drift: Vec<crate::watch::DriftVerdict>,
    /// The session + arm runs started from now on are tagged with, if any —
    /// the Dashboard shows it and the verdict card aggregates under it.
    pub active_ab: Option<ActiveAb>,
    pub settings: SettingsState,
    pub onboarding: Option<OnboardingState>,
    pub suite: SuiteStatus,
    pub checkpoint_pending: bool,
    pub auto_apply: Option<AutoApply>,
    /// Seconds left in a verified checkpoint's settle window, while one is
    /// pending — the Dashboard renders this as the auto-start countdown. `None`
    /// when no settle is pending (manual gate, or nothing armed).
    pub checkpoint_settle_remaining_s: Option<f64>,
    /// Where a creator-settings relaunch is in its lifecycle (see
    /// [`crate::app::CreatorRunPhase`]), while one is in flight. `None` when
    /// no relaunch is pending. The Dashboard renders `WaitGameClose` as a
    /// "close the game" banner and `WaitAttach` as a "relaunching" banner, so
    /// the status survives the toast's ~6 s life across the whole gap.
    pub creator_relaunch: Option<CreatorRunPhase>,
    /// True while `creator_relaunch` is pending and nothing was attached when
    /// it was armed (a cold boot, not a relaunch into an already-warm engine)
    /// — see [`crate::app::PendingCreatorRun::cold_launch`]. The Dashboard
    /// uses this to pick cold-start-aware banner copy instead of "relaunch"
    /// wording when nothing was actually running. `false` when no relaunch is
    /// pending.
    pub creator_relaunch_cold_launch: bool,
    pub run: Option<RunStatus>,
    /// The active run's samples/hitches so far (capped), so the graph and
    /// stat tiles have data the moment the frontend mounts.
    pub run_tail: RunTail,
    pub recording: RecordingStatus,
    /// Whether a scene-preview playback is currently running.
    pub playing: bool,
    pub attached: bool,
    pub frame_source: Option<FrameSourceKind>,
    pub frame_time_column_missing: bool,
    pub hotkey_label: Option<String>,
    /// The resolved HUD-toggle hotkey, if one is set — same rules as
    /// [`Self::hotkey_label`]; `None` when the hotkey is off or its name
    /// didn't parse.
    pub hud_hotkey_label: Option<String>,
    /// The resolved camera-waypoint hotkey, if one is set — same rules as
    /// [`Self::hotkey_label`]; `None` when the hotkey is off or its name
    /// didn't parse.
    pub cam_waypoint_hotkey_label: Option<String>,
    /// The resolved undo-last-waypoint hotkey, if one is set — same rules as
    /// [`Self::hotkey_label`]; `None` when the hotkey is off or its name
    /// didn't parse.
    pub undo_cam_waypoint_hotkey_label: Option<String>,
    /// The resolved leg-increase hotkey, if one is set — same rules as
    /// [`Self::hotkey_label`]; `None` when the hotkey is off or its name
    /// didn't parse.
    pub cam_waypoint_leg_increase_hotkey_label: Option<String>,
    /// The resolved leg-decrease hotkey, if one is set — same rules as
    /// [`Self::hotkey_label`]; `None` when the hotkey is off or its name
    /// didn't parse.
    pub cam_waypoint_leg_decrease_hotkey_label: Option<String>,
    /// The resolved overlay-detail-toggle hotkey, if one is set — same
    /// rules as [`Self::hotkey_label`]; `None` when the hotkey is off or
    /// its name didn't parse. Only the HUD window acts on this one; the
    /// main window exposes the label purely for the App Settings row.
    pub freecam_overlay_detail_hotkey_label: Option<String>,
    /// How much one press of a leg-nudge hotkey changes the last stop's leg
    /// duration, in ms — see `commands::scenes::LEG_NUDGE_STEP_MS`. A plain
    /// constant restated here so the frontend's hotkey listener doesn't
    /// carry its own hardcoded copy that could drift from the backend's.
    pub leg_nudge_step_ms: u64,
    /// Bounds on an authored leg duration, in ms — see
    /// `commands::scenes::MIN_LEG_MS`/`MAX_LEG_MS`. The backend clamps to
    /// these regardless of what's sent; exposed so the editor's duration
    /// field and the App Settings UI can show the valid range instead of
    /// silently clamping behind the user's back.
    pub min_leg_ms: u64,
    pub max_leg_ms: u64,
    pub listener_error: Option<String>,
    /// The last playback's injection failure, if any — mirrors `listener_error`.
    pub playback_error: Option<String>,
    pub hud_enabled: bool,
    pub build_label: String,
    pub driver_label: String,
    /// The current message slot, so a toast already on screen survives a
    /// reload instead of vanishing.
    pub message: Option<Toast>,
    /// How many entries [`crate::error_log`] has recorded this process run
    /// (see [`crate::error_log::count`]) — mirrors the same field on
    /// [`crate::telemetry::Telemetry`] so the frontend's "last seen" cursor
    /// starts correct on mount/refresh instead of toasting every entry
    /// logged before the app was ever opened this session.
    pub error_log_count: u64,
}

#[derive(Clone, Serialize)]
pub struct RunnerInfo {
    /// The manual pick, if any.
    pub pick: Option<LayerId>,
    /// The layer in effect right now (pick, or auto-detect).
    pub auto: Option<LayerId>,
    pub options: Vec<RunnerOption>,
}

#[derive(Clone, Serialize)]
pub struct RunnerOption {
    pub id: LayerId,
    pub display_name: &'static str,
    pub blurb: &'static str,
}

#[derive(Clone, Serialize)]
pub struct SceneRow {
    pub name: String,
    pub category: String,
    pub requires_mods: Vec<String>,
    pub starting_checkpoint: String,
    pub duration_s: f64,
    pub event_count: usize,
    pub content_hash: String,
    pub scene_state: Option<SceneState>,
    /// The creator's captured settings picture, if the scene carries one
    /// (see [`crate::input_macro::CreatorSettings`]). The Scenes tab renders
    /// it as a pill; the Dashboard uses it (via the relaunch phase below) to
    /// show the creator-settings flow. `None` for scenes recorded without
    /// creator settings — those run with the runner's own settings, as always.
    pub creator_settings: Option<CreatorSettings>,
    /// When the scene was recorded, RFC3339 local time (see
    /// [`scene_recorded_at`]); `None` only if neither the stored
    /// `created_at` nor the file's mtime is available. The frontend slices
    /// the first 10 chars to render a plain date.
    pub recorded_at: Option<String>,
    /// The layer this scene is pinned to (see
    /// [`crate::input_macro::Macro::layer`]): `created_on` when present, else
    /// the picture's layer for legacy scenes. `None` when the scene carries no
    /// layer info — it runs against the layer in effect, as always. The Scenes
    /// tab renders it as a pill so the runner can see which layer Start will
    /// launch for the scene.
    pub layer: Option<LayerId>,
    /// Whether this scene is one of the reference benchmark scenes (see
    /// [`crate::input_macro::Macro::reference`]) — the reference suite runs it
    /// regardless of its exact name. `true` for scenes saved from a template or
    /// installed from the reference pack, `false` otherwise.
    pub reference: bool,
    /// How many world-space waypoints this scene carries (see
    /// [`crate::input_macro::Waypoint`]). `0` for every scene recorded the
    /// ordinary way; a scout recording fills these as route metadata. The Scenes
    /// tab shows a "scouted" pill when this is non-zero. A count, not the array:
    /// the frontend only badges the route, and the full positions stay on the
    /// backend for the closed-loop drive (Phase 3b).
    pub waypoint_count: usize,
    /// Every one of this scene's route waypoints, in path order — the full
    /// positions [`Self::waypoint_count`] alone can't carry. Powers the
    /// route path diagram shown alongside the "Drivable route" pill; empty
    /// for every scene that isn't scouted, same as `waypoint_count` being 0.
    pub waypoints: Vec<RouteWaypointRow>,
    /// How many camera waypoints this scene carries (see
    /// [`crate::input_macro::CamWaypoint`]). `0` for every scene that isn't a
    /// freecam flythrough. The Scenes tab shows a "Fly" button in place of
    /// "Drive" when this is non-zero — same count-not-array reasoning as
    /// [`Self::waypoint_count`].
    pub cam_waypoint_count: usize,
    /// The route is walked, not driven.
    pub on_foot: bool,
    /// A flight planned on the map that hasn't been flown yet: its first
    /// flight measures the ground under it.
    pub needs_heights: bool,
    /// Whether this scene's captured state carries a vehicle that can only be
    /// spawned through the Kerosene addon, and no addon folder is configured
    /// (see [`crate::checkpoint::vehicle_needs_kerosene`]). `true` is the one
    /// scene-setup dependency the app enforces, flagged upfront (Phase 2) so the
    /// Scenes tab can warn before a run instead of letting the vehicle step fail
    /// at checkpoint-apply time. The bare-plugin scene-state step is unaffected.
    pub vehicle_needs_kerosene: bool,
}

#[derive(Clone, Serialize)]
pub struct TemplateRow {
    pub name: &'static str,
    pub category: &'static str,
    pub requires: &'static [&'static str],
    pub targets: &'static str,
    pub checklist: &'static [&'static str],
}

#[derive(Clone, Serialize)]
pub struct SettingsState {
    pub path: Option<String>,
    /// What's actually in the file right now.
    pub values: Values,
    /// What the editor would write if saved.
    pub pending: Values,
    /// The active runner's full registry surface, grouped by the frontend.
    pub registry: Vec<SettingRow>,
    /// Settings the layer passes at launch instead of writing to the file.
    pub launch_only: Vec<LaunchOnlyRow>,
    /// Whether the active runner ships a settings registry at all. False for
    /// a runtime layer with no vendored registry and no override applied (see
    /// [`crate::runtime_registry`] and [`crate::settings_ini::active_registry`]'s
    /// empty arm) — the frontend then falls back to the raw settings.ini
    /// editor instead of the typed dropdowns. True for all three built-ins,
    /// whose vendored registries are never empty.
    pub has_registry: bool,
}

#[derive(Clone, Serialize)]
pub struct SettingRow {
    pub key: String,
    pub label: String,
    pub about: String,
    /// "picture" or "untested" — the frontend splits "picture" into the
    /// Picture / HDR tuning groups by key prefix, like the old UI did.
    pub page: &'static str,
    pub choices: Vec<ChoiceRow>,
    pub when: WhenRow,
    pub env: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct ChoiceRow {
    pub text: String,
    pub value: f64,
}

#[derive(Clone, Serialize)]
pub struct WhenRow {
    /// "now", "reset" or "start".
    pub kind: &'static str,
    /// The reason a "start" change needs a restart, when there is one.
    pub reason: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct LaunchOnlyRow {
    pub label: String,
    pub about: String,
    pub env: Option<String>,
}

// ── Runtime registry updates (see crate::registry_update) ────────────────
//
// Wire mirrors of the parser's records: the diff UI reviews the upstream
// registry in the same shape the editor rows use, so `when` is the flattened
// WhenRow and choices are ChoiceRow. The parser's own types (SettingRecord,
// WhenRecord, RegistryDiff) stay internal — WhenRecord's tuple variant has
// no wire shape.

/// One parsed registry setting, as the review panel sees it.
#[derive(Clone, Serialize)]
pub struct RegistrySettingRow {
    pub key: String,
    pub label: String,
    pub about: String,
    /// "picture" or "untested" — the same tokens as [`SettingRow.page`].
    pub page: String,
    pub choices: Vec<ChoiceRow>,
    pub when: WhenRow,
    pub env: Option<String>,
}

/// One setting that changed between the vendored and upstream registries.
#[derive(Clone, Serialize)]
pub struct RegistrySettingChangeRow {
    pub key: String,
    pub before: RegistrySettingRow,
    pub after: RegistrySettingRow,
    /// Which fields differ (for the UI's summary line).
    pub fields: Vec<String>,
}

/// One LARPCity renamed-key pair that differs between the registries.
#[derive(Clone, Serialize)]
pub struct RenamedKeyRow {
    pub old: String,
    pub new: String,
}

/// The vendored-vs-upstream diff, as the review panel sees it.
#[derive(Clone, Serialize)]
pub struct RegistryDiffRow {
    /// Settings upstream added.
    pub added: Vec<RegistrySettingRow>,
    /// Settings upstream removed.
    pub removed: Vec<RegistrySettingRow>,
    /// Settings whose fields changed.
    pub changed: Vec<RegistrySettingChangeRow>,
    /// LARPCity renamed-key pairs that differ.
    pub renamed_added: Vec<RenamedKeyRow>,
    pub renamed_removed: Vec<RenamedKeyRow>,
    /// Mirrors `RegistryDiff::is_empty()` — whether nothing differs at all, so
    /// the frontend can read it off the wire instead of recomputing it from
    /// the row counts.
    pub is_empty: bool,
}

/// What `check_registry_update` reports: where the upstream registry came
/// from, when it was fetched, how many settings it carries, and the diff to
/// review before applying. Nothing here changes what the app writes.
#[derive(Clone, Serialize)]
pub struct RegistryUpdateCheck {
    pub source_url: String,
    pub fetched_at: String,
    pub setting_count: usize,
    pub diff: RegistryDiffRow,
}

/// What `registry_update_status` reports: what's active for the runner right
/// now. No network, so it's safe to call on every tab mount.
#[derive(Clone, Serialize)]
pub struct RegistryUpdateStatus {
    /// Whether a runtime override is applied for the active runner.
    pub active: bool,
    pub source_url: Option<String>,
    pub fetched_at: Option<String>,
    /// Whether a check has been run and is waiting to be reviewed/applied.
    pub check_pending: bool,
}

// ── Background layer freshness (see crate::layer_freshness) ──────────────

/// What one layer's latest background freshness pass found, as the Game
/// settings badge sees it. Mirrors [`crate::layer_freshness::LayerFreshness`];
/// the status token is a `'static` str like [`WhenRow.kind`] (the generator
/// renders `&'static str` verbatim — the same shape `page` already uses).
#[derive(Clone, Serialize)]
pub struct LayerFreshnessRow {
    /// The layer's serde id (the [`Runner`](crate::commands::Runner) token).
    pub runner: String,
    /// The layer's display name, for the badge's label.
    pub display_name: String,
    /// One of the `crate::layer_freshness::STATUS_*` tokens:
    /// "never_checked", "up_to_date", "update_available", "no_registry", "error".
    pub status: &'static str,
    /// When the background pass checked this layer, RFC3339 local time
    /// (None for `never_checked`).
    pub checked_at: Option<String>,
    /// Where the upstream registry came from (None for no-registry/error).
    pub source_url: Option<String>,
    /// How many settings the upstream registry carries (None for
    /// no-registry/error).
    pub setting_count: Option<usize>,
    /// Total diff size (added + removed + changed + renamed pairs).
    pub change_count: usize,
    /// The failure reason when status is "error".
    pub error: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct RunTail {
    pub samples: Vec<Snapshot>,
    pub hitches: Vec<Hitch>,
}

#[derive(Clone, Serialize)]
pub struct RunDetail {
    pub record: RunRecord,
    pub samples: Vec<Snapshot>,
    pub hitches: Vec<Hitch>,
    /// Per-pass measurement windows: the run's samples split into equal
    /// segments with per-segment stats, computed on demand from the sample
    /// series. Empty for a run with no samples.
    pub segments: Vec<crate::run_record::SegmentStats>,
    /// Collected metrics a third-party probe wrote into the run's `metrics/`
    /// directory (Phase 5 collector contract), summarized per metric name.
    /// Empty when no probe wrote anything.
    pub metrics: Vec<crate::collector::MetricSummary>,
    /// How many collector lines were skipped (malformed JSON, empty metric,
    /// non-finite value) across all of the run's `*.jsonl` files. Surfaced so
    /// a probe author can tell their file had bad lines.
    pub metrics_skipped: usize,
}

#[derive(Clone, Serialize)]
pub struct AdapterRow {
    pub index: u32,
    pub name: String,
    pub dedicated_vram_mb: f64,
}

/// One row of the verified vehicle catalog, as the picker sees it (see
/// `commands::scenes::list_vehicle_catalog`). `display` is `title` when the
/// catalog carries one, else `name` — the picker's label; `name` is still
/// sent separately because it's what gets typed into the "Vehicle name"
/// field and resolved. `resolvable` is `true` for the 25 rows
/// `resolve_vehicle_name` would actually succeed on right now (an explicit
/// model-key override); the rest need Capture Vehicle instead.
#[derive(Clone, Serialize)]
pub struct VehicleCatalogEntry {
    pub name: String,
    pub display: String,
    pub category: String,
    pub resolvable: bool,
}

/// One row of the verified weapon catalog, as the picker sees it (see
/// `commands::scenes::list_weapon_catalog`). `resolvable` is `true` for the
/// 130 plain weapons (every one carries a verified hash); `false` for the 130
/// unique variants, which `resolve_weapon_name` always rejects in favor of
/// their base weapon.
#[derive(Clone, Serialize)]
pub struct WeaponCatalogEntry {
    pub name: String,
    pub category: String,
    pub maker: Option<String>,
    pub class: Option<String>,
    pub caliber: Option<String>,
    pub resolvable: bool,
}

/// One row of the location catalog, as the picker sees it (see
/// `commands::scenes::list_location_catalog`). `region` is `None` for an
/// "Unregioned" row — the canonical region `crate::location_catalog`'s
/// `canonical_region` mapped the row's raw address into, not the raw address
/// itself (see that module's docs for why the raw address needed hand
/// grouping, and `docs/tradeoffs.md`'s "Location region grouping" entry for
/// how). `raw_address` is that untouched source string, kept for
/// display/debugging — not currently shown by the picker UI, and `None` for
/// the same blank rows that make `region` `None`.
/// `x`/`y` are `None` for an unpositioned row — never invented, and never
/// usable to set a scene's starting position (the picker mutes these rows,
/// same convention as a non-`resolvable` vehicle/weapon row). There is
/// deliberately no `z`/`heading`: the source doesn't have them (see the
/// module docs). `status` is ViceBench's OWN Approximate/Confirmed label
/// (`crate::location_confirmations`), independent of the source's own
/// `source_status` provenance label, which this entry does not need to
/// surface separately — "Approximate" already means "unverified", the same
/// thing the source's own APPROXIMATE/UNPOSITIONED distinction would add
/// nothing to from the picker's point of view.
#[derive(Clone, Serialize)]
pub struct LocationCatalogEntry {
    pub region: Option<String>,
    pub raw_address: Option<String>,
    pub category: String,
    pub name: String,
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub status: LocationStatus,
    pub source_id: String,
}

/// ViceBench's own promotion status for a catalog location — see
/// `crate::location_confirmations`'s module docs for the exact promotion
/// rule. Every bundled row starts at `Approximate`; only a real checkpointed
/// run that both landed-verified and went through the manual confirm gate
/// promotes one to `Confirmed`.
#[derive(Clone, Copy, Serialize)]
pub enum LocationStatus {
    Approximate,
    Confirmed,
}

// ── Helpers ─────────────────────────────────────────────────────────────

/// Runs a mutation against the shared state and returns a fresh snapshot.
/// Saves the settings as they are now. A copy taken earlier could go to disk
/// after a newer one, and undo it.
pub(crate) fn save_config(app: &SharedApp) -> Result<(), String> {
    static SAVING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one_at_a_time = SAVING.lock().unwrap_or_else(|e| e.into_inner());
    let config = lock_app(app).config.clone();
    config.save()
}

fn mutate<R>(app: &SharedApp, f: impl FnOnce(&mut App) -> R) -> Result<AppState, String> {
    let mut guard = lock_app(app);
    f(&mut guard);
    // Keep the global recording hotkey from starting a new capture while a
    // pending scene (or an undrained hotkey stop) would be overwritten.
    guard.input.set_recording_blocked(
        guard.pending_macro.is_some() || guard.input.has_pending_hotkey_stop(),
    );
    Ok(snapshot(&guard))
}

/// When a scene was recorded, for the scene-row meta line. Prefers the
/// stored `Macro.created_at` (RFC3339 local, what `Macro::save` writes);
/// falls back to the file's mtime for scenes recorded before `created_at`
/// existed — those load with it empty via the struct's `#[serde(default)]`,
/// and the on-disk `.vmacro.json` format is deliberately left alone. Both
/// sources produce RFC3339 local time, so the frontend's `fmtRecordedDate`
/// (which slices the first 10 chars to render a plain date) sees one
/// consistent format. `None` only if neither is available.
fn scene_recorded_at(path: &std::path::Path, m: &Macro) -> Option<String> {
    if !m.created_at.is_empty() {
        return Some(m.created_at.clone());
    }
    std::fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .map(|t| chrono::DateTime::<chrono::Local>::from(t).to_rfc3339())
}

/// Seconds left in a verified checkpoint's settle window, while one is pending.
/// `None` when no settle is armed (manual gate, or nothing pending); saturates
/// at 0 so a tick that lands just past the deadline never reports a negative.
fn checkpoint_settle_remaining(app: &App) -> Option<f64> {
    app.checkpoint_confirm_pending
        .then(|| {
            app.checkpoint_settle_until
                .map(|t| t.saturating_duration_since(Instant::now()).as_secs_f64())
        })
        .flatten()
}

pub(crate) fn onboarding_state(app: &App) -> OnboardingState {
    let steps = app.onboarding_steps();
    let next = steps.iter().find(|step| !step.done);
    OnboardingState {
        next_tab: next.map(|step| step.tab.to_string()),
        steps,
    }
}

fn snapshot(app: &App) -> AppState {
    let runner_options = LayerId::all()
        .iter()
        .map(|r| RunnerOption {
            id: *r,
            display_name: r.display_name(),
            blurb: r.blurb(),
        })
        .collect();

    let addon_dir = app.config.kerosene_addon_dir.as_deref();
    let scenes = app
        .scenes
        .iter()
        .map(|(path, m)| SceneRow {
            name: m.name.clone(),
            category: m.category.clone(),
            requires_mods: m.requires_mods.clone(),
            starting_checkpoint: m.starting_checkpoint.clone(),
            duration_s: m.length_ms() as f64 / 1000.0,
            event_count: m.events.len(),
            content_hash: m.content_hash(),
            scene_state: m.scene_state.clone(),
            // Only what a run would borrow: see `Macro::imported`.
            creator_settings: m.creator_settings.clone().filter(|_| m.imported),
            recorded_at: scene_recorded_at(path, m),
            layer: m.layer(),
            reference: m.reference,
            waypoint_count: m.waypoints.len(),
            waypoints: route_outline(&m.waypoints),
            cam_waypoint_count: m.cam_waypoints.len(),
            on_foot: m.on_foot,
            needs_heights: m.needs_heights(),
            vehicle_needs_kerosene: m
                .scene_state
                .as_ref()
                .is_some_and(|s| crate::checkpoint::vehicle_needs_kerosene(s, addon_dir)),
        })
        .collect();

    let templates = SCENE_TEMPLATES
        .iter()
        .map(|t| TemplateRow {
            name: t.name,
            category: t.category,
            requires: t.requires,
            targets: t.targets,
            checklist: t.checklist,
        })
        .collect();

    let settings = match app.config.active_runner() {
        Some(runner) => {
            let ini = settings_ini::ini_settings(runner);
            // The registry surface IS the typed editor's binding: an empty
            // registry (a runtime layer with no vendored source and no
            // override) means no typed surface, so the frontend falls back to
            // the raw editor. Built-ins always have a non-empty one.
            let has_registry = !ini.is_empty();
            let registry = ini.iter().map(setting_row).collect();
            let launch_only = settings_ini::launch_only_settings(runner)
                .iter()
                .map(|s| LaunchOnlyRow {
                    label: s.label.clone(),
                    about: s.about.clone(),
                    env: s.env.clone(),
                })
                .collect();
            SettingsState {
                path: app.settings_path.as_ref().map(|p| p.display().to_string()),
                values: app.settings_values.clone(),
                pending: app.settings_pending.clone(),
                registry,
                launch_only,
                has_registry,
            }
        }
        None => SettingsState {
            path: app.settings_path.as_ref().map(|p| p.display().to_string()),
            values: app.settings_values.clone(),
            pending: app.settings_pending.clone(),
            registry: Vec::new(),
            launch_only: Vec::new(),
            has_registry: false,
        },
    };

    let run_tail = match &app.active_run {
        Some(run) => RunTail {
            samples: tail(&run.samples, RUN_TAIL_LEN),
            hitches: tail(&run.hitches, RUN_TAIL_LEN),
        },
        None => RunTail {
            samples: Vec::new(),
            hitches: Vec::new(),
        },
    };

    // Cached on `App` (see `App::refresh_ab_tests`) instead of re-reading the
    // whole `ab-tests` folder here — this runs on every command dispatch
    // that returns `AppState`, not just A/B ones.
    let ab_tests = app.ab_tests.clone();
    let ab_tests_unreadable = app.ab_tests_unreadable;

    // Same caching for the watches. The drift verdict is NOT cached: it's
    // pure in-memory math over the history (which changes every run) and the
    // watch list, so computing it fresh here keeps it always current without
    // any disk I/O.
    let watches = app.watches.clone();
    let watches_unreadable = app.watches_unreadable;
    let drift = app
        .watches
        .iter()
        .map(|w| crate::watch::compute_drift(w, &app.history))
        .collect();

    AppState {
        config: app.config.clone(),
        setup_waiting: app.setup_waiting,
        plugin_need: app.plugin_need.clone(),
        hardware: app.hardware.clone(),
        runner: RunnerInfo {
            pick: app.config.runner,
            auto: app.config.active_runner(),
            options: runner_options,
        },
        scenes,
        selected_scene: app.selected_scene,
        recording_name: app.recording_name.clone(),
        pending: app.pending_macro.as_ref().map(pending_summary),
        selected_template: app.selected_template,
        templates,
        history: Arc::default(),
        history_rev: app.history_rev,
        ab_tests,
        ab_tests_unreadable,
        watches,
        watches_unreadable,
        drift,
        active_ab: app.active_ab.clone(),
        settings,
        onboarding: app.onboarding_visible().then(|| onboarding_state(app)),
        suite: suite_status(app),
        checkpoint_pending: app.checkpoint_confirm_pending,
        auto_apply: app.scene_state_auto_apply_result.as_ref().map(|r| match r {
            Ok(()) => AutoApply {
                applied: true,
                error: None,
            },
            Err(reason) => AutoApply {
                applied: false,
                error: Some(reason.clone()),
            },
        }),
        checkpoint_settle_remaining_s: checkpoint_settle_remaining(app),
        creator_relaunch: app.pending_creator_run.as_ref().map(|p| p.phase),
        creator_relaunch_cold_launch: app
            .pending_creator_run
            .as_ref()
            .is_some_and(|p| p.cold_launch),
        run: app.active_run.as_ref().map(run_status),
        run_tail,
        recording: RecordingStatus {
            active: app.input.is_recording(),
            elapsed_s: app.input.recording_elapsed().as_secs_f32() as f64,
            event_count: app.input.recorded_event_count(),
        },
        playing: app.input.is_playing(),
        attached: app.monitor.is_attached(),
        frame_source: app.monitor.frame_source_kind(),
        frame_time_column_missing: app.monitor.frame_time_column_missing(),
        hotkey_label: app.input.hotkeys().label(Hotkey::Record),
        hud_hotkey_label: app.input.hotkeys().label(Hotkey::Overlay),
        cam_waypoint_hotkey_label: app.input.hotkeys().label(Hotkey::AddStop),
        undo_cam_waypoint_hotkey_label: app.input.hotkeys().label(Hotkey::UndoStop),
        cam_waypoint_leg_increase_hotkey_label: app.input.hotkeys().label(Hotkey::LongerLeg),
        cam_waypoint_leg_decrease_hotkey_label: app.input.hotkeys().label(Hotkey::ShorterLeg),
        freecam_overlay_detail_hotkey_label: app.input.hotkeys().label(Hotkey::OverlayDetail),
        leg_nudge_step_ms: crate::commands::scenes::LEG_NUDGE_STEP_MS,
        min_leg_ms: crate::commands::scenes::MIN_LEG_MS,
        max_leg_ms: crate::commands::scenes::MAX_LEG_MS,
        listener_error: app.input.listener_error(),
        playback_error: app.input.playback_error(),
        hud_enabled: app.hud_enabled,
        build_label: app.build_label.clone(),
        driver_label: app.driver_label.clone(),
        message: app.message.as_ref().map(|(text, kind, _)| Toast {
            text: text.clone(),
            kind: *kind,
        }),
        error_log_count: crate::error_log::count(),
    }
}

fn setting_row(s: &SettingView) -> SettingRow {
    SettingRow {
        key: s.key.clone(),
        label: s.label.clone(),
        about: s.about.clone(),
        page: match s.page {
            settings_ini::Page::Picture => "picture",
            settings_ini::Page::Untested => "untested",
        },
        choices: s
            .choices
            .iter()
            .map(|c| ChoiceRow {
                text: c.text.clone(),
                value: c.value,
            })
            .collect(),
        when: match &s.when {
            When::Now => WhenRow {
                kind: "now",
                reason: None,
            },
            When::Reset => WhenRow {
                kind: "reset",
                reason: None,
            },
            When::Start(reason) => WhenRow {
                kind: "start",
                reason: Some(reason.clone()),
            },
        },
        env: s.env.clone(),
    }
}

// ── Registry-diff wire conversion ────────────────────────────────────────

/// One parsed record as a review-panel row. The record's `page` is already
/// the parser's strict "picture"/"untested"; `when` flattens to the same
/// shape the editor rows use.
fn registry_setting_row(s: &crate::registry_update::SettingRecord) -> RegistrySettingRow {
    RegistrySettingRow {
        key: s.key.clone(),
        label: s.label.clone(),
        about: s.about.clone(),
        page: s.page.clone(),
        choices: s
            .choices
            .iter()
            .map(|c| ChoiceRow {
                text: c.text.clone(),
                value: c.value,
            })
            .collect(),
        when: match &s.when {
            crate::registry_update::WhenRecord::Now => WhenRow {
                kind: "now",
                reason: None,
            },
            crate::registry_update::WhenRecord::Reset => WhenRow {
                kind: "reset",
                reason: None,
            },
            crate::registry_update::WhenRecord::Start(reason) => WhenRow {
                kind: "start",
                reason: Some(reason.clone()),
            },
        },
        env: s.env.clone(),
    }
}

fn renamed_key_row((old, new): &(String, String)) -> RenamedKeyRow {
    RenamedKeyRow {
        old: old.clone(),
        new: new.clone(),
    }
}

/// The internal diff as the review panel's wire shape.
pub(crate) fn registry_diff_row(d: &crate::registry_update::RegistryDiff) -> RegistryDiffRow {
    RegistryDiffRow {
        added: d.added.iter().map(registry_setting_row).collect(),
        removed: d.removed.iter().map(registry_setting_row).collect(),
        changed: d
            .changed
            .iter()
            .map(|c| RegistrySettingChangeRow {
                key: c.key.clone(),
                before: registry_setting_row(&c.before),
                after: registry_setting_row(&c.after),
                fields: c.fields.clone(),
            })
            .collect(),
        renamed_added: d.renamed_added.iter().map(renamed_key_row).collect(),
        renamed_removed: d.renamed_removed.iter().map(renamed_key_row).collect(),
        is_empty: d.is_empty(),
    }
}

pub(crate) fn pending_summary(m: &Macro) -> PendingSummary {
    PendingSummary {
        duration_s: m.duration_ms as f64 / 1000.0,
        event_count: m.events.len(),
        category: m.category.clone(),
        requires_mods: m.requires_mods.clone(),
        starting_checkpoint: m.starting_checkpoint.clone(),
        scene_state: m.scene_state.clone(),
        waypoint_count: m.waypoints.len(),
        cam_waypoint_count: m.cam_waypoints.len(),
        last_cam_waypoint_leg_ms: scenes::last_leg_ms(&m.cam_waypoints),
        cam_waypoints: m.cam_waypoints.iter().map(cam_waypoint_row).collect(),
        waypoints: route_outline(&m.waypoints),
    }
}

/// Enough of a route to draw it. A long drive has thousands of points, and
/// every scene's go along with every answer the window gets.
fn route_outline(points: &[crate::input_macro::Waypoint]) -> Vec<RouteWaypointRow> {
    const MOST: usize = 120;
    let step = points.len().div_ceil(MOST).max(1);
    let last = points.len().saturating_sub(1);
    points
        .iter()
        .enumerate()
        .filter(|(i, _)| i % step == 0 || *i == last)
        .map(|(_, w)| route_waypoint_row(w))
        .collect()
}

/// One camera stop, projected for the wire (see [`CamWaypointRow`]).
fn cam_waypoint_row(w: &crate::input_macro::CamWaypoint) -> CamWaypointRow {
    CamWaypointRow {
        x: w.x,
        y: w.y,
        z: w.z,
        yaw: w.yaw,
        leg_ms: w.leg_ms_override,
        label: w.label.clone(),
    }
}

/// One route waypoint, projected for the wire (see [`RouteWaypointRow`]).
fn route_waypoint_row(w: &crate::input_macro::Waypoint) -> RouteWaypointRow {
    RouteWaypointRow {
        x: w.x,
        y: w.y,
        z: w.z,
        heading_deg: w.heading.to_degrees(),
    }
}

fn run_status(run: &crate::app::ActiveRun) -> RunStatus {
    let (low_1pct_fps, low_0_1pct_fps) = run.low_pcts();
    RunStatus {
        scene_name: run.scene_name.clone(),
        scene_starting_checkpoint: run.scene_starting_checkpoint.clone(),
        scene_requires_mods: run.scene_requires_mods.clone(),
        elapsed_s: run.elapsed().as_secs_f64(),
        target_s: run.target_duration.as_secs_f64(),
        progress: run.progress(),
        sample_count: run.samples.len(),
        hitch_count: run.hitches.len(),
        low_1pct_fps,
        low_0_1pct_fps,
    }
}

fn suite_status(app: &App) -> SuiteStatus {
    SuiteStatus {
        active: app.suite_active,
        remaining: app.suite_queue.len(),
        total: app.suite_total,
        current_scene: app
            .suite_active
            .then(|| {
                app.selected_scene
                    .and_then(|i| app.scenes.get(i))
                    .map(|(_, m)| m.name.clone())
            })
            .flatten(),
        suite_kind_label: app
            .suite_kind
            .as_ref()
            .map(|k| k.status_label().to_string()),
    }
}

fn tail<T>(items: &[T], len: usize) -> Vec<T>
where
    T: Clone,
{
    let start = items.len().saturating_sub(len);
    items[start..].to_vec()
}

// The pending card's category/checkpoint/requires drafts ride along with the
// save: `save_scene` persists them in one call (the former blur-commit setters
// are gone), so the scene-state fields edited above are the only in-place ones.

/// Reads a value out of the shared state and releases the lock again, so a
/// blocking plugin round-trip can run WITHOUT the global `Mutex<App>` held.
/// Plugin I/O busy-polls for seconds (up to ~33s on a checkpointed start);
/// holding the lock that long freezes the telemetry thread and every other
/// command. The caller re-locks (via `mutate`) to apply the result.
fn extract<A>(app: &SharedApp, read: impl FnOnce(&App) -> A) -> Result<A, String> {
    let guard = lock_app(app);
    Ok(read(&guard))
}

/// A fresh snapshot with the lock taken once — for the "nothing to do" branches
/// of the split-lock commands, which still owe the frontend a state refresh.
fn snapshot_only(app: &SharedApp) -> Result<AppState, String> {
    let guard = lock_app(app);
    Ok(snapshot(&guard))
}

// ── HUD overlay window ──────────────────────────────────────────────────

/// Base (100% scale) inner size of the HUD window, in logical pixels. The
/// frontend lays its content out at exactly this size and CSS-scales it by
/// the configured factor, so the window has to match `base × scale`.
const HUD_BASE_WIDTH: f64 = 232.0;
/// 346 (was 312) — grown to fit the two new live percentile-low rows
/// (`Low1Pct`/`Low01Pct`) in the default tile grid without crowding the
/// existing rows. Must stay in lockstep with the frontend's hand-mirrored
/// copies: `HUD_BASE_HEIGHT` in hud.tsx and `.hud { height: }` in hud.css.
const HUD_BASE_HEIGHT: f64 = 346.0;
/// Gap between the overlay and the screen edge, in logical pixels.
const HUD_MARGIN: f64 = 16.0;

/// Applies the persisted HUD config's geometry — window size (scale) and
/// corner position — to the overlay window. Opacity is CSS-side: the window
/// is transparent and the frontend fades its content with the configured
/// value.
fn apply_hud_geometry(win: &tauri::WebviewWindow, hud: &HudConfig) {
    let scale = hud.scale.clamp(
        crate::hud_config::HUD_SCALE_MIN,
        crate::hud_config::HUD_SCALE_MAX,
    );
    // Geometry is best-effort (the overlay still works at the wrong size or
    // corner), but a failure is a silent gap — log it so the export can
    // explain a misplaced overlay.
    if let Err(e) = win.set_size(tauri::LogicalSize::new(
        HUD_BASE_WIDTH * scale,
        HUD_BASE_HEIGHT * scale,
    )) {
        crate::error_log::record(
            crate::error_log::LogLevel::Warn,
            "hud",
            format!("HUD window resize failed ({e}) — the overlay keeps its old size"),
        );
    }

    // Corner placement. Monitor metrics are physical pixels, so convert the
    // margin through the window's scale factor and work in physical space.
    let Ok(Some(monitor)) = win.primary_monitor() else {
        crate::error_log::record(
            crate::error_log::LogLevel::Warn,
            "hud",
            "HUD corner placement skipped — the overlay's primary monitor is unavailable",
        );
        return;
    };
    let Ok(outer) = win.outer_size() else {
        crate::error_log::record(
            crate::error_log::LogLevel::Warn,
            "hud",
            "HUD corner placement skipped — the overlay's outer size is unavailable",
        );
        return;
    };
    let Ok(sf) = win.scale_factor() else {
        crate::error_log::record(
            crate::error_log::LogLevel::Warn,
            "hud",
            "HUD corner placement skipped — the overlay's scale factor is unavailable",
        );
        return;
    };
    let margin = (HUD_MARGIN * sf).round() as i32;
    let mpos = monitor.position();
    let msize = monitor.size();
    let x = match hud.corner {
        HudCorner::TopLeft | HudCorner::BottomLeft => mpos.x + margin,
        HudCorner::TopRight | HudCorner::BottomRight => {
            mpos.x + msize.width as i32 - outer.width as i32 - margin
        }
    };
    let y = match hud.corner {
        HudCorner::TopLeft | HudCorner::TopRight => mpos.y + margin,
        HudCorner::BottomLeft | HudCorner::BottomRight => {
            mpos.y + msize.height as i32 - outer.height as i32 - margin
        }
    };
    if let Err(e) = win.set_position(tauri::PhysicalPosition::new(x, y)) {
        crate::error_log::record(
            crate::error_log::LogLevel::Warn,
            "hud",
            format!("HUD window reposition failed ({e}) — the overlay keeps its old corner"),
        );
    }
}

/// Re-entry guard for `toggle_hud`: opening/closing the overlay window is
/// slow enough that two rapid toggles (Dashboard button + HUD hotkey, or a
/// double-click) can interleave — both see "no window exists" and both try
/// to build, the second failing on the duplicate label and rolling
/// `hud_enabled` back to false while the first window is actually open. The
/// marker makes the second caller a no-op that just returns the current
/// state. Split into a struct (rather than a bare `AtomicBool`) so the
/// claim/release semantics are unit-testable without a Tauri runtime.
pub(crate) struct HudToggleInFlight(AtomicBool);

impl HudToggleInFlight {
    pub(crate) const fn new() -> Self {
        Self(AtomicBool::new(false))
    }

    /// Claims the marker; `true` means a toggle was already in flight, so
    /// the caller must no-op.
    pub(crate) fn try_begin(&self) -> bool {
        self.0.swap(true, Ordering::AcqRel)
    }

    /// Releases the claim.
    pub(crate) fn release(&self) {
        self.0.store(false, Ordering::Release);
    }
}

static HUD_TOGGLE_IN_FLIGHT: HudToggleInFlight = HudToggleInFlight::new();

/// Releases the in-flight marker when the toggle finishes — a Drop guard
/// so the `?` error paths can't leave the flag stuck (which would disable
/// HUD toggling until restart).
pub(crate) struct HudToggleGuard<'a>(&'a HudToggleInFlight);
impl Drop for HudToggleGuard<'_> {
    fn drop(&mut self) {
        self.0.release();
    }
}

// ── A/B testing ──────────────────────────────────────────────────────────

/// One arm as the frontend submits it: a stable id (validated by the same
/// rules as run ids — the verdict/store chokepoints reuse them) plus the
/// human label the verdict card shows.
#[derive(Clone, Deserialize)]
pub struct AbArmInput {
    pub arm_id: String,
    pub label: String,
}

async fn pick_folder_inner(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog().file().pick_folder(move |path| {
        let _ = tx.send(
            path.and_then(|p| p.into_path().ok())
                .map(|pb| pb.display().to_string()),
        );
    });
    tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

async fn pick_save_file_inner(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog().file().save_file(move |path| {
        let _ = tx.send(
            path.and_then(|p| p.into_path().ok())
                .map(|pb| pb.display().to_string()),
        );
    });
    tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Like [`pick_save_file_inner`], but pre-fills the dialog with a suggested
/// file name (e.g. `"downtown-chase-report.png"`) — used by the shareable-
/// report export, where re-typing the scene name every time would be
/// needless friction. The person can still change it.
async fn pick_save_file_named_inner(
    app: AppHandle,
    default_name: String,
) -> Result<Option<String>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .set_file_name(default_name)
        .save_file(move |path| {
            let _ = tx.send(
                path.and_then(|p| p.into_path().ok())
                    .map(|pb| pb.display().to_string()),
            );
        });
    tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}
