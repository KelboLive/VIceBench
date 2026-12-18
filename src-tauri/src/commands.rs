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
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::{
    ab_test::{AbArm, AbAxis, AbTest, AbVerdict, ActiveAb},
    app::{App, MessageKind},
    app_config::AppConfig,
    checkpoint::{CheckpointApply, apply_checkpoint},
    dxgi_vram::AdapterInfo,
    hardware::HardwareInfo,
    hud_config::{HudConfig, HudCorner},
    input_macro::{Macro, SceneState},
    metrics::{FrameSourceKind, Hitch, Snapshot},
    run_record::RunRecord,
    runner::Runner,
    scene_templates::SCENE_TEMPLATES,
    settings_ini::{self, SettingView, Values, When},
    telemetry::{
        AutoApply, OnboardingState, PendingSummary, RecordingStatus, RunStatus, SuiteStatus, Toast,
    },
};

/// The shared application state, behind a mutex: every command locks it,
/// mutates, and snapshots.
pub type SharedApp = Arc<Mutex<App>>;

/// How many live samples the frontend seeds its rolling graph buffer with
/// on mount (the telemetry stream keeps it topped up afterwards).
const RUN_TAIL_LEN: usize = 600;

// ── Wire payloads ───────────────────────────────────────────────────────

/// Everything the frontend needs to render all five tabs from scratch.
#[derive(Clone, Serialize)]
pub struct AppState {
    pub config: AppConfig,
    pub hardware: HardwareInfo,
    pub runner: RunnerInfo,
    pub scenes: Vec<SceneRow>,
    pub selected_scene: Option<usize>,
    pub recording_name: String,
    pub pending: Option<PendingSummary>,
    pub selected_template: Option<usize>,
    pub templates: Vec<TemplateRow>,
    pub history: Vec<RunRecord>,
    /// Every persisted A/B session, newest first (see [`crate::ab_test`]).
    pub ab_tests: Vec<AbTest>,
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
    pub listener_error: Option<String>,
    /// The last playback's injection failure, if any — mirrors `listener_error`.
    pub playback_error: Option<String>,
    pub hud_enabled: bool,
    pub plugin_overlay_on: bool,
    pub build_label: String,
    pub driver_label: String,
    /// The current message slot, so a toast already on screen survives a
    /// reload instead of vanishing.
    pub message: Option<Toast>,
}

#[derive(Clone, Serialize)]
pub struct RunnerInfo {
    /// The manual pick, if any.
    pub pick: Option<Runner>,
    /// The layer in effect right now (pick, or auto-detect).
    pub auto: Option<Runner>,
    pub options: Vec<RunnerOption>,
}

#[derive(Clone, Serialize)]
pub struct RunnerOption {
    pub id: Runner,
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
    /// When the scene was recorded, RFC3339 local time (see
    /// [`scene_recorded_at`]); `None` only if neither the stored
    /// `created_at` nor the file's mtime is available. The frontend slices
    /// the first 10 chars to render a plain date.
    pub recorded_at: Option<String>,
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
    pub text: &'static str,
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
}

#[derive(Clone, Serialize)]
pub struct AdapterRow {
    pub index: u32,
    pub name: String,
    pub dedicated_vram_mb: f64,
}

// ── Helpers ─────────────────────────────────────────────────────────────

