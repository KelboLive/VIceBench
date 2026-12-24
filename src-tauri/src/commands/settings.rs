use super::*;

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};

use crate::{
    app::MessageKind,
    app_config::AppConfig,
    hud_config::HudConfig,
    runner::LayerId,
    settings_ini::{self, Values},
};

pub(crate) fn set_plugin_overlay_inner(app: &SharedApp, on: bool) -> Result<AppState, String> {
    // Set the flag and read the plugin dir under one lock, then release it so
    // the blocking round-trip doesn't freeze telemetry (H1).
    let dir = {
        let mut guard = crate::commands::lock_app(app);
        guard.set_plugin_overlay(on)
    };
    if let Some(dir) = dir
        && let Err(e) = crate::vicehook_plugin::set_overlay(&dir, on)
    {
        let _ = mutate(app, |a| {
            a.notify(
                format!("Couldn't reach ViceBenchNatives: {e:#}"),
                MessageKind::Error,
            )
        });
    }
    snapshot_only(app)
}

#[tauri::command]
pub fn set_plugin_overlay(app: State<'_, SharedApp>, on: bool) -> Result<AppState, String> {
    set_plugin_overlay_inner(&app, on)
}

/// The state half of [`toggle_hud`]: applies the self-healing rule and hands
/// back the flag + persisted HUD config the window work needs. Split out so
/// the flag logic is testable without a Tauri runtime.
pub(crate) fn toggle_hud_flag_inner(
    app: &SharedApp,
    hud_window_exists: bool,
) -> Result<(bool, HudConfig), String> {
    let mut guard = crate::commands::lock_app(app);
    // Self-healing: if the window was dismissed through its own ✕ (the
    // OS title bar, which can't run a command), treat the toggle as
    // "open" again instead of desyncing the flag from reality.
    guard.hud_enabled = !hud_window_exists;
    Ok((guard.hud_enabled, guard.config.hud.clone()))
}

/// The rollback half of [`toggle_hud`]: the HUD window build failed, so put
/// the flag back to "off" (matching reality — no window exists) and tell the
/// user, rather than leaving `hud_enabled = true` pointing at a window that
/// never appeared. Split out so the rollback is testable without a Tauri
/// runtime.
pub(crate) fn hud_open_failed_inner(app: &SharedApp, err: &str) -> Result<AppState, String> {
    mutate(app, |a| {
        a.hud_enabled = false;
        a.notify(
            format!("Couldn't open the HUD window: {err}"),
            MessageKind::Error,
        );
    })
}

/// Opens or closes the small always-on-top HUD window. Created on demand
/// (the old egui version showed a second viewport the same way); the HUD
/// page listens to the same "telemetry" events as the main window. The flag
/// flip and the build-failure rollback live in the `_inner` helpers above so
/// they're unit-tested; only the window building itself needs the runtime.
#[tauri::command]
pub async fn toggle_hud(handle: AppHandle) -> Result<AppState, String> {
    let app = handle.state::<SharedApp>().inner().clone();
    if HUD_TOGGLE_IN_FLIGHT.try_begin() {
        // A toggle is already building/closing the window — this one is a
        // no-op; return the current snapshot so the caller stays in sync.
        let guard = crate::commands::lock_app(&app);
        return Ok(snapshot(&guard));
    }
    let _in_flight = HudToggleGuard(&HUD_TOGGLE_IN_FLIGHT);
    let (enabled, hud_cfg) =
        toggle_hud_flag_inner(&app, handle.get_webview_window("hud").is_some())?;
    let scale = hud_cfg.scale.clamp(
        crate::hud_config::HUD_SCALE_MIN,
        crate::hud_config::HUD_SCALE_MAX,
    );

    if enabled {
        if let Some(existing) = handle.get_webview_window("hud") {
            // Re-apply the persisted geometry on re-open, in case the config
            // changed while the window was closed.
            apply_hud_geometry(&existing, &hud_cfg);
            // A failed re-show leaves the overlay hidden while `hud_enabled`
            // says on — log it so the export can explain an "on" toggle with
            // nothing on screen. (`set_focus` stays best-effort: losing the
            // focus race is common and harmless.)
            if let Err(e) = existing.show() {
                crate::error_log::record(
                    crate::error_log::LogLevel::Error,
                    "hud",
                    format!("HUD window re-show failed ({e}) — the overlay stays hidden"),
                );
            }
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
            // 312 tall: the hero grew a headline FPS number plus a frametime
            // bar graph above the stat grid, and the window is fixed-size with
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
                hud_open_failed_inner(&app, &e.to_string())?;
            } else if let Some(win) = handle.get_webview_window("hud") {
                apply_hud_geometry(&win, &hud_cfg);
            }
        }
    } else if let Some(existing) = handle.get_webview_window("hud") {
        // A failed close leaves the overlay on screen while `hud_enabled`
        // says off — the next toggle would rebuild a duplicate. Log it so
        // the export can explain a stuck overlay.
        if let Err(e) = existing.close() {
            crate::error_log::record(
                crate::error_log::LogLevel::Error,
                "hud",
                format!("HUD window close failed ({e}) — the overlay may stay on screen"),
            );
        }
    }

    let guard = crate::commands::lock_app(&app);
    Ok(snapshot(&guard))
}

/// The HUD window's own close button (✕) — tells the backend so the
/// toggle state stays in sync.
pub(crate) fn hud_closed_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        a.hud_enabled = false;
    })
}

#[tauri::command]
pub fn hud_closed(app: State<'_, SharedApp>) -> Result<AppState, String> {
    hud_closed_inner(&app)
}

// ── Game settings ───────────────────────────────────────────────────────

/// The layers read the file when they start and not again. Until then the game
/// runs on the settings it has.
fn notify_settings_saved(app: &mut crate::app::App, runner: LayerId) {
    let open = app.monitor.is_attached();
    app.settings_saved_in_game = open;
    let name = runner.display_name();
    app.notify(
        if open {
            format!(
                "Saved. {name} reads its settings when it starts, so restart the game to use them."
            )
        } else {
            format!("Saved. {name} uses them the next time it starts.")
        },
        MessageKind::Info,
    );
}