/// Runs a mutation against the shared state and returns a fresh snapshot.
fn mutate<R>(app: &SharedApp, f: impl FnOnce(&mut App) -> R) -> Result<AppState, String> {
    let mut guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
    f(&mut guard);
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

fn snapshot(app: &App) -> AppState {
    let runner_options = Runner::ALL
        .iter()
        .map(|r| RunnerOption {
            id: *r,
            display_name: r.display_name(),
            blurb: r.blurb(),
        })
        .collect();

    let scenes = app
        .scenes
        .iter()
        .map(|(path, m)| SceneRow {
            name: m.name.clone(),
            category: m.category.clone(),
            requires_mods: m.requires_mods.clone(),
            starting_checkpoint: m.starting_checkpoint.clone(),
            duration_s: m.duration_ms as f64 / 1000.0,
            event_count: m.events.len(),
            content_hash: m.content_hash(),
            scene_state: m.scene_state.clone(),
            recorded_at: scene_recorded_at(path, m),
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
            let registry = settings_ini::ini_settings(runner)
                .iter()
                .map(setting_row)
                .collect();
            let launch_only = settings_ini::launch_only_settings(runner)
                .iter()
                .map(|s| LaunchOnlyRow {
                    label: s.label.to_string(),
                    about: s.about.to_string(),
                    env: s.env.map(str::to_string),
                })
                .collect();
            SettingsState {
                path: app.settings_path.as_ref().map(|p| p.display().to_string()),
                values: app.settings_values.clone(),
                pending: app.settings_pending.clone(),
                registry,
                launch_only,
            }
        }
        None => SettingsState {
            path: app.settings_path.as_ref().map(|p| p.display().to_string()),
            values: app.settings_values.clone(),
            pending: app.settings_pending.clone(),
            registry: Vec::new(),
            launch_only: Vec::new(),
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

    AppState {
        config: app.config.clone(),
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
        history: app.history.clone(),
        ab_tests: app.ab_store.list(),
        active_ab: app.active_ab.clone(),
        settings,
        onboarding: app.onboarding_visible().then(|| OnboardingState {
            steps: app.onboarding_steps(),
            next_tab: app.onboarding_next_tab().map(str::to_string),
        }),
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
        hotkey_label: app.input.hotkey_label(),
        hud_hotkey_label: app.input.hud_hotkey_label(),
        listener_error: app.input.listener_error(),
        playback_error: app.input.playback_error(),
        hud_enabled: app.hud_enabled,
        plugin_overlay_on: app.plugin_overlay_on,
        build_label: app.build_label.clone(),
        driver_label: app.driver_label.clone(),
        message: app.message.as_ref().map(|(text, kind, _)| Toast {
            text: text.clone(),
            kind: *kind,
        }),
    }
}

fn setting_row(s: &SettingView) -> SettingRow {
    SettingRow {
        key: s.key.to_string(),
        label: s.label.to_string(),
        about: s.about.to_string(),
        page: match s.page {
            settings_ini::Page::Picture => "picture",
            settings_ini::Page::Untested => "untested",
        },
        choices: s
            .choices
            .iter()
            .map(|c| ChoiceRow {
                text: c.text,
                value: c.value,
            })
            .collect(),
        when: match s.when {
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
                reason: Some(reason.to_string()),
            },
        },
        env: s.env.map(str::to_string),
    }
}

fn pending_summary(m: &Macro) -> PendingSummary {
    PendingSummary {
        duration_s: m.duration_ms as f64 / 1000.0,
        event_count: m.events.len(),
        category: m.category.clone(),
        requires_mods: m.requires_mods.clone(),
        starting_checkpoint: m.starting_checkpoint.clone(),
        scene_state: m.scene_state.clone(),
    }
}

fn run_status(run: &crate::app::ActiveRun) -> RunStatus {
    RunStatus {
        scene_name: run.scene_name.clone(),
        scene_starting_checkpoint: run.scene_starting_checkpoint.clone(),
        scene_requires_mods: run.scene_requires_mods.clone(),
        elapsed_s: run.elapsed().as_secs_f64(),
        target_s: run.target_duration.as_secs_f64(),
        progress: run.progress(),
        sample_count: run.samples.len(),
        hitch_count: run.hitches.len(),
    }
}

fn suite_status(app: &App) -> SuiteStatus {
    SuiteStatus {
        active: app.suite_active,
        remaining: app.suite_queue.len(),
        total: SCENE_TEMPLATES.len(),
        current_scene: app
            .suite_active
            .then(|| {
                app.selected_scene
                    .and_then(|i| app.scenes.get(i))
                    .map(|(_, m)| m.name.clone())
            })
            .flatten(),
    }
}

fn tail<T>(items: &[T], len: usize) -> Vec<T>
where
    T: Clone,
{
    let start = items.len().saturating_sub(len);
    items[start..].to_vec()
}

// ── State ───────────────────────────────────────────────────────────────

#[tauri::command]
pub fn get_state(app: State<'_, SharedApp>) -> Result<AppState, String> {
    let guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn refresh_hardware(app: State<'_, SharedApp>) -> Result<AppState, String> {
    // Read the adapter index, drop the lock, then probe — `hardware::probe`
    // enumerates every process and the DXGI adapters, which blocks; holding the
    // global lock across it would freeze telemetry (H1-class).
    let idx = extract(&app, |a| a.config.vram_adapter_index)?;
    let hw = crate::hardware::probe(idx);
    mutate(&app, |a| a.hardware = hw)
}

/// The onboarding banner's ✕: hide it for good and persist the dismissal.
#[tauri::command]
pub fn dismiss_onboarding(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        a.dismiss_onboarding();
    })
}

#[tauri::command]
pub fn list_adapters() -> Result<Vec<AdapterRow>, String> {
    crate::dxgi_vram::list_adapters()
        .map(|adapters| {
            adapters
                .iter()
                .map(|a: &AdapterInfo| AdapterRow {
                    index: a.index,
                    name: a.name.clone(),
                    dedicated_vram_mb: a.dedicated_vram_mb,
                })
                .collect()
        })
        .map_err(|e| format!("{e:#}"))
}

// ── Scenes ──────────────────────────────────────────────────────────────

#[tauri::command]
pub fn select_scene(app: State<'_, SharedApp>, index: Option<usize>) -> Result<AppState, String> {
    mutate(&app, |a| {
        a.selected_scene = index;
    })
}

#[tauri::command]
pub fn delete_scene(app: State<'_, SharedApp>, index: usize) -> Result<AppState, String> {
    mutate(&app, |a| {
        if index >= a.scenes.len() {
            return;
        }
        let (path, _) = a.scenes[index].clone();
        if std::fs::remove_file(&path).is_ok() {
            // Keep the selection pointing at the SAME scene: removing an entry
            // shifts every later scene down by one, so a selection past the
            // deleted index must follow it down (and one that IS the deleted
            // index clears). Without this, the highlight jumps to a different
            // scene — or past the end of the list.
            if a.selected_scene == Some(index) {
                a.selected_scene = None;
            } else if let Some(sel) = a.selected_scene
                && sel > index
            {
                a.selected_scene = Some(sel - 1);
            }
            // A queued reference suite holds scene INDICES too, so it goes
            // The suite queue stores scene names (not indices), so it survives
            // the re-sort from refresh_scenes. If the deleted scene was in the
            // queue, advance_suite_if_active will skip it and notify the user.
            a.refresh_scenes();
        }
    })
}

/// Renames a saved scene: updates the stored name (the display name lives in
/// the JSON's `name` field, not the file name), moves the `.vmacro.json` to its
/// new file-name form, and refreshes the list. Refuses while a benchmark,
/// replay or recording is driving the game, and when the old scene is gone or
/// the new name is already taken. The frontend sends `{ oldName, newName }`
/// (Tauri maps camelCase → snake_case); refusals come back as `Err` so the
/// Scenes tab's `commit` helper surfaces them as an error toast.
#[tauri::command]
pub fn rename_scene(
    app: State<'_, SharedApp>,
    old_name: String,
    new_name: String,
) -> Result<AppState, String> {
    let new_name = new_name.trim().to_string();
    if new_name.is_empty() {
        return Err("Name it before renaming.".to_string());
    }
    let mut guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
    // Renaming swaps the file out from under the scene list, so don't do it
    // while a benchmark, replay or recording is driving the game (same busy
    // gate as the preview/start guards above).
    if guard.active_run.is_some() || guard.input.is_playing() || guard.input.is_recording() {
        return Err(
            "A benchmark, replay or recording is in progress — let it finish first.".to_string(),
        );
    }
    // Locate the scene by its current name; the frontend sends the name it
    // rendered, so a stale snapshot (scene deleted elsewhere) lands here as
    // "not found" rather than renaming the wrong file.
    let Some(idx) = guard.scenes.iter().position(|(_, m)| m.name == old_name) else {
        return Err("That scene is no longer in your scenes folder.".to_string());
    };
    let old_path = guard.scenes[idx].0.clone();
    if !old_path.exists() {
        return Err("That scene is no longer in your scenes folder.".to_string());
    }
    // Same sanitizing rules `Macro::save` uses, so the new file name can't
    // escape the scenes folder or carry path-unsafe characters.
    let new_stem = crate::input_macro::sanitize_filename(&new_name);
    let new_path = guard
        .config
        .scenes_dir_abs()
        .join(format!("{new_stem}.vmacro.json"));
    if new_path.exists() {
        return Err(format!("A scene named {new_name} already exists."));
    }
    // The display name is the JSON's `name` field, not the file name, so update
    // it in place first, then move the file to its new name. Doing the content
    // update before the rename means a failed rename leaves the file at its old
    // path (recoverable) rather than a file at the new path still carrying the
    // old name.
    let mut macro_ = Macro::load(&old_path).map_err(|e| format!("{e:#}"))?;
    macro_.name = new_name.clone();
    let text = serde_json::to_string_pretty(&macro_).map_err(|e| e.to_string())?;
    std::fs::write(&old_path, text).map_err(|e| format!("{e:#}"))?;
    std::fs::rename(&old_path, &new_path).map_err(|e| format!("{e:#}"))?;
    // A rename keeps the scene at the SAME index — the list is ordered by
    // `created_at`, which the rename doesn't touch — so `selected_scene` and
    // `suite_queue` stay valid and need no repair (unlike `delete_scene`).
    guard.refresh_scenes();
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn select_template(
    app: State<'_, SharedApp>,
    index: Option<usize>,
) -> Result<AppState, String> {
    mutate(&app, |a| {
        a.selected_template = index;
    })
}

#[tauri::command]
pub fn save_pending_scene(app: State<'_, SharedApp>, name: String) -> Result<AppState, String> {
    let name = name.trim().to_string();
    if name.is_empty() {
        return Err("Name it before saving.".to_string());
    }
    mutate(&app, |a| {
        let Some(mut to_save) = a.pending_macro.clone() else {
            return;
        };
        to_save.name = name;
        match to_save.save(&a.config.scenes_dir_abs()) {
            Ok(()) => {
                a.pending_macro = None;
                a.recording_name.clear();
                a.refresh_scenes();
                a.notify("Scene saved.", MessageKind::Info);
            }
            Err(e) => a.notify(
                format!("Couldn't save the scene: {e:#}"),
                MessageKind::Error,
            ),
        }
    })
}

#[tauri::command]
pub fn discard_pending(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        a.pending_macro = None;
    })
}

// ── Scenes: pending-scene metadata ─────────────────────────────────────
// Edited in the pending card before saving; egui mutated these in-process,
// so the port stages them here and `save_pending_scene` persists them.

/// Stage the pending scene's category label (free text, e.g. "Driving").
#[tauri::command]
pub fn set_pending_category(app: State<'_, SharedApp>, name: String) -> Result<AppState, String> {
    mutate(&app, |a| {
        if let Some(pending) = &mut a.pending_macro {
            pending.category = name;
        }
    })
}

/// Stage the pending scene's starting checkpoint (free text describing where
/// the scene must start from).
#[tauri::command]
pub fn set_pending_checkpoint(app: State<'_, SharedApp>, name: String) -> Result<AppState, String> {
    mutate(&app, |a| {
        if let Some(pending) = &mut a.pending_macro {
            pending.starting_checkpoint = name;
        }
    })
}

/// Stage the pending scene's required third-party tools (the frontend splits
/// the comma-joined field and drops empties; e.g. ["Kerosene"]).
#[tauri::command]
pub fn set_pending_requires(
    app: State<'_, SharedApp>,
    mods: Vec<String>,
) -> Result<AppState, String> {
    mutate(&app, |a| {
        if let Some(pending) = &mut a.pending_macro {
            pending.requires_mods = mods;
        }
    })
}

#[tauri::command]
pub fn start_recording(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        // A pending scene waiting on a name/save would be silently overwritten
        // by `stop_recording` (which assigns `pending_macro` outright). The UI
        // hides the Start button while a pending exists, but the global hotkey
        // and a stale-snapshot race can still land here — refuse instead of
        // destroying the recording.
        if a.pending_macro.is_some() {
            a.notify(
                "Finish or discard the pending scene before starting a new recording.",
                MessageKind::Warn,
            );
            return;
        }
        // A recording already in progress would be silently thrown away —
        // `start_recording` clears the buffer and re-stamps the start time.
        // The UI hides the Start button while recording, but the global
        // hotkey and a stale-snapshot race can still land here, so refuse
        // instead of clobbering the running recording (same busy-gate style
        // as the benchmark/replay guards above).
        if !a.input.start_recording() {
            a.notify(
                "A recording is already in progress — stop it first.",
                MessageKind::Warn,
            );
        }
    })
}

#[tauri::command]
pub fn stop_recording(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        let macro_ = a.input.stop_recording(String::new());
        if macro_.events.is_empty() {
            a.notify(
                "No input was captured — make sure 'coming soon' (or any window) had focus while recording.",
                MessageKind::Warn,
            );
            return;
        }
        a.pending_macro = Some(macro_);
        a.apply_selected_template();
        a.notify(
            "Recording stopped — name and save it here.",
            MessageKind::Info,
        );
    })
}

#[tauri::command]
pub fn preview_pending(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        let Some(pending) = a.pending_macro.clone() else {
            return;
        };
        // Re-entry guard: don't replay into a game that's already being driven
        // by a benchmark or another preview — two player threads would inject
        // the same keys at once.
        if a.active_run.is_some() || a.input.is_playing() {
            a.notify(
                "A benchmark or replay is already running — let it finish first.",
                MessageKind::Warn,
            );
            return;
        }
        if a.monitor.is_attached() {
            let hwnd = a
                .monitor
                .pid()
                .and_then(crate::window_util::find_window_for_pid);
            if let Err(e) = a.input.play(pending, a.config.pre_roll(), None, hwnd) {
                a.notify(
                    format!("Could not start the preview replay: {e:#}"),
                    MessageKind::Error,
                );
                return;
            }
            a.notify(
                "Replaying the recording once — watch it, then come back here to save or discard.",
                MessageKind::Info,
            );
        } else {
            a.notify(
                "Launch 'coming soon' first — Preview replays the recording into it, same as a real run.",
                MessageKind::Warn,
            );
        }
    })
}

#[tauri::command]
pub fn stop_preview(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        a.input.stop_playback();
    })
}

/// Reads a value out of the shared state and releases the lock again, so a
/// blocking plugin round-trip can run WITHOUT the global `Mutex<App>` held.
/// Plugin I/O busy-polls for seconds (up to ~33s on a checkpointed start);
/// holding the lock that long freezes the telemetry thread and every other
/// command. The caller re-locks (via `mutate`) to apply the result.
fn extract<A>(app: &SharedApp, read: impl FnOnce(&App) -> A) -> Result<A, String> {
    let guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
    Ok(read(&guard))
}

/// A fresh snapshot with the lock taken once — for the "nothing to do" branches
/// of the split-lock commands, which still owe the frontend a state refresh.
fn snapshot_only(app: &SharedApp) -> Result<AppState, String> {
    let guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn capture_position(app: State<'_, SharedApp>) -> Result<AppState, String> {
    let dir = extract(&app, |a| a.config.vicehook_plugin_dir.clone())?;
    let Some(dir) = dir else {
        return snapshot_only(&app);
    };
    // Blocking plugin round-trip — no lock held, so telemetry keeps streaming.
    let captured = crate::vicehook_plugin::get_position(&dir);
    mutate(&app, |a| match captured {
        Ok((x, y, z, heading)) => {
            if let Some(pending) = &mut a.pending_macro {
                let state = pending.scene_state.get_or_insert_with(Default::default);
                state.x = x;
                state.y = y;
                state.z = z;
                state.heading = heading;
            }
            a.notify("Position captured.", MessageKind::Info);
        }
        Err(e) => a.notify(
            format!("Couldn't capture position: {e:#}"),
            MessageKind::Error,
        ),
    })
}

#[tauri::command]
pub fn capture_weapon(app: State<'_, SharedApp>) -> Result<AppState, String> {
    let dir = extract(&app, |a| a.config.vicehook_plugin_dir.clone())?;
    let Some(dir) = dir else {
        // Notify and return the snapshot in one lock acquisition.
        return mutate(&app, |a| {
            a.notify(
                "Can't capture weapon — no ViceHook plugin folder configured. Set one in App settings.",
                MessageKind::Warn,
            );
        });
    };
    let captured = crate::vicehook_plugin::get_weapon(&dir);
    mutate(&app, |a| match captured {
        Ok(hash) => {
            if let Some(pending) = &mut a.pending_macro {
                pending
                    .scene_state
                    .get_or_insert_with(Default::default)
                    .weapon_hash = Some(hash);
            }
            a.notify("Weapon captured.", MessageKind::Info);
        }
        Err(e) => a.notify(
            format!("Couldn't capture weapon: {e:#}"),
            MessageKind::Error,
        ),
    })
}

#[tauri::command]
pub fn capture_vehicle(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        let Some(dir) = a.config.kerosene_addon_dir.clone() else {
            a.notify(
                "Can't capture vehicle — no Kerosene addon folder configured. Set one in App settings.",
                MessageKind::Warn,
            );
            return;
        };
        match crate::kerosene_addon_plugin::capture_vehicle(&dir) {
            Ok(key) => {
                if let Some(pending) = &mut a.pending_macro {
                    pending
                        .scene_state
                        .get_or_insert_with(Default::default)
                        .vehicle_model_key = Some(key);
                }
                a.notify("Vehicle captured.", MessageKind::Info);
            }
            Err(e) => a.notify(
                format!("Couldn't capture vehicle: {e:#}"),
                MessageKind::Error,
            ),
        }
    })
}

#[tauri::command]
pub fn clear_scene_state(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        if let Some(pending) = &mut a.pending_macro {
            pending.scene_state = None;
        }
    })
}

/// Edits the pending scene's captured starting state by hand (weather id,
/// frozen weather, clear wanted level, god mode) — everything "Capture"
/// can't read back from the game.
#[tauri::command]
pub fn update_scene_state(
    app: State<'_, SharedApp>,
    state: SceneState,
) -> Result<AppState, String> {
    mutate(&app, |a| match &mut a.pending_macro {
        Some(pending) => pending.scene_state = Some(state),
        None => a.notify(
            "Nothing to edit — start a recording first, then set its starting state.",
            MessageKind::Warn,
        ),
    })
}