pub(crate) fn save_settings_inner(app: &SharedApp) -> Result<AppState, String> {
    // Phase 1 (locked): validate and snapshot the write target. The ini write
    // itself is real file I/O, so it runs OFF the lock (phase 2) — a slow disk
    // must not freeze telemetry and every other command.
    let plan = {
        let mut guard = crate::commands::lock_app(app);
        if guard.settings_borrowed() {
            guard.notify(
                "Not saved: the game is open with a run's own settings, and yours come back when it closes. Save again then.",
                MessageKind::Warn,
            );
            return Ok(snapshot(&guard));
        }
        // What changed in the file since goes along instead of being undone.
        guard.follow_settings_file(true);
        let Some(path) = guard.settings_path.clone() else {
            guard.notify(
                "Can't save game settings — no settings.ini found. Point VIceBench at your layer folder first.",
                MessageKind::Warn,
            );
            return Ok(snapshot(&guard));
        };
        let Some(runner) = guard.config.active_runner() else {
            guard.notify(
                "Can't save game settings — pick a runner in App settings first.",
                MessageKind::Warn,
            );
            return Ok(snapshot(&guard));
        };
        (runner, path, guard.settings_pending.clone())
    };
    // Phase 2 (UNLOCKED): the blocking ini write.
    let (runner, path, pending) = plan;
    let result = settings_ini::save(runner, &path, &pending);
    // Phase 3 (locked): apply the outcome.
    mutate(app, move |a| match result {
        Ok(()) => {
            a.settings_values = pending;
            notify_settings_saved(a, runner);
        }
        Err(e) => a.notify(
            format!("Couldn't save your game settings: {e:#}"),
            MessageKind::Error,
        ),
    })
}

#[tauri::command]
pub fn save_settings(app: State<'_, SharedApp>) -> Result<AppState, String> {
    save_settings_inner(&app)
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
pub(crate) fn set_setting_pending_inner(
    app: &SharedApp,
    key: String,
    token: String,
) -> Result<AppState, String> {
    let mut refused: Option<String> = None;
    let state = mutate(app, |a| {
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

#[tauri::command]
pub fn set_setting_pending(
    app: State<'_, SharedApp>,
    key: String,
    token: String,
) -> Result<AppState, String> {
    set_setting_pending_inner(&app, key, token)
}

/// "Reset to Defaults": drop every staged edit so all settings read Default.
/// Nothing is written to the file until Save is pressed.
pub(crate) fn clear_settings_pending_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        a.settings_pending.clear();
    })
}

#[tauri::command]
pub fn clear_settings_pending(app: State<'_, SharedApp>) -> Result<AppState, String> {
    clear_settings_pending_inner(&app)
}

/// The raw settings.ini text for the active runner — the read half of the raw
/// editor, the hybrid editor's fallback for layers with no registry (see
/// [`crate::runtime_registry`] and [`crate::settings_ini::active_registry`]'s
/// empty arm). Unlike the typed surface, this returns the file's text
/// byte-for-byte, so the frontend can edit it as-is. The guards mirror
/// [`save_settings_inner`]'s, but as an Err: a query with nothing to return,
/// not a mutation to warn about.
pub(crate) fn read_settings_raw_inner(app: &SharedApp) -> Result<String, String> {
    // Phase 1 (locked): snapshot the read target. The file read is real I/O,
    // so it runs OFF the lock (same discipline as `save_settings_inner`).
    let target = {
        let guard = crate::commands::lock_app(app);
        let Some(path) = guard.settings_path.clone() else {
            return Err(
                "No settings.ini found — point VIceBench at the layer folder first.".to_string(),
            );
        };
        if guard.config.active_runner().is_none() {
            return Err("Pick a runner in App settings first.".to_string());
        }
        path
    };
    settings_ini::read_raw(&target).map_err(|e| format!("Couldn't read settings.ini: {e:#}"))
}

#[tauri::command]
pub fn read_settings_raw(app: State<'_, SharedApp>) -> Result<String, String> {
    read_settings_raw_inner(&app)
}

/// Writes the raw editor's text into settings.ini — the write half of the raw
/// editor. Mirrors [`save_settings_inner`]'s shape: guards under the lock, the
/// blocking write off the lock, the outcome applied + notified under the lock
/// again. Unlike the typed save there is no pending map — the text IS the whole
/// file — and the typed values/pending stay untouched (empty for a
/// registry-less layer anyway, since [`crate::settings_ini::load`] skips every
/// key an empty registry doesn't know).
pub(crate) fn write_settings_raw_inner(app: &SharedApp, text: String) -> Result<AppState, String> {
    // Phase 1 (locked): validate and snapshot the write target, same split as
    // `save_settings_inner` — the blocking ini write runs OFF the lock.
    let plan = {
        let mut guard = crate::commands::lock_app(app);
        if guard.settings_borrowed() {
            guard.notify(
                "Not saved: the game is open with a run's own settings, and yours come back when it closes. Save again then.",
                MessageKind::Warn,
            );
            return Ok(snapshot(&guard));
        }
        let Some(path) = guard.settings_path.clone() else {
            guard.notify(
                "Can't save game settings — no settings.ini found. Point VIceBench at your layer folder first.",
                MessageKind::Warn,
            );
            return Ok(snapshot(&guard));
        };
        let Some(runner) = guard.config.active_runner() else {
            guard.notify(
                "Can't save game settings — pick a runner in App settings first.",
                MessageKind::Warn,
            );
            return Ok(snapshot(&guard));
        };
        (runner, path, text)
    };
    // Phase 2 (UNLOCKED): the blocking raw write.
    let (runner, path, text) = plan;
    let result = settings_ini::write_raw(&path, &text);
    // Phase 3 (locked): apply the outcome.
    mutate(app, move |a| match result {
        Ok(()) => {
            notify_settings_saved(a, runner);
        }
        Err(e) => a.notify(
            format!("Couldn't save your game settings: {e:#}"),
            MessageKind::Error,
        ),
    })
}

#[tauri::command]
pub fn write_settings_raw(app: State<'_, SharedApp>, text: String) -> Result<AppState, String> {
    write_settings_raw_inner(&app, text)
}

// ── App settings ────────────────────────────────────────────────────────

pub(crate) fn set_runner_pick_inner(
    app: &SharedApp,
    runner: Option<LayerId>,
) -> Result<AppState, String> {
    // Refusing mid-run returns an Err (not a warn + Ok) so the caller knows
    // the pick didn't apply — the frontend surfaces command-level errors as
    // a toast. The check and the mutation share ONE lock (like
    // `queue_reference_suite`): checking in a separate acquisition would let
    // a concurrent Start slip a benchmark in between.
    let mut refused: Option<String> = None;
    // Phase 1 (locked): apply the pick and the runner-dependent derived state,
    // and snapshot what the settings.ini re-read needs. The ini parse is real
    // file I/O, so it runs OFF the lock (phase 2).
    let ini_read = {
        let mut guard = crate::commands::lock_app(app);
        // Switching the runner re-points the monitor at a new target exe, which
        // detaches it from whatever game is being benchmarked right now and
        // would silently stop collecting frame data mid-run.
        if guard.active_run.is_some() || guard.input.is_playing() {
            refused = Some(
                "A benchmark or replay is running — change the runner once it finishes."
                    .to_string(),
            );
            None
        } else {
            guard.config.runner = runner;
            guard.config.autodetect_picked_root();
            // A runner change moves the target exe, the caption marker and the
            // settings.ini path all at once. Refresh the runner-dependent derived
            // state right away so the Game Settings tab always reflects the layer
            // in effect — otherwise a Save there would write the new runner's keys
            // into the old runner's ini (cross-layer corruption). This mirrors the
            // settings half of `save_app_config`; the persisting / re-probe / history
            // parts stay on "Save App Settings", which is what makes the pick durable.
            guard.config.sync_target_exe_to_runner();
            // The game scan is runner-dependent (VODKA looks for the title exe;
            // the larp layers' hit IS their root), so re-run it after the pick —
            // bounded probing, cache-only (no root written back), so the
            // onboarding "game found" step stays truthful for the new layer.
            guard.refresh_game_scan();
            if let Some(r) = guard.config.active_runner() {
                guard.monitor.set_caption_marker(r.caption_marker());
            }
            let target_exe = guard.config.target_exe.clone();
            guard.monitor.set_exe_name(target_exe);
            guard.settings_path = guard.config.resolve_settings_ini_path();
            match (guard.config.active_runner(), guard.settings_path.as_deref()) {
                (Some(r), Some(path)) => Some((r, path.to_path_buf())),
                _ => None,
            }
        }
    };
    if let Some(msg) = refused {
        return Err(msg);
    }
    // Phase 2 (UNLOCKED): the blocking settings.ini read.
    let loaded = ini_read.map(|(r, path)| settings_ini::load(r, &path));
    // Phase 3 (locked): apply the parsed values (or the failure warning) — but
    // only if this pick is still the latest. Two rapid concurrent picks can have
    // their unlocked ini loads (phase 2) return in either order; a newer pick has
    // already moved `config.runner`, so applying this pick's stale values here
    // would show the wrong layer's settings until the next save. The newer pick's
    // own phase 3 applies its values, so skipping here is always safe.
    mutate(app, move |a| {
        if a.config.runner != runner {
            return;
        }
        match loaded {
            Some(Ok(values)) => {
                a.settings_values = values;
                a.settings_pending = a.settings_values.clone();
            }
            Some(Err(e)) => {
                a.settings_values = Values::new();
                a.settings_pending = a.settings_values.clone();
                a.notify(
                    format!("Couldn't read the layer's settings.ini: {e:#}"),
                    MessageKind::Warn,
                );
            }
            None => {
                a.settings_values = Values::new();
                a.settings_pending = a.settings_values.clone();
            }
        }
    })
}

#[tauri::command]
pub fn set_runner_pick(
    app: State<'_, SharedApp>,
    runner: Option<LayerId>,
) -> Result<AppState, String> {
    set_runner_pick_inner(&app, runner)
}

/// Replicates the old `apply_and_save` sequence exactly: re-resolve
/// everything from the layer in effect, persist, and re-probe.
#[tauri::command]
pub fn save_app_config(
    handle: AppHandle,
    app: State<'_, SharedApp>,
    config: AppConfig,
) -> Result<AppState, String> {
    // `hardware::probe` enumerates every process and the DXGI adapters, which
    // blocks (H1-class), so it runs OFF the lock — and only AFTER the busy gate
    // below, so a save refused mid-run doesn't pay for the probe. `vram_adapter_index`
    // isn't touched by `sanitize`/`sync_target_exe_to_runner`, so probing the
    // incoming config's index is equivalent to probing the saved one.
    let vram_adapter_index = config.vram_adapter_index;
    // Refusing mid-run returns an Err (not a warn + Ok): the frontend's
    // `.then` would otherwise mark an unsaved draft as saved and drop the
    // edits. The check and the mutation share ONE lock (like
    // `queue_reference_suite`).
    let mut refused: Option<String> = None;
    // Phase 1 (locked): apply the config and the in-memory derived state, and
    // snapshot everything the blocking work needs. The config persist, history
    // refresh, scene refresh, and settings.ini re-read are all real file I/O,
    // so they run OFF the lock (phase 2).
    let mut hotkey_warnings: Vec<String> = Vec::new();
    let io = {
        let mut guard = crate::commands::lock_app(&app);
        // Saving re-points the monitor at the (possibly new) target exe, which
        // detaches it from whatever game is being benchmarked right now and
        // would silently stop collecting frame data mid-run.
        if guard.active_run.is_some() || guard.input.is_playing() {
            refused = Some(
                "A benchmark or replay is running — save app settings once it finishes."
                    .to_string(),
            );
            None
        } else {
            guard.config = config;
            // The frontend supplies the whole config; clamp durations before they
            // can reach `Duration::from_secs_f64` (see `AppConfig::sanitize`).
            guard.config.sanitize();
            guard.config.sync_target_exe_to_runner();
            // The save may have changed the layer in effect or its roots, so
            // re-run the bounded game scan (cache-only — a root the person
            // cleared stays cleared) to keep the onboarding "game found" step
            // truthful.
            guard.refresh_game_scan();
            if let Some(runner) = guard.config.active_runner() {
                guard.monitor.set_caption_marker(runner.caption_marker());
            }
            if let Some(msg) = guard
                .input
                .set_hotkey(guard.config.recording_hotkey.as_deref())
            {
                hotkey_warnings.push(msg);
            }
            if let Some(msg) = guard
                .input
                .set_hud_hotkey(guard.config.hud_hotkey.as_deref())
            {
                hotkey_warnings.push(msg);
            }
            if let Some(msg) = guard
                .input
                .set_game_menu_hotkey(guard.config.game_menu_hotkey.as_deref())
            {
                hotkey_warnings.push(msg);
            }
            if let Some(msg) = guard
                .input
                .set_cam_waypoint_hotkey(guard.config.cam_waypoint_hotkey.as_deref())
            {
                hotkey_warnings.push(msg);
            }
            if let Some(msg) = guard
                .input
                .set_undo_cam_waypoint_hotkey(guard.config.undo_cam_waypoint_hotkey.as_deref())
            {
                hotkey_warnings.push(msg);
            }
            if let Some(msg) = guard.input.set_cam_waypoint_leg_increase_hotkey(
                guard.config.cam_waypoint_leg_increase_hotkey.as_deref(),
            ) {
                hotkey_warnings.push(msg);
            }
            if let Some(msg) = guard.input.set_cam_waypoint_leg_decrease_hotkey(
                guard.config.cam_waypoint_leg_decrease_hotkey.as_deref(),
            ) {
                hotkey_warnings.push(msg);
            }
            if let Some(msg) = guard.input.set_freecam_overlay_detail_hotkey(
                guard.config.freecam_overlay_detail_hotkey.as_deref(),
            ) {
                hotkey_warnings.push(msg);
            }
            guard.input.set_mid_idle_trim_ms(
                (guard.config.mid_recording_idle_trim_s.max(0.0) * 1000.0) as u64,
            );
            let target_exe = guard.config.target_exe.clone();
            guard.monitor.set_exe_name(target_exe);
            let vram_adapter_index = guard.config.vram_adapter_index;
            guard.monitor.set_vram_adapter(vram_adapter_index);
            let presentmon_exe = guard.config.presentmon_exe.clone();
            let presentmon_template = guard.config.presentmon_template.clone();
            guard
                .monitor
                .set_presentmon(presentmon_exe, presentmon_template);
            guard.run_store = crate::run_record::RunStore::new(guard.config.output_dir_abs());
            guard.settings_path = guard.config.resolve_settings_ini_path();
            let ini_read = match (guard.config.active_runner(), guard.settings_path.as_deref()) {
                (Some(runner), Some(path)) => Some((runner, path.to_path_buf())),
                _ => None,
            };
            Some((guard.config.clone(), guard.run_store.clone(), ini_read))
        }
    };
    if let Some(msg) = refused {
        return Err(msg);
    }
    // Probe hardware now that the save will proceed — still off the lock.
    let hardware = crate::hardware::probe(vram_adapter_index);
    // The save may have switched the VRAM adapter, same driver-staleness risk
    // the dedicated hardware refresh has — re-probe the label too, unlocked
    // (WMI is a blocking query). Applied below only if the user hasn't typed
    // their own label (see `driver_label_is_manual`'s doc).
    let driver_label = crate::wmi::driver_version_label(&hardware.gpu_name);
    let (config, run_store, ini_read) = io.expect("not refused, so the io plan exists");
    // Phase 2 (UNLOCKED): the blocking persist + catalog refresh + ini read.
    let save_result = config.save();
    let history = run_store.list();
    let scenes = crate::input_macro::Macro::list(&config.scenes_dir_abs());
    let loaded = ini_read.map(|(r, path)| settings_ini::load(r, &path));
    // Phase 3 (locked): apply the outcomes and report once. One message slot
    // per snapshot: collect everything that went wrong and report it once, so
    // a warning isn't silently overwritten by the "saved" confirmation.
    let state = mutate(&app, move |a| {
        let mut warnings = hotkey_warnings;
        if let Err(e) = save_result {
            warnings.push(e);
        }
        a.history = Arc::new(history);
        a.scenes = scenes;
        match loaded {
            // Still the same file: edits to it that aren't saved yet stay.
            Some(Ok(_))
                if a.settings_seen.as_ref().map(|(path, _)| path) == a.settings_path.as_ref() =>
            {
                a.follow_settings_file(true);
            }
            Some(Ok(values)) => {
                a.settings_values = values;
                a.settings_pending = a.settings_values.clone();
            }
            Some(Err(e)) => {
                a.settings_values = Values::new();
                a.settings_pending = a.settings_values.clone();
                warnings.push(format!("Couldn't read the layer's settings.ini: {e:#}"));
            }
            None => {
                a.settings_values = Values::new();
                a.settings_pending = a.settings_values.clone();
            }
        }
        a.hardware = hardware;
        if !a.driver_label_is_manual {
            a.driver_label = driver_label;
        }
        if warnings.is_empty() {
            a.notify("App settings saved.", MessageKind::Info);
        } else {
            a.notify(
                format!("App settings saved, but: {}", warnings.join(" ")),
                MessageKind::Warn,
            );
        }
    })?;

    // Live-apply the HUD overlay's appearance: geometry (size + corner) is
    // set directly on the window; tiles/opacity travel to the HUD page via
    // the "hud-config" event. Only while the overlay is open — a closed one
    // reads the persisted config when it next opens.
    if let Some(win) = handle.get_webview_window("hud") {
        apply_hud_geometry(&win, &state.config.hud);
        // The HUD page only picks up tiles/opacity through this event; a
        // failed emit leaves it showing the old config until it reopens.
        if let Err(e) = handle.emit("hud-config", &state.config.hud) {
            crate::error_log::record(
                crate::error_log::LogLevel::Warn,
                "hud",
                format!("hud-config emit failed ({e}) — the overlay keeps its old tiles/opacity"),
            );
        }
    }

    Ok(state)
}

// ── Companion plugins ────────────────────────────────────────────────────

/// Local-only status for the App-settings "Companion plugins" card: where
/// the game folder was found, and whether each plugin's `.asi` is in place.
/// No network, so it's safe to call on every tab mount.
pub(crate) fn plugin_status_inner(
    app: &SharedApp,
) -> Result<crate::plugin_install::CompanionPluginStatus, String> {
    // Resolve the paths + presence under one short lock (cheap checks only),
    // then read + hash each `.asi` OFF the lock — a settings mount must not
    // freeze telemetry (M5).
    let pending = extract(app, crate::plugin_install::status_paths)?;
    Ok(crate::plugin_install::verify_status(pending))
}

#[tauri::command]
pub fn plugin_status(
    app: State<'_, SharedApp>,
) -> Result<crate::plugin_install::CompanionPluginStatus, String> {
    plugin_status_inner(&app)
}

/// Contract-drift diagnostic for the App-settings card: probes the
/// layer-in-effect's install folder against the pinned contract constants
/// (see [`crate::contract_check`]). Local-only, read-only, no network —
/// safe to call on every tab mount.
#[tauri::command]
pub fn check_contracts(
    app: State<'_, SharedApp>,
) -> Result<crate::contract_check::ContractCheckReport, String> {
    // The config comes out under one short lock; the filesystem probing is
    // real I/O (bounded, but still), so it runs OFF the lock.
    let config = extract(&app, |a| a.config.clone())?;
    Ok(crate::contract_check::check(&config))
}

/// The error shown when the game folder can't be located. Names the layer in
/// effect and says what VIceBench looked for (a running game process, plus — for
/// a layer whose settings come from a `launcher-config.json` — that config), so
/// the message is actionable instead of a placeholder that never names the
/// layer. Keyed on the descriptor's settings layout rather than layer identity,
/// so a new layer reuses whichever message its install shape calls for.
fn game_dir_missing_message(layer: Option<LayerId>) -> String {
    match layer {
        Some(runner) => {
            let name = runner.display_name();
            if runner.descriptor().settings_layout
                == crate::runner::SettingsLayout::LauncherConfigJson
            {
                format!(
                    "Couldn't find the game folder — VIceBench looks for a running {name} game or {name}'s launcher-config.json. Launch the game through {name} first, or set the plugin dirs by hand in Paths."
                )
            } else {
                format!(
                    "Couldn't find the game folder — VIceBench looks for a running {name} game. Launch the game through {name} first, or set the plugin dirs by hand in Paths."
                )
            }
        }
        None => "Couldn't find the game folder — pick a layer and launch the game through it first, or set the plugin dirs by hand in Paths.".to_string(),
    }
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

    // Phase 1 (locked): busy gate + native-mods-folder detection, under one
    // short lock hold. The download + file write is real I/O, so it runs OFF
    // the lock (phase 2) — a slow disk or network must not freeze telemetry
    // and every other command (same discipline as `save_settings_inner`).
    let (mods_dir, busy, layer) = {
        let guard = crate::commands::lock_app(&app);
        (
            crate::plugin_install::native_mods_dir(&guard).map(|(dir, _)| dir),
            guard.active_run.is_some() || guard.input.is_playing(),
            guard.config.active_runner(),
        )
    };
    if busy {
        return Err(
            "A benchmark or replay is running — install companion plugins once it finishes."
                .to_string(),
        );
    }
    let Some(mods_dir) = mods_dir else {
        return Err(game_dir_missing_message(layer));
    };
    // Mark the install in-flight so a benchmark start (or a second install) is
    // refused for the WHOLE install window, not just at check time. Every exit
    // path below clears it, so it can never be left stuck.
    {
        let mut guard = crate::commands::lock_app(&app);
        guard.plugin_install_in_flight = true;
    }

    // Phase 2 (UNLOCKED): network + file I/O — the UI keeps responding.
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        crate::plugin_install::install(plugin, &mods_dir)
    })
    .await;

    // Phase 3 (locked): clear in-flight and, on success, apply the config
    // fill-in and snapshot the filled-in config to persist OFF the lock.
    let outcome = match outcome {
        // The install task itself never started (runtime shutdown).
        Err(_) => {
            crate::commands::lock_app(&app).plugin_install_in_flight = false;
            return Err("the install task failed to start".to_string());
        }
        // The install ran but reported a failure — leave the config untouched.
        Ok(Err(e)) => {
            crate::commands::lock_app(&app).plugin_install_in_flight = false;
            return Err(e);
        }
        Ok(Ok(outcome)) => outcome,
    };
    let config_to_save = {
        let mut guard = crate::commands::lock_app(&app);
        guard.plugin_install_in_flight = false;
        if let Some(dir) = outcome.vicehook_plugin_dir {
            guard.config.vicehook_plugin_dir = Some(dir);
        }
        if let Some(dir) = outcome.kerosene_addon_dir {
            guard.config.kerosene_addon_dir = Some(dir);
        }
        // Keep the scout sampler's plugin dir in sync with the config just set,
        // so a recording started after this install samples waypoints.
        let scout_dir = guard.config.vicehook_plugin_dir.clone();
        guard.input.set_scout_plugin_dir(scout_dir);
        guard.config.clone()
    };

    // Phase 4 (UNLOCKED): the blocking config write — off the lock like the
    // ini/config saves in this file, so a slow disk can't freeze the app.
    let save_result = config_to_save.save();

    // Phase 5 (locked): notify the outcome and hand the frontend a fresh state
    // (its draft re-syncs from the new config). notify is a single slot, so a
    // failed config-save is joined into the outcome message instead of notified
    // separately — the second notify would erase the first — and the worst kind
    // wins (the capture_scene_state_inner pattern).
    mutate(&app, |a| match save_result {
        Ok(()) => a.notify(outcome.message, MessageKind::Info),
        Err(e) => a.notify(format!("{} {e}", outcome.message), MessageKind::Error),
    })
}