/// Resolves a typed vehicle display name to its 64-bit model key via the
/// verified catalog, so the frontend's vehicle picker can confirm a name
/// before saving it into a scene's `vehicle_name`. Errors for unknown names
/// or names without a verified key. The key comes back as a decimal string:
/// it's a 64-bit value that JavaScript numbers can't hold exactly, and the
/// frontend only needs it to confirm the name resolves (the scene stores the
/// name and the backend re-resolves it at apply time).
#[tauri::command]
pub fn resolve_vehicle_name(name: String) -> Result<String, String> {
    crate::vehicle_catalog::resolve(&name).map(|key| key.to_string())
}

#[tauri::command]
pub fn set_plugin_overlay(app: State<'_, SharedApp>, on: bool) -> Result<AppState, String> {
    // Set the flag and read the plugin dir under one lock, then release it so
    // the blocking round-trip doesn't freeze telemetry (H1).
    let dir = {
        let mut guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
        guard.set_plugin_overlay(on)
    };
    if let Some(dir) = dir
        && let Err(e) = crate::vicehook_plugin::set_overlay(&dir, on)
    {
        let _ = mutate(&app, |a| {
            a.notify(
                format!("Couldn't reach ViceBenchNatives: {e:#}"),
                MessageKind::Error,
            )
        });
    }
    snapshot_only(&app)
}

#[tauri::command]
pub fn install_reference_pack(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        a.install_reference_pack();
    })
}

// ── Dashboard: benchmark control ────────────────────────────────────────

/// The Start button: a scene with no starting checkpoint starts right
/// away; one that declares a checkpoint arms the "in position?" gate
/// instead (auto-applying its captured state first, if possible).
#[tauri::command]
pub fn request_start_benchmark(app: State<'_, SharedApp>) -> Result<AppState, String> {
    // Phase 1 (locked): the re-entry guard, then decide how this start proceeds.
    // A benchmark or replay already injecting input would be doubled by a second
    // player thread, corrupting the run — so refuse. (The reference suite starts
    // its next scene by calling `App::start_benchmark` directly, so it isn't
    // subject to this gate.) A non-checkpointed scene starts right away; a
    // checkpointed one arms the gate and, if there's a captured state, hands back
    // the plugin I/O to run outside the lock.
    enum Plan {
        Busy,
        Begin,
        // Boxed: CheckpointApply carries a whole scene state, and the other
        // variants are trivial; this enum is short-lived control flow, so
        // boxing keeps it small at no real cost.
        Checkpoint(Option<Box<CheckpointApply>>),
    }
    let plan = {
        let mut guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
        if guard.active_run.is_some() || guard.input.is_playing() {
            guard.notify(
                "A benchmark or replay is already running — let it finish first.",
                MessageKind::Warn,
            );
            Plan::Busy
        } else {
            let checkpoint = guard
                .selected_scene
                .and_then(|i| guard.scenes.get(i))
                .map(|(_, m)| m.starting_checkpoint.clone())
                .unwrap_or_default();
            if checkpoint.trim().is_empty() {
                guard.start_benchmark();
                Plan::Begin
            } else {
                let apply = guard.checkpoint_prepare();
                // Mark the upcoming unlocked teleport as in-flight so a Confirm
                // landing during the round-trip is refused instead of starting a
                // benchmark the teleport would then corrupt mid-run.
                if apply.is_some() {
                    guard.checkpoint_apply_in_flight = true;
                }
                Plan::Checkpoint(apply.map(Box::new))
            }
        }
    };
    match plan {
        // Phase 2 (UNLOCKED): the blocking plugin round-trip — telemetry keeps
        // streaming and other commands stay responsive while the game is set up.
        Plan::Checkpoint(Some(apply)) => {
            let result = apply_checkpoint(&apply);
            // Phase 3 (locked): record the outcome for the confirm row, but
            // only if this attempt's epoch is still the current one (a Cancel
            // or a newer Start during the unlocked round-trip moved it past).
            mutate(&app, |a| a.checkpoint_finish(apply.epoch, result))
        }
        // Nothing further to do; phase 1 already released the lock.
        Plan::Busy | Plan::Begin | Plan::Checkpoint(None) => snapshot_only(&app),
    }
}

#[tauri::command]
pub fn confirm_checkpoint(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        // Same re-entry guard as `request_start_benchmark` — this is the
        // "Yes, Start" half of a checkpointed Start (manual or mid-suite). By
        // the time a person clicks it, the previous scene's player thread has
        // exited, so the suite's checkpointed path still passes the gate.
        if a.active_run.is_some() || a.input.is_playing() {
            a.notify(
                "A benchmark or replay is already running — let it finish first.",
                MessageKind::Warn,
            );
            return;
        }
        // Only meaningful while the "in position?" gate is actually armed — a
        // stale or double click must not start a benchmark on its own.
        if !a.checkpoint_confirm_pending {
            return;
        }
        // The scene's captured state may still be teleporting in (the unlocked
        // plugin round-trip). Starting now would let that teleport land mid-run
        // and corrupt the recording — wait for it to finish first.
        if a.checkpoint_apply_in_flight {
            a.notify(
                "Still setting up the scene — give it a moment, then confirm.",
                MessageKind::Warn,
            );
            return;
        }
        a.checkpoint_confirm_pending = false;
        // A stray confirm during a settle window starts now; drop the deadline
        // so the telemetry thread's auto-start doesn't fire a second time.
        a.checkpoint_settle_until = None;
        a.start_benchmark();
        a.fail_suite_if_start_failed();
    })
}

#[tauri::command]
pub fn cancel_checkpoint(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        // Bump the checkpoint epoch so any in-flight attempt's `checkpoint_finish`
        // (which runs after the unlocked plugin round-trip) sees its stamp as
        // stale and drops the result instead of recording one for a checkpoint
        // the user just backed out of.
        a.checkpoint_gen += 1;
        // A cancel landing between prepare and apply must not leave a stale
        // plan that the telemetry thread still applies — drop it either way.
        a.pending_checkpoint_apply = None;
        // Backing out also cancels any settle window a verified apply armed.
        a.checkpoint_settle_until = None;
        if a.suite_active {
            a.cancel_suite();
        } else {
            a.checkpoint_confirm_pending = false;
        }
    })
}

#[tauri::command]
pub fn stop_benchmark(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        a.stop_benchmark(true);
    })
}

#[tauri::command]
pub fn queue_reference_suite(app: State<'_, SharedApp>) -> Result<AppState, String> {
    // Gate at QUEUE time, like the H2 fixes: a suite queued mid-run or
    // mid-preview would have its first scene start on top of whatever is
    // already injecting input (the advance path bypasses the Start gate).
    // Between scenes `active_run` is None and `is_playing()` is false, so
    // the suite still advances normally.
    //
    // The busy check and the queueing happen under ONE lock: checking in a
    // separate acquisition and queueing in another would let a concurrent
    // Start slip a benchmark in between, and the suite's first scene would
    // then start on top of it.
    let mut guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
    if guard.active_run.is_some() || guard.input.is_playing() {
        return Err("A benchmark or replay is already running — let it finish first.".to_string());
    }
    guard.queue_reference_suite();
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn cancel_suite(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        a.cancel_suite();
    })
}

#[tauri::command]
pub fn set_build_label(app: State<'_, SharedApp>, label: String) -> Result<AppState, String> {
    mutate(&app, |a| {
        a.build_label = label;
    })
}

#[tauri::command]
pub fn set_driver_label(app: State<'_, SharedApp>, label: String) -> Result<AppState, String> {
    mutate(&app, |a| {
        a.driver_label = label;
    })
}