/// Downloads + installs BOTH companion plugins in one click — the fast path
/// next to the two per-row "Download & Install" buttons (which stay). Same
/// five-phase lock discipline as [`install_companion_plugin`]: the busy gate
/// and game-dir detection run under one short lock hold, the network + file
/// work runs OFF the lock (`spawn_blocking`), the in-flight flag gates
/// benchmark starts for the whole window, and the config fill-ins persist off
/// the lock.
///
/// Partial-failure semantics: the two installs run sequentially and one
/// failing must NOT block the other — each is attempted independently, and a
/// final summary notify reports what landed and what didn't. The busy /
/// no-game-dir gates refuse with the same `Err` text as the single install
/// (nothing was attempted); install failures themselves are reported through
/// the summary notify, not `Err`, so a half-success still refreshes the state.
#[tauri::command]
pub async fn install_all_companion_plugins(app: State<'_, SharedApp>) -> Result<AppState, String> {
    // Phase 1 (locked): busy gate + native-mods-folder detection, under one
    // short lock hold — identical to the single install. Both plugins share
    // the mods folder, so it's detected once.
    let (mods_dir, busy, layer) = {
        let guard = crate::commands::lock_app(&app);
        (
            crate::plugin_install::native_mods_dir(&guard).map(|(dir, _)| dir),
            guard.active_run.is_some() || guard.input.is_playing(),
            guard.config.active_runner(),
        )
    };
    if busy {
        return Err(
            "A benchmark or replay is running — install companion plugins once it finishes."
                .to_string(),
        );
    }
    let Some(mods_dir) = mods_dir else {
        return Err(game_dir_missing_message(layer));
    };
    // Mark the install in-flight so a benchmark start (or a second install) is
    // refused for the WHOLE window, not just at check time. Every exit path
    // below clears it, so it can never be left stuck.
    {
        let mut guard = crate::commands::lock_app(&app);
        guard.plugin_install_in_flight = true;
    }

    // Phase 2 (UNLOCKED): both installs, sequentially, off the lock. One
    // failing doesn't stop the other — each result is collected independently.
    let results = tauri::async_runtime::spawn_blocking(move || {
        let natives = crate::plugin_install::install(
            crate::plugin_install::CompanionPlugin::Natives,
            &mods_dir,
        );
        let control = crate::plugin_install::install(
            crate::plugin_install::CompanionPlugin::Control,
            &mods_dir,
        );
        (natives, control)
    })
    .await;

    // Phase 3 (locked): clear in-flight and, on success, apply each plugin's
    // config fill-in and snapshot the filled-in config to persist OFF the lock.
    let (natives, control) = match results {
        // The install task itself never started (runtime shutdown).
        Err(_) => {
            crate::commands::lock_app(&app).plugin_install_in_flight = false;
            return Err("the install task failed to start".to_string());
        }
        Ok(pair) => pair,
    };
    let config_to_save = {
        let mut guard = crate::commands::lock_app(&app);
        guard.plugin_install_in_flight = false;
        if let Ok(outcome) = &natives
            && let Some(dir) = outcome.vicehook_plugin_dir.clone()
        {
            guard.config.vicehook_plugin_dir = Some(dir);
        }
        if let Ok(outcome) = &control
            && let Some(dir) = outcome.kerosene_addon_dir.clone()
        {
            guard.config.kerosene_addon_dir = Some(dir);
        }
        // Keep the scout sampler's plugin dir in sync with the config just set.
        let scout_dir = guard.config.vicehook_plugin_dir.clone();
        guard.input.set_scout_plugin_dir(scout_dir);
        guard.config.clone()
    };

    // Phase 4 (UNLOCKED): the blocking config write — off the lock like the
    // single install, so a slow disk can't freeze the app.
    let save_result = config_to_save.save();

    // Phase 5 (locked): one summary notify for the whole bundle (notify is a
    // single slot, so the two per-plugin messages are joined), plus the
    // config-save error if there was one, and a fresh state snapshot.
    mutate(&app, |a| {
        let mut parts: Vec<String> = Vec::new();
        let mut failures = 0usize;
        match &natives {
            Ok(outcome) => parts.push(outcome.message.clone()),
            Err(e) => {
                failures += 1;
                parts.push(format!("ViceBenchNatives: {e}"));
            }
        }
        match &control {
            Ok(outcome) => parts.push(outcome.message.clone()),
            Err(e) => {
                failures += 1;
                parts.push(format!("ViceBenchControl: {e}"));
            }
        }
        // Both landed → Info; one failed → Warn (the other still worked);
        // both failed → Error.
        let mut kind = match failures {
            0 => MessageKind::Info,
            1 => MessageKind::Warn,
            _ => MessageKind::Error,
        };
        // The config-save error rides in the same summary — a separate notify
        // would erase it (single slot) — and escalates the kind: the installs
        // landed, but the config didn't persist.
        if let Err(e) = save_result {
            parts.push(format!("The config didn't save: {e}"));
            kind = MessageKind::Error;
        }
        a.notify(parts.join(" "), kind);
    })
}

// ── Kerosene (the mod menu vehicle spawning rides on) ────────────────────

/// Local-only status for the App-settings "Kerosene" card: where Kerosene
/// would install (the layer's native mods folder), and whether its files are
/// in place. No network, so it's safe to call on every tab mount.
pub(crate) fn kerosene_status_inner(
    app: &SharedApp,
) -> Result<crate::kerosene_install::KeroseneStatus, String> {
    extract(app, crate::kerosene_install::status)
}

#[tauri::command]
pub fn kerosene_status(
    app: State<'_, SharedApp>,
) -> Result<crate::kerosene_install::KeroseneStatus, String> {
    kerosene_status_inner(&app)
}

/// Downloads + installs Kerosene — the mod menu vehicle spawning rides on —
/// into the layer's native mods folder (beside `vodka.exe` for VODKA), with
/// the proxy DLL beside the executable. The download is pinned by SHA-256
/// (see [`crate::kerosene_install`]); the pin is checked before anything is
/// written, so a corrupted transfer never touches the disk.
///
/// Same lock discipline as [`install_companion_plugin`]: the busy gate and
/// mods-folder detection run under one short lock hold, the network + file
/// work runs OFF the lock (`spawn_blocking`), and the in-flight flag gates
/// benchmark starts for the whole window. No config fill-in — Kerosene
/// installs into the native mods folder directly; the VIceBench plugin dirs
/// that point at the same folder are filled by their own installs.
#[tauri::command]
pub async fn install_kerosene(app: State<'_, SharedApp>) -> Result<AppState, String> {
    // Phase 1 (locked): busy gate + native-mods-folder detection, under one
    // short lock hold — identical to the companion-plugin install.
    let (mods_dir, busy, layer) = {
        let guard = crate::commands::lock_app(&app);
        (
            crate::plugin_install::native_mods_dir(&guard).map(|(dir, _)| dir),
            guard.active_run.is_some() || guard.input.is_playing(),
            guard.config.active_runner(),
        )
    };
    if busy {
        return Err(
            "A benchmark or replay is running — install Kerosene once it finishes.".to_string(),
        );
    }
    let Some(mods_dir) = mods_dir else {
        return Err(game_dir_missing_message(layer));
    };
    // Mark the install in-flight so a benchmark start (or a second install) is
    // refused for the WHOLE install window, not just at check time. Every exit
    // path below clears it, so it can never be left stuck.
    {
        let mut guard = crate::commands::lock_app(&app);
        guard.plugin_install_in_flight = true;
    }

    // Phase 2 (UNLOCKED): network + file I/O — the UI keeps responding.
    let outcome =
        tauri::async_runtime::spawn_blocking(move || crate::kerosene_install::install(&mods_dir))
            .await;

    // Phase 3 (locked): clear in-flight. No config fill-in (see the doc), so
    // there's nothing to snapshot or persist — the notify + fresh state below
    // is the only remaining work.
    let outcome = match outcome {
        // The install task itself never started (runtime shutdown).
        Err(_) => {
            crate::commands::lock_app(&app).plugin_install_in_flight = false;
            return Err("the install task failed to start".to_string());
        }
        // The install ran but reported a failure — nothing was written.
        Ok(Err(e)) => {
            crate::commands::lock_app(&app).plugin_install_in_flight = false;
            return Err(e);
        }
        Ok(Ok(outcome)) => outcome,
    };

    // Phase 4 (locked): notify the outcome and hand the frontend a fresh state.
    mutate(&app, |a| {
        a.plugin_install_in_flight = false;
        a.notify(outcome.message, MessageKind::Info);
    })
}