/// Sets the benchmark duration (seconds) the dashboard's Duration field
/// controls. The old UI mutated `config.benchmark_duration_s` in place via a
/// DragValue; this is the lightweight bridge for that — it only touches this
/// one field and persists it, unlike the full `save_app_config` sequence.
#[tauri::command]
pub fn set_benchmark_duration(app: State<'_, SharedApp>, seconds: f64) -> Result<AppState, String> {
    mutate(&app, |a| {
        // Clamp both bounds and reject non-finite values — `seconds.max(1.0)`
        // alone lets infinity through, and a huge value would overflow
        // `Duration::from_secs_f64`.
        a.config.benchmark_duration_s = if seconds.is_finite() {
            seconds.clamp(1.0, 86400.0)
        } else {
            120.0
        };
        if let Err(e) = a.config.save() {
            a.notify(e, MessageKind::Error);
        }
    })
}

// ── HUD overlay window ──────────────────────────────────────────────────

/// Base (100% scale) inner size of the HUD window, in logical pixels. The
/// frontend lays its content out at exactly this size and CSS-scales it by
/// the configured factor, so the window has to match `base × scale`.
const HUD_BASE_WIDTH: f64 = 220.0;
const HUD_BASE_HEIGHT: f64 = 228.0;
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
    let _ = win.set_size(tauri::LogicalSize::new(
        HUD_BASE_WIDTH * scale,
        HUD_BASE_HEIGHT * scale,
    ));

    // Corner placement. Monitor metrics are physical pixels, so convert the
    // margin through the window's scale factor and work in physical space.
    let Ok(Some(monitor)) = win.primary_monitor() else {
        return;
    };
    let Ok(outer) = win.outer_size() else {
        return;
    };
    let Ok(sf) = win.scale_factor() else {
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
    let _ = win.set_position(tauri::PhysicalPosition::new(x, y));
}

/// Re-entry guard for `toggle_hud`: opening/closing the overlay window is
/// slow enough that two rapid toggles (Dashboard button + HUD hotkey, or a
/// double-click) can interleave — both see "no window exists" and both try
/// to build, the second failing on the duplicate label and rolling
/// `hud_enabled` back to false while the first window is actually open. The
/// flag makes the second caller a no-op that just returns the current state.
static HUD_TOGGLE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// Releases `HUD_TOGGLE_IN_FLIGHT` when the toggle finishes — a Drop guard
/// so the `?` error paths can't leave the flag stuck (which would disable
/// HUD toggling until restart).
struct HudToggleGuard;
impl Drop for HudToggleGuard {
    fn drop(&mut self) {
        HUD_TOGGLE_IN_FLIGHT.store(false, Ordering::Release);
    }
}

/// Opens or closes the small always-on-top HUD window. Created on demand
/// (the old egui version showed a second viewport the same way); the HUD
/// page listens to the same "telemetry" events as the main window.
#[tauri::command]
pub async fn toggle_hud(handle: AppHandle) -> Result<AppState, String> {
    let app = handle.state::<SharedApp>().inner().clone();
    if HUD_TOGGLE_IN_FLIGHT.swap(true, Ordering::AcqRel) {
        // A toggle is already building/closing the window — this one is a
        // no-op; return the current snapshot so the caller stays in sync.
        let guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
        return Ok(snapshot(&guard));
    }
    let _in_flight = HudToggleGuard;
    let (enabled, hud_cfg) = {
        let mut guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
        // Self-healing: if the window was dismissed through its own ✕ (the
        // OS title bar, which can't run a command), treat the toggle as
        // "open" again instead of desyncing the flag from reality.
        let exists = handle.get_webview_window("hud").is_some();
        guard.hud_enabled = !exists;
        (guard.hud_enabled, guard.config.hud.clone())
    };
    let scale = hud_cfg.scale.clamp(
        crate::hud_config::HUD_SCALE_MIN,
        crate::hud_config::HUD_SCALE_MAX,
    );

    if enabled {
        if let Some(existing) = handle.get_webview_window("hud") {
            // Re-apply the persisted geometry on re-open, in case the config
            // changed while the window was closed.
            apply_hud_geometry(&existing, &hud_cfg);
            let _ = existing.show();
            let _ = existing.set_focus();
        } else {
            // Creating a window on Windows deadlocks if `build()` runs on the
            // main thread from a synchronous command (the Webview2 issue); this
            // is an async command, so `build()` runs on the async runtime's
            // thread instead.
            let builder = tauri::WebviewWindowBuilder::new(
                &handle,
                "hud",
                tauri::WebviewUrl::App("hud.html".into()),
            )
            .title("VIceBench — live")
            // 228 tall: the stat grid grew a sixth row (RAM) alongside FPS /
            // Frame / CPU / VRAM / Hitches, and the window is fixed-size with
            // overflow:hidden, so it needs the extra room to avoid clipping the
            // progress bar. Scaled by the configured factor (see
            // `apply_hud_geometry`).
            .inner_size(HUD_BASE_WIDTH * scale, HUD_BASE_HEIGHT * scale)
            .resizable(false)
            .always_on_top(true)
            // Transparent so the configured opacity can show the game through
            // the overlay; `no_redirection_bitmap` avoids the white flash this
            // causes on Windows at creation.
            .transparent(true)
            .no_redirection_bitmap(true);
            if let Err(e) = builder.build() {
                // Opening failed: roll the flag back so it matches reality (no
                // window exists) and tell the user, rather than leaving
                // `hud_enabled = true` pointing at a window that never appeared.
                // Rolling back (not just notifying) keeps the snapshot honest —
                // the next toggle then retries from a clean "off" state.
                let mut guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
                guard.hud_enabled = false;
                guard.notify(
                    format!("Couldn't open the HUD window: {e}"),
                    MessageKind::Error,
                );
            } else if let Some(win) = handle.get_webview_window("hud") {
                apply_hud_geometry(&win, &hud_cfg);
            }
        }
    } else if let Some(existing) = handle.get_webview_window("hud") {
        let _ = existing.close();
    }

    let guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
    Ok(snapshot(&guard))
}

/// The HUD window's own close button (✕) — tells the backend so the
/// toggle state stays in sync.
#[tauri::command]
pub fn hud_closed(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        a.hud_enabled = false;
    })
}

// ── History ─────────────────────────────────────────────────────────────

#[tauri::command]
pub fn delete_run(app: State<'_, SharedApp>, id: String) -> Result<AppState, String> {
    mutate(&app, |a| match a.run_store.delete(&id) {
        Ok(()) => {
            a.refresh_history();
            a.notify(format!("Deleted run {id}."), MessageKind::Info);
        }
        Err(e) => {
            a.notify(
                format!("Couldn't delete the run: {e:#}"),
                MessageKind::Error,
            );
        }
    })
}

#[tauri::command]
pub fn get_run_detail(app: State<'_, SharedApp>, id: String) -> Result<RunDetail, String> {
    // Phase 1 (locked): find the record and clone the store handle (a
    // PathBuf), then release — parsing a long run's samples.csv under the
    // lock would freeze telemetry and every other command (B-3).
    let (record, store) = extract(&app, |a| {
        (
            a.history.iter().find(|r| r.id == id).cloned(),
            a.run_store.clone(),
        )
    })?;
    let Some(record) = record else {
        return Err("That run is no longer in History.".to_string());
    };
    // Phase 2 (UNLOCKED): CSV parsing.
    let samples = store.load_samples(&id).map_err(|e| format!("{e:#}"))?;
    let hitches = store.load_hitches(&id).map_err(|e| format!("{e:#}"))?;
    Ok(RunDetail {
        record,
        samples,
        hitches,
    })
}