// ── PresentMon ────────────────────────────────────────────────────────────

/// Local-only status for the App-settings "PresentMon" row: whether a usable
/// PresentMon executable is already in place (configured, found on PATH /
/// Program Files, or previously installed by [`install_presentmon`]), and
/// where. No network, so it's safe to call on every tab mount.
pub(crate) fn presentmon_status_inner(
    app: &SharedApp,
) -> Result<crate::presentmon_install::PresentMonStatus, String> {
    extract(app, |a| {
        crate::presentmon_install::status(a.config.presentmon_exe.as_deref())
    })
}

#[tauri::command]
pub fn presentmon_status(
    app: State<'_, SharedApp>,
) -> Result<crate::presentmon_install::PresentMonStatus, String> {
    presentmon_status_inner(&app)
}

/// Downloads + installs PresentMon itself — the pinned, signed-by-pin
/// (SHA-256) console application — into a `presentmon` folder beside the
/// VIceBench executable, and fills in `presentmon_exe` so it's used without
/// any manual path editing.
///
/// Same lock discipline as [`install_kerosene`]: the busy gate runs under one
/// short lock hold, the download + file write runs OFF the lock
/// (`spawn_blocking`), and the in-flight flag gates benchmark starts for the
/// whole install window. Unlike the companion plugins and Kerosene, this
/// install has no game folder to find — PresentMon lives beside VIceBench
/// itself, not inside the game's mods folder.
#[tauri::command]
pub async fn install_presentmon(app: State<'_, SharedApp>) -> Result<AppState, String> {
    // Phase 1 (locked): busy gate only — there's no game folder to detect.
    let busy = {
        let guard = crate::commands::lock_app(&app);
        guard.active_run.is_some() || guard.input.is_playing()
    };
    if busy {
        return Err(
            "A benchmark or replay is running — install PresentMon once it finishes.".to_string(),
        );
    }
    // Mark the install in-flight so a benchmark start (or a second install) is
    // refused for the WHOLE install window, not just at check time. Every exit
    // path below clears it, so it can never be left stuck.
    {
        let mut guard = crate::commands::lock_app(&app);
        guard.plugin_install_in_flight = true;
    }

    // Phase 2 (UNLOCKED): network + file I/O — the UI keeps responding.
    let outcome = tauri::async_runtime::spawn_blocking(crate::presentmon_install::install).await;

    // Phase 3 (locked): clear in-flight and, on success, fill in the config
    // field and apply it to the live monitor, then snapshot the config to
    // persist OFF the lock.
    let outcome = match outcome {
        // The install task itself never started (runtime shutdown).
        Err(_) => {
            crate::commands::lock_app(&app).plugin_install_in_flight = false;
            return Err("the install task failed to start".to_string());
        }
        // The install ran but reported a failure — leave the config untouched.
        Ok(Err(e)) => {
            crate::commands::lock_app(&app).plugin_install_in_flight = false;
            return Err(e);
        }
        Ok(Ok(outcome)) => outcome,
    };
    let config_to_save = {
        let mut guard = crate::commands::lock_app(&app);
        guard.plugin_install_in_flight = false;
        guard.config.presentmon_exe = Some(outcome.exe_path.clone());
        // Live-apply immediately, same as save_settings_inner — a run started
        // right after this install should see it without a separate save.
        let template = guard.config.presentmon_template.clone();
        guard
            .monitor
            .set_presentmon(Some(outcome.exe_path), template);
        guard.config.clone()
    };

    // Phase 4 (UNLOCKED): the blocking config write — off the lock like the
    // other installs, so a slow disk can't freeze the app.
    let save_result = config_to_save.save();

    // Phase 5 (locked): notify the outcome and hand the frontend a fresh state
    // (its draft re-syncs from the new config).
    mutate(&app, |a| match save_result {
        Ok(()) => a.notify(outcome.message, MessageKind::Info),
        Err(e) => a.notify(format!("{} {e}", outcome.message), MessageKind::Error),
    })
}