// ── Game settings ───────────────────────────────────────────────────────

#[tauri::command]
pub fn save_settings(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        let Some(path) = a.settings_path.clone() else {
            a.notify(
                "Can't save game settings — no settings.ini found. Point VIceBench at your layer folder first.",
                MessageKind::Warn,
            );
            return;
        };
        let Some(runner) = a.config.active_runner() else {
            a.notify(
                "Can't save game settings — pick a runner in App settings first.",
                MessageKind::Warn,
            );
            return;
        };
        match settings_ini::save(runner, &path, &a.settings_pending) {
            Ok(()) => {
                a.settings_values = a.settings_pending.clone();
                a.notify(
                    format!(
                        "Saved. Changes marked \u{201c}needs restart\u{201d} apply next time {} launches.",
                        runner.display_name()
                    ),
                    MessageKind::Info,
                );
            }
            Err(e) => a.notify(
                format!("Couldn't save your game settings: {e:#}"),
                MessageKind::Error,
            ),
        }
    })
}

/// Stage a single game-setting edit, mirroring egui's direct mutation of
/// `settings_pending` (game_settings.rs:166-172). An empty token means
/// "Default" — the key is removed from the pending map, so nothing is written
/// for it on save. The token is the raw ini token (`Choice.text`), never the
/// numeric `Choice.value`.
///
/// The key and token are validated against the active runner's registry at
/// this boundary: the editor must never stage — and `save_settings` would
/// then write — a key or value the layer wouldn't recognize (settings_ini's
/// own docs promise exactly that). The frontend only ever sends the raw
/// `Choice.text` from the dropdowns, so this rejects crafted calls without
/// touching real use; refusals come back as `Err` like the other guards.
#[tauri::command]
pub fn set_setting_pending(
    app: State<'_, SharedApp>,
    key: String,
    token: String,
) -> Result<AppState, String> {
    let mut refused: Option<String> = None;
    let state = mutate(&app, |a| {
        let Some(runner) = a.config.active_runner() else {
            refused =
                Some("Pick a runner in App settings before editing game settings.".to_string());
            return;
        };
        let settings = settings_ini::ini_settings(runner);
        let Some(setting) = settings.iter().find(|s| s.key == key) else {
            refused = Some(format!("\"{key}\" isn't a setting this layer ships."));
            return;
        };
        if token.is_empty() {
            a.settings_pending.remove(&key);
        } else if setting.choices.iter().any(|c| c.text == token) {
            a.settings_pending.insert(key, token);
        } else {
            refused = Some(format!("\"{token}\" isn't one of {key}'s choices."));
        }
    })?;
    match refused {
        Some(msg) => Err(msg),
        None => Ok(state),
    }
}

/// "Reset to Defaults": drop every staged edit so all settings read Default.
/// Nothing is written to the file until Save is pressed.
#[tauri::command]
pub fn clear_settings_pending(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        a.settings_pending.clear();
    })
}

// ── App settings ────────────────────────────────────────────────────────

#[tauri::command]
pub fn set_runner_pick(
    app: State<'_, SharedApp>,
    runner: Option<Runner>,
) -> Result<AppState, String> {
    // Refusing mid-run returns an Err (not a warn + Ok) so the caller knows
    // the pick didn't apply — the frontend surfaces command-level errors as
    // a toast. The check and the mutation share ONE lock (like
    // `queue_reference_suite`): checking in a separate acquisition would let
    // a concurrent Start slip a benchmark in between.
    let mut refused: Option<String> = None;
    let state = mutate(&app, |a| {
        // Switching the runner re-points the monitor at a new target exe, which
        // detaches it from whatever game is being benchmarked right now and
        // would silently stop collecting frame data mid-run.
        if a.active_run.is_some() || a.input.is_playing() {
            refused = Some(
                "A benchmark or replay is running — change the runner once it finishes."
                    .to_string(),
            );
            return;
        }
        a.config.runner = runner;
        a.config.autodetect_picked_root();
        // A runner change moves the target exe, the caption marker and the
        // settings.ini path all at once. Refresh the runner-dependent derived
        // state right away so the Game Settings tab always reflects the layer
        // in effect — otherwise a Save there would write the new runner's keys
        // into the old runner's ini (cross-layer corruption). This mirrors the
        // settings half of `save_app_config`; the persisting / re-probe / history
        // parts stay on "Save App Settings", which is what makes the pick durable.
        a.config.sync_target_exe_to_runner();
        if let Some(r) = a.config.active_runner() {
            a.monitor.set_caption_marker(r.caption_marker());
        }
        a.monitor.set_exe_name(a.config.target_exe.clone());
        a.settings_path = a.config.resolve_settings_ini_path();
        match (a.config.active_runner(), a.settings_path.as_deref()) {
            (Some(r), Some(path)) => match settings_ini::load(r, path) {
                Ok(values) => {
                    a.settings_values = values;
                    a.settings_pending = a.settings_values.clone();
                }
                Err(e) => {
                    a.settings_values = Values::new();
                    a.settings_pending = a.settings_values.clone();
                    a.notify(
                        format!("Couldn't read the layer's settings.ini: {e:#}"),
                        MessageKind::Warn,
                    );
                }
            },
            _ => {
                a.settings_values = Values::new();
                a.settings_pending = a.settings_values.clone();
            }
        }
    })?;
    match refused {
        Some(msg) => Err(msg),
        None => Ok(state),
    }
}

/// Replicates the old `apply_and_save` sequence exactly: re-resolve
/// everything from the layer in effect, persist, and re-probe.
#[tauri::command]
pub fn save_app_config(
    handle: AppHandle,
    app: State<'_, SharedApp>,
    config: AppConfig,
) -> Result<AppState, String> {
    // Probe hardware OUTSIDE the lock — `hardware::probe` enumerates every
    // process and the DXGI adapters, which blocks (H1-class). `vram_adapter_index`
    // isn't touched by `sanitize`/`sync_target_exe_to_runner`, so probing the
    // incoming config's index up front is equivalent to probing the saved one.
    let hardware = crate::hardware::probe(config.vram_adapter_index);
    // Refusing mid-run returns an Err (not a warn + Ok): the frontend's
    // `.then` would otherwise mark an unsaved draft as saved and drop the
    // edits. The check and the mutation share ONE lock (like
    // `queue_reference_suite`).
    let mut refused: Option<String> = None;
    let state = mutate(&app, |a| {
        // Saving re-points the monitor at the (possibly new) target exe, which
        // detaches it from whatever game is being benchmarked right now and
        // would silently stop collecting frame data mid-run.
        if a.active_run.is_some() || a.input.is_playing() {
            refused = Some(
                "A benchmark or replay is running — save app settings once it finishes."
                    .to_string(),
            );
            return;
        }
        // One message slot per snapshot: collect everything that went wrong
        // and report it once, so a warning isn't silently overwritten by the
        // "saved" confirmation.
        let mut warnings: Vec<String> = Vec::new();
        a.config = config;
        // The frontend supplies the whole config; clamp durations before they
        // can reach `Duration::from_secs_f64` (see `AppConfig::sanitize`).
        a.config.sanitize();
        a.config.sync_target_exe_to_runner();
        if let Some(runner) = a.config.active_runner() {
            a.monitor.set_caption_marker(runner.caption_marker());
        }
        if let Err(e) = a.config.save() {
            warnings.push(e);
        }
        if let Some(msg) = a.input.set_hotkey(a.config.recording_hotkey.as_deref()) {
            warnings.push(msg);
        }
        if let Some(msg) = a.input.set_hud_hotkey(a.config.hud_hotkey.as_deref()) {
            warnings.push(msg);
        }
        a.input
            .set_mid_idle_trim_ms((a.config.mid_recording_idle_trim_s.max(0.0) * 1000.0) as u64);
        a.monitor.set_exe_name(a.config.target_exe.clone());
        a.monitor.set_vram_adapter(a.config.vram_adapter_index);
        a.monitor.set_presentmon(
            a.config.presentmon_exe.clone(),
            a.config.presentmon_template.clone(),
        );
        a.run_store = crate::run_record::RunStore::new(a.config.output_dir_abs());
        a.refresh_history();
        a.refresh_scenes();
        a.settings_path = a.config.resolve_settings_ini_path();
        match (a.config.active_runner(), a.settings_path.as_deref()) {
            (Some(runner), Some(path)) => match settings_ini::load(runner, path) {
                Ok(values) => {
                    a.settings_values = values;
                    a.settings_pending = a.settings_values.clone();
                }
                Err(e) => {
                    a.settings_values = Values::new();
                    a.settings_pending = a.settings_values.clone();
                    warnings.push(format!("Couldn't read the layer's settings.ini: {e:#}"));
                }
            },
            _ => {
                a.settings_values = Values::new();
                a.settings_pending = a.settings_values.clone();
            }
        }
        a.hardware = hardware;
        if warnings.is_empty() {
            a.notify("App settings saved.", MessageKind::Info);
        } else {
            a.notify(
                format!("App settings saved, but: {}", warnings.join(" ")),
                MessageKind::Warn,
            );
        }
    })?;

    // Refused mid-run: nothing was saved, so nothing gets live-applied.
    if let Some(msg) = refused {
        return Err(msg);
    }

    // Live-apply the HUD overlay's appearance: geometry (size + corner) is
    // set directly on the window; tiles/opacity travel to the HUD page via
    // the "hud-config" event. Only while the overlay is open — a closed one
    // reads the persisted config when it next opens.
    if let Some(win) = handle.get_webview_window("hud") {
        apply_hud_geometry(&win, &state.config.hud);
        let _ = handle.emit("hud-config", &state.config.hud);
    }

    Ok(state)
}

// ── Companion plugins ────────────────────────────────────────────────────

/// Local-only status for the App-settings "Companion plugins" card: where
/// the game folder was found, and whether each plugin's `.asi` is in place.
/// No network, so it's safe to call on every tab mount.
#[tauri::command]
pub fn plugin_status(
    app: State<'_, SharedApp>,
) -> Result<crate::plugin_install::CompanionPluginStatus, String> {
    extract(&app, crate::plugin_install::status)
}

/// Downloads + installs one companion plugin from the latest GitHub release
/// into the game's mods folder, and fills in the matching plugin-dir config
/// field. The network + file work runs off the main thread (`spawn_blocking`)
/// so the UI keeps streaming telemetry while it's in flight.
#[tauri::command]
pub async fn install_companion_plugin(
    app: State<'_, SharedApp>,
    plugin: String,
) -> Result<AppState, String> {
    let plugin = crate::plugin_install::CompanionPlugin::parse(&plugin)
        .ok_or_else(|| format!("unknown companion plugin '{plugin}'"))?;

    // Busy gate + game-dir detection, both under one short lock hold.
    let (game_dir, busy) = extract(&app, |a| {
        (
            crate::plugin_install::detect_game_dir(a).map(|(dir, _)| dir),
            a.active_run.is_some() || a.input.is_playing(),
        )
    })?;
    if busy {
        return Err(
            "A benchmark or replay is running — install companion plugins once it finishes."
                .to_string(),
        );
    }
    let Some(game_dir) = game_dir else {
        return Err(
            "Couldn't find 'coming soon's folder — launch it through the layer first, or set the plugin dirs by hand in Paths."
                .to_string(),
        );
    };

    // Network + file I/O off the main thread — the UI keeps responding.
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        crate::plugin_install::install(plugin, &game_dir)
    })
    .await
    .map_err(|_| "the install task failed to start".to_string())?;
    let outcome = outcome?;

    // Apply the config fill-in under the lock, persist, notify, and hand the
    // frontend a fresh state (its draft re-syncs from the new config).
    mutate(&app, |a| {
        if let Some(dir) = outcome.vicehook_plugin_dir {
            a.config.vicehook_plugin_dir = Some(dir);
        }
        if let Some(dir) = outcome.kerosene_addon_dir {
            a.config.kerosene_addon_dir = Some(dir);
        }
        if let Err(e) = a.config.save() {
            a.notify(e, MessageKind::Error);
        }
        a.notify(outcome.message, MessageKind::Info);
    })
}

// ── Native dialogs ──────────────────────────────────────────────────────

/// Picks a folder; returns its path as display text, or `None` if
/// dismissed. The dialog runs on the main thread, so this command awaits
/// a channel filled by the plugin's callback instead of blocking.
#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    pick_folder_inner(app).await
}