// ── Runtime registry updates ─────────────────────────────────────────────

/// Checks whether the active runner's upstream registry has drifted from the
/// vendored one: fetch + strict parse + diff, cache the result for review,
/// and report it. Nothing about what the app writes changes here — applying
/// is a separate, explicit step ([`apply_registry_update`]). A fetch or parse
/// failure is an `Err` and the vendored registry stays in effect. The network
/// runs off the lock (`spawn_blocking`), same discipline as the plugin
/// install, so telemetry keeps streaming while it's in flight.
#[tauri::command]
pub async fn check_registry_update(
    app: State<'_, SharedApp>,
) -> Result<crate::commands::RegistryUpdateCheck, String> {
    let runner = {
        let guard = crate::commands::lock_app(&app);
        guard.config.active_runner().ok_or_else(|| {
            "Pick a runner in App settings before checking its registry.".to_string()
        })?
    };

    // Phase 2 (UNLOCKED): network + parse + diff — the UI keeps responding.
    let outcome = tauri::async_runtime::spawn_blocking(
        move ||
            -> anyhow::Result<(
                String,
                crate::registry_update::ParsedRegistry,
                crate::registry_update::RegistryDiff,
            )> {
                let (source_url, text) = crate::registry_update::fetch_upstream(runner)?;
                let upstream = crate::registry_update::parse_settings(&text)?;
                let vendored = crate::registry_update::baseline_registry(runner)?;
                let diff = crate::registry_update::diff_registries(&vendored, &upstream);
                Ok((source_url, upstream, diff))
            },
    )
    .await;

    let (source_url, upstream, diff) = match outcome {
        // The check task itself never started (runtime shutdown).
        Err(_) => return Err("the registry check task failed to start".to_string()),
        // Fetch or parse failed — the vendored registry stays in effect.
        Ok(Err(e)) => return Err(format!("Couldn't check the registry: {e:#}")),
        Ok(Ok(v)) => v,
    };

    // Phase 3: cache the checked result for review; apply is a separate step.
    let fetched_at = chrono::Local::now().to_rfc3339();
    let setting_count = upstream.settings.len();
    crate::registry_update::cache_pending_check(
        runner,
        crate::registry_update::PendingCheck {
            source_url: source_url.clone(),
            fetched_at: fetched_at.clone(),
            registry: upstream,
        },
    );

    Ok(crate::commands::RegistryUpdateCheck {
        source_url,
        fetched_at,
        setting_count,
        diff: crate::commands::registry_diff_row(&diff),
    })
}

/// Applies the checked upstream registry for the active runner: persists it
/// next to the exe (with its provenance) and swaps the in-memory override
/// store, so the editor's registry — and every key/value validation that goes
/// through it — now follows upstream. Requires a prior [`check_registry_update`]
/// for the same runner: apply never re-fetches, so what you reviewed is
/// exactly what gets applied. Refused mid-run, like the other runner/config
/// changes. Returns a fresh snapshot — the editor re-renders from the new
/// registry.
#[tauri::command]
pub async fn apply_registry_update(app: State<'_, SharedApp>) -> Result<AppState, String> {
    // Phase 1 (locked): runner + busy gate + the cached check, under one lock.
    let (runner, busy) = {
        let guard = crate::commands::lock_app(&app);
        (
            guard.config.active_runner(),
            guard.active_run.is_some() || guard.input.is_playing(),
        )
    };
    let Some(runner) = runner else {
        return Err("Pick a runner in App settings before applying its registry.".to_string());
    };
    if busy {
        return Err(
            "A benchmark or replay is running — apply the registry update once it finishes."
                .to_string(),
        );
    }
    let Some(check) = crate::registry_update::take_pending_check(runner) else {
        return Err(
            "Run \"Check for updates\" first — nothing has been reviewed for this runner yet."
                .to_string(),
        );
    };

    // Phase 2 (UNLOCKED): build the override + the blocking disk write.
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        crate::registry_update::persist_override(runner, check)
    })
    .await;

    // Phase 3: hand the frontend a fresh state. `persist_override` already
    // swapped the in-memory store and dropped the ini cache under one lock
    // (the lost-update fix), so there is no separate `set_overrides` here.
    match outcome {
        Err(_) => Err("the registry apply task failed to start".to_string()),
        Ok(Err(e)) => Err(format!("Couldn't apply the registry update: {e:#}")),
        Ok(Ok(_)) => mutate(&app, |a| {
            a.notify(
                format!(
                    "Applied {}'s updated registry — the editor now follows upstream.",
                    runner.display_name()
                ),
                MessageKind::Info,
            );
        }),
    }
}

/// Discards the active runner's reviewed-but-unapplied registry check:
/// clears the backend's cached pending check so a visible Discard click
/// actually clears `registry_update_status`'s `check_pending` instead of
/// leaving it reporting `true` for a diff the user already dismissed (the
/// frontend only cleared its own local review-panel state before this
/// command existed). A no-op — not an error — when no runner is picked or
/// nothing was pending: unlike apply, discard is idempotent from the user's
/// perspective. Returns a fresh snapshot like the other settings commands.
pub(crate) fn discard_registry_update_inner(app: &SharedApp) -> Result<AppState, String> {
    mutate(app, |a| {
        if let Some(runner) = a.config.active_runner() {
            crate::registry_update::take_pending_check(runner);
        }
    })
}

#[tauri::command]
pub fn discard_registry_update(app: State<'_, SharedApp>) -> Result<AppState, String> {
    discard_registry_update_inner(&app)
}

/// Local-only status for the Game settings "runtime registry" card: whether a
/// runtime override is active for the runner, its provenance, and whether a
/// check is waiting to be reviewed. No network, so it's safe to call on every
/// tab mount.
pub(crate) fn registry_update_status_inner(
    app: &SharedApp,
) -> Result<crate::commands::RegistryUpdateStatus, String> {
    extract(app, |a| {
        let runner = a.config.active_runner();
        let ovr = runner.and_then(crate::registry_update::override_for);
        crate::commands::RegistryUpdateStatus {
            active: ovr.is_some(),
            source_url: ovr.as_ref().map(|o| o.source_url.clone()),
            fetched_at: ovr.as_ref().map(|o| o.fetched_at.clone()),
            check_pending: runner.is_some_and(crate::registry_update::has_pending_check),
        }
    })
}

#[tauri::command]
pub fn registry_update_status(
    app: State<'_, SharedApp>,
) -> Result<crate::commands::RegistryUpdateStatus, String> {
    registry_update_status_inner(&app)
}

/// What every registered layer's latest background freshness pass found
/// (see [`crate::layer_freshness`]): one row per layer in [`LayerId::all`]
/// order — the three built-ins first, then any runtime-registered layers.
/// Local-only (reads the background thread's stored results, no network), so
/// it's safe to call on every tab mount; the Game settings card renders a
/// badge off it. A layer the background pass hasn't covered yet reports
/// "never_checked". Applying still goes through the review-then-apply flow —
/// this only reports what the background pass saw.
#[tauri::command]
pub fn layer_freshness() -> Result<Vec<crate::commands::LayerFreshnessRow>, String> {
    Ok(crate::runner::LayerId::all()
        .into_iter()
        .map(|runner| {
            let freshness = crate::layer_freshness::get(runner);
            crate::commands::LayerFreshnessRow {
                runner: runner.descriptor().id.to_string(),
                display_name: runner.display_name().to_string(),
                status: freshness
                    .as_ref()
                    .map_or(crate::layer_freshness::STATUS_NEVER_CHECKED, |f| f.status),
                checked_at: freshness.as_ref().map(|f| f.checked_at.clone()),
                source_url: freshness.as_ref().and_then(|f| f.source_url.clone()),
                setting_count: freshness.as_ref().and_then(|f| f.setting_count),
                change_count: freshness.as_ref().map_or(0, |f| f.change_count),
                error: freshness.as_ref().and_then(|f| f.error.clone()),
            }
        })
        .collect())
}