/// Picks a file; same channel pattern as [`pick_folder`].
#[tauri::command]
pub async fn pick_file(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog().file().pick_file(move |path| {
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

// ── Scene dialogs (combined: pick + act + notify) ───────────────────────

#[tauri::command]
pub async fn import_scene_dialog(app: AppHandle) -> Result<AppState, String> {
    let state = app.state::<SharedApp>().inner().clone();
    let picked = pick_file(app).await?;
    let Some(path) = picked else {
        let guard = state
            .lock()
            .map_err(|_| "state lock poisoned".to_string())?;
        return Ok(snapshot(&guard));
    };
    mutate(&state, |a| {
        let path = std::path::Path::new(&path);
        match Macro::load(path) {
            Ok(scene) => {
                // An empty/whitespace name would save as the hidden
                // ".vmacro.json" (sanitize_filename of "" is "") and show up
                // as a nameless ghost in the list — reject it like
                // `rename_scene` rejects an empty new name.
                if scene.name.trim().is_empty() {
                    a.notify(
                        "That scene file has no name — it can't be imported.",
                        MessageKind::Error,
                    );
                    return;
                }
                let name = scene.name.clone();
                if let Err(e) = scene.save(&a.config.scenes_dir_abs()) {
                    a.notify(
                        format!("Couldn't import the scene: {e:#}"),
                        MessageKind::Error,
                    );
                    return;
                }
                a.refresh_scenes();
                a.notify(format!("Imported scene \"{name}\"."), MessageKind::Info);
            }
            Err(e) => a.notify(
                format!("Couldn't read the scene file: {e:#}"),
                MessageKind::Error,
            ),
        }
    })
}

// ── History dialogs (combined: pick + act + notify) ─────────────────────

#[tauri::command]
pub async fn import_run_dialog(app: AppHandle) -> Result<AppState, String> {
    let state = app.state::<SharedApp>().inner().clone();
    let picked = pick_folder_inner(app).await?;
    let Some(dir) = picked else {
        let guard = state
            .lock()
            .map_err(|_| "state lock poisoned".to_string())?;
        return Ok(snapshot(&guard));
    };
    mutate(&state, |a| {
        match a.run_store.import(std::path::Path::new(&dir)) {
            Ok(id) => {
                a.refresh_history();
                a.notify(format!("Imported run {id}."), MessageKind::Info);
            }
            Err(e) => a.notify(
                format!("Couldn't import the run: {e:#}"),
                MessageKind::Error,
            ),
        }
    })
}

#[tauri::command]
pub async fn import_runs_folder_dialog(app: AppHandle) -> Result<AppState, String> {
    let state = app.state::<SharedApp>().inner().clone();
    let picked = pick_folder_inner(app).await?;
    let Some(dir) = picked else {
        let guard = state
            .lock()
            .map_err(|_| "state lock poisoned".to_string())?;
        return Ok(snapshot(&guard));
    };
    mutate(&state, |a| {
        match a.run_store.import_many(std::path::Path::new(&dir)) {
            Ok((count, skipped)) => {
                a.refresh_history();
                if skipped.is_empty() {
                    a.notify(format!("Imported {count} run(s)."), MessageKind::Info);
                } else {
                    let names: Vec<String> = skipped.iter().map(|(name, _)| name.clone()).collect();
                    a.notify(
                        format!("Imported {count} run(s); skipped: {}.", names.join(", ")),
                        MessageKind::Info,
                    );
                }
            }
            Err(e) => a.notify(
                format!("Couldn't import the runs: {e:#}"),
                MessageKind::Error,
            ),
        }
    })
}

#[tauri::command]
pub async fn export_all_csv_dialog(app: AppHandle) -> Result<AppState, String> {
    let state = app.state::<SharedApp>().inner().clone();
    let picked = pick_save_file_inner(app).await?;
    let Some(file) = picked else {
        let guard = state
            .lock()
            .map_err(|_| "state lock poisoned".to_string())?;
        return Ok(snapshot(&guard));
    };
    mutate(
        &state,
        |a| match crate::run_record::RunStore::export_all_csv(
            &a.history,
            std::path::Path::new(&file),
        ) {
            Ok(()) => a.notify(format!("Every run exported to {file}"), MessageKind::Info),
            Err(e) => a.notify(
                format!("Couldn't export the CSV: {e:#}"),
                MessageKind::Error,
            ),
        },
    )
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

/// Creates a session: pins the selected scene (name + content hash +
/// starting checkpoint) and the current settings/hardware/driver, labels
/// the arms, and remembers how many runs per arm the person intends to
/// take. Pinning by hash — not just name — means a re-recorded scene with
/// the same name doesn't silently count toward the verdict.
#[tauri::command]
pub fn create_ab_test(
    app: State<'_, SharedApp>,
    scene_index: usize,
    axis: AbAxis,
    arms: Vec<AbArmInput>,
    control_arm_id: String,
    repetitions: u32,
    target_setting: Option<String>,
) -> Result<AppState, String> {
    let mut guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;

    let Some((_, scene)) = guard.scenes.get(scene_index) else {
        return Err(
            "Pick a scene to pin first — the session replays exactly this recording.".to_string(),
        );
    };
    if arms.is_empty() {
        return Err("An A/B session needs at least one option.".to_string());
    }
    let control = control_arm_id.trim().to_string();
    let mut seen = std::collections::BTreeSet::new();
    for arm in &arms {
        let id = arm.arm_id.trim();
        if id.is_empty() {
            return Err("Every option needs an id.".to_string());
        }
        // Same id rules as runs: the store's path chokepoint rejects whatever
        // this accepts, so validate here to fail with a useful message.
        crate::run_record::validate_run_id(id).map_err(|e| format!("Option id \"{id}\": {e}"))?;
        if !seen.insert(id.to_string()) {
            return Err(format!("Option id \"{id}\" is used twice."));
        }
    }
    if !arms.iter().any(|a| a.arm_id.trim() == control) {
        return Err("The baseline must be one of the options.".to_string());
    }

    let test = AbTest {
        id: crate::ab_test::make_ab_id(&scene.name),
        axis,
        scene_name: scene.name.clone(),
        scene_macro_hash: scene.content_hash(),
        scene_starting_checkpoint: scene.starting_checkpoint.clone(),
        settings_snapshot: guard.settings_values.clone(),
        hardware: guard.hardware.clone(),
        driver_version: (!guard.driver_label.trim().is_empty())
            .then(|| guard.driver_label.trim().to_string()),
        arms: arms
            .iter()
            .map(|a| AbArm {
                arm_id: a.arm_id.trim().to_string(),
                label: {
                    let label = a.label.trim();
                    if label.is_empty() {
                        a.arm_id.trim().to_string()
                    } else {
                        label.to_string()
                    }
                },
            })
            .collect(),
        control_arm_id: control,
        repetitions: repetitions.clamp(1, 20),
        created_at: chrono::Local::now().to_rfc3339(),
        // Only the Settings axis has a target setting; anything else gets None.
        target_setting: match axis {
            AbAxis::Settings => target_setting
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty()),
            _ => None,
        },
    };

    match guard.ab_store.save(&test) {
        Ok(_) => {
            guard.notify(
                format!("A/B session created — pinned to \"{}\". Runs from now on are tagged with the baseline.", test.scene_name),
                MessageKind::Info,
            );
            // Tag the next runs with the control arm, so the first repetition
            // is one click away on the Dashboard.
            guard.active_ab = Some(ActiveAb {
                test_id: test.id.clone(),
                arm_id: test.control_arm_id.clone(),
            });
        }
        Err(e) => guard.notify(
            format!("Couldn't save the A/B session: {e:#}"),
            MessageKind::Error,
        ),
    }
    Ok(snapshot(&guard))
}

#[tauri::command]
pub fn delete_ab_test(app: State<'_, SharedApp>, id: String) -> Result<AppState, String> {
    mutate(&app, |a| {
        match a.ab_store.delete(&id) {
            Ok(()) => {
                // Runs tagged with this session keep their (now dangling) tag —
                // the verdict simply can't be computed for a deleted session.
                if a.active_ab.as_ref().is_some_and(|ab| ab.test_id == id) {
                    a.active_ab = None;
                }
                a.notify(format!("Deleted A/B session {id}."), MessageKind::Info);
            }
            Err(e) => a.notify(
                format!("Couldn't delete the A/B session: {e:#}"),
                MessageKind::Error,
            ),
        }
    })
}

/// Tags runs started from now on with this session + arm. Persists across
/// runs until cleared or the session is deleted — repetitions of the same
/// arm accumulate without re-picking.
#[tauri::command]
pub fn set_active_ab(
    app: State<'_, SharedApp>,
    test_id: String,
    arm_id: String,
) -> Result<AppState, String> {
    mutate(&app, |a| {
        let Some(test) = a.ab_store.load(&test_id) else {
            a.notify(
                format!("A/B session {test_id} doesn't exist."),
                MessageKind::Error,
            );
            return;
        };
        if !test.arms.iter().any(|arm| arm.arm_id == arm_id) {
            a.notify(
                format!("Option \"{arm_id}\" isn't part of that session."),
                MessageKind::Error,
            );
            return;
        }
        a.active_ab = Some(ActiveAb { test_id, arm_id });
        a.notify(
            "Runs from now on are tagged with this A/B session.",
            MessageKind::Info,
        );
    })
}

#[tauri::command]
pub fn clear_active_ab(app: State<'_, SharedApp>) -> Result<AppState, String> {
    mutate(&app, |a| {
        a.active_ab = None;
        a.notify(
            "A/B tag cleared — runs won't be attributed.",
            MessageKind::Info,
        );
    })
}

/// The verdict for one session, computed from the runs tagged with it.
/// On demand (like [`get_run_detail`]) — not part of every snapshot.
#[tauri::command]
pub fn ab_verdict(app: State<'_, SharedApp>, test_id: String) -> Result<AbVerdict, String> {
    let guard = app.lock().map_err(|_| "state lock poisoned".to_string())?;
    let test = guard
        .ab_store
        .load(&test_id)
        .ok_or_else(|| format!("A/B session {test_id} doesn't exist."))?;
    Ok(crate::ab_test::compute_verdict(&test, &guard.history))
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
