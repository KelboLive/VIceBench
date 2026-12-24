//! Records a real keyboard/mouse input sequence once (you drive to the
//! area you want, do the lap, stop) and replays it deterministically for
//! every later benchmark run, so repeated runs compare like for like.
//!
//! This only ever simulates ordinary user input (the same OS-level
//! `SendInput` calls any keyboard/mouse macro or accessibility tool
//! uses) — it does not read or write the title's memory, and it has no
//! idea what the title does with the input. Recording uses a global,
//! low-level input hook (the same mechanism AutoHotkey-style tools use)
//! so it only sees events, never window content.

use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow};
use rdev::{Event, EventType};

mod codec;
mod compiler;
mod drive;
mod freecam;
mod freecam_pattern;
mod playback;
mod sampler;
mod scene;
mod timeline;

pub(crate) use compiler::{CompileOptions, compile};
pub(crate) use drive::drive_loop;
pub use drive::{DriveOptions, DriveStatus};
pub(crate) use freecam::fly_loop;
pub use freecam::{FlyOptions, FlyStatus};
pub use freecam_pattern::{
    DEFAULT_ORBIT_HEIGHT, DEFAULT_ORBIT_POINT_COUNT, DEFAULT_ORBIT_RADIUS, generate_orbit,
};
pub(crate) use sampler::PositionSampler;
pub(crate) use scene::sanitize_filename;
pub use scene::{
    CamWaypoint, CreatorSettings, Macro, MacroEventKind, SceneState, TimedEvent, Waypoint,
};

use codec::{key_from_name, key_name, to_kind};
use playback::player_loop;
use timeline::{trim_leading_idle, trim_mid_idle};

/// Shared recorder state: the listener callback records into `events` and the
/// hotkey toggles start/stop through the same lock the command paths use, so
/// a hotkey press and a button click can't both pass the "not recording yet"
/// check and reset each other's capture.
#[derive(Default)]
struct RecorderState {
    active: bool,
    started: Option<Instant>,
    events: Vec<TimedEvent>,
}

/// Stops a running recording and leaves it for the telemetry thread to pick up
/// (see [`Engine::take_hotkey_stop`]). `false` when nothing was recording.
fn stop_if_recording(
    recorder: &Mutex<RecorderState>,
    blocked: &AtomicBool,
    hotkey_stopped: &Mutex<Option<Macro>>,
    mid_idle_trim_ms: &AtomicU64,
    sampler: &PositionSampler,
) -> bool {
    let mut state = recorder.lock().unwrap_or_else(|e| e.into_inner());
    if !state.active {
        return false;
    }
    state.active = false;
    state.started = None;
    blocked.store(true, Ordering::Release);
    let events = trim_leading_idle(std::mem::take(&mut state.events));
    let events = trim_mid_idle(events, mid_idle_trim_ms.load(Ordering::Relaxed));
    let duration_ms = events.last().map(|e| e.t_ms).unwrap_or(0);
    // Scout waypoints sampled while this recording ran (empty when the plugin
    // isn't loaded — sampling is best-effort metadata).
    let waypoints = sampler.stop();
    *hotkey_stopped.lock().unwrap_or_else(|e| e.into_inner()) = Some(Macro {
        name: String::new(),
        created_at: chrono::Local::now().to_rfc3339(),
        duration_ms,
        events,
        waypoints,
        ..Macro::default()
    });
    true
}

/// Toggles recording from the global hotkey listener. Must do the active
/// check and the start/stop transition under the recorder lock: a manual
/// Start/Stop can land at the same instant. A stop leaves `blocked` set until
/// telemetry drains the stopped macro into `pending_macro` (or clears it for
/// an empty capture), so a new recording can't start on top of an undrained
/// macro. A start is refused while `blocked` is set — in particular while an
/// unsaved pending scene exists — and latches `hotkey_blocked` so the next
/// telemetry poll can tell the person instead of silently ignoring the key.
// Nine parameters: the recorder plus the shared hotkey flags/generations the
// listener thread hands in, plus the scout position sampler. Bundling them into
// a struct would just move the same fields the Engine already owns, so the
// allow is narrower than the refactor (same call as `player_loop`).
#[allow(clippy::too_many_arguments)]
fn toggle_recording_hotkey(
    recorder: &Mutex<RecorderState>,
    blocked: &AtomicBool,
    playback_active: &AtomicBool,
    hotkey_stopped: &Mutex<Option<Macro>>,
    hotkey_started: &AtomicBool,
    hotkey_blocked: &AtomicBool,
    hotkey_blocked_playback: &AtomicBool,
    mid_idle_trim_ms: &AtomicU64,
    sampler: &PositionSampler,
) {
    if stop_if_recording(recorder, blocked, hotkey_stopped, mid_idle_trim_ms, sampler) {
        return;
    }
    let mut state = recorder.lock().unwrap_or_else(|e| e.into_inner());
    if state.active {
        return; // the Start button got in between
    }
    // A benchmark/replay is driving the game right now: its scene macro is
    // injected via `rdev::simulate` (SendInput on Windows), and the recording
    // hook is a low-level listener that sees injected events too. A recording
    // started here would capture the replay's synthetic input instead of the
    // user's — the same contamination the button path refuses in
    // `start_recording_inner`. The hotkey is always reachable (it works even
    // when vicebench isn't focused), so this guard must live here too, not just
    // on the command side. Latch a distinct reason so `poll_hotkey` can tell the
    // person why the press did nothing.
    if playback_active.load(Ordering::Acquire) {
        hotkey_blocked_playback.store(true, Ordering::Release);
        return;
    }
    if blocked.load(Ordering::Acquire) {
        hotkey_blocked.store(true, Ordering::Release);
        return;
    }
    state.events.clear();
    state.started = Some(Instant::now());
    state.active = true;
    hotkey_started.store(true, Ordering::Release);
    // Start sampling scout waypoints for this recording (no-op without a
    // plugin dir). Spawned under the recorder lock, but spawning a thread never
    // blocks, so the lock is held only for microseconds.
    sampler.start();
}

/// Owns the one persistent global input hook for the app's lifetime, plus
/// whatever recording/playback is active right now.
pub struct Engine {
    recorder: Arc<Mutex<RecorderState>>,
    /// True while a pending scene (or an undrained hotkey stop) must keep a
    /// new hotkey recording from starting and overwriting it. The App keeps
    /// this in sync with its `pending_macro` state.
    recording_blocked: Arc<AtomicBool>,
    playback_stop: Arc<AtomicBool>,
    playback_active: Arc<AtomicBool>,
    /// Bumped by every `play()` call. Each player thread captures the
    /// generation it was started with and re-checks it before every
    /// injection and before its final `active` write — a thread superseded
    /// by a newer `play()` does nothing at all, so it can neither double-
    /// inject nor clobber the new thread's `active=true` (the old
    /// "stop flag reset by the new play()" race).
    playback_gen: Arc<AtomicU64>,
    listener_error: Arc<Mutex<Option<String>>>,
    /// Set when a playback's synthetic input fails to inject, or when a
    /// playback skips an event whose kind this build can't map (see `play`), so
    /// a replay that silently drops its events surfaces instead of looking like
    /// it ran. Mirrors `listener_error`. Cleared at the start of each `play()`.
    playback_error: Arc<Mutex<Option<String>>>,
    /// A global key (e.g. "F10") that starts/stops recording without
    /// needing vicebench focused — so you never have to alt-tab away
    /// from the game mid-drive to hit a button. `None` disables it. The
    /// key press itself is swallowed, never recorded into the macro.
    hotkey_name: Arc<Mutex<Option<String>>>,
    hotkey_stopped: Arc<Mutex<Option<Macro>>>,
    hotkey_started: Arc<AtomicBool>,
    /// One-shot: a hotkey start was refused because a pending scene (or an
    /// undrained stop) blocked it; `poll_hotkey` tells the person why.
    hotkey_blocked: Arc<AtomicBool>,
    /// One-shot: a hotkey start was refused because a benchmark/replay is
    /// driving the game (recording would capture its synthetic input);
    /// `poll_hotkey` tells the person why, distinctly from the pending-scene
    /// refusal above.
    hotkey_blocked_playback: Arc<AtomicBool>,
    /// A second global key (e.g. "F9") that shows/hides the HUD overlay
    /// without needing vicebench focused — so the overlay can be toggled
    /// mid-drive without alt-tabbing out of the game. `None` disables it.
    /// Like the recording hotkey, the press is swallowed, never recorded
    /// into the macro. Each press bumps a counter the telemetry thread
    /// drains; one drain = one toggle, so a press pair landing inside a
    /// single poll can't double-fire the window.
    hud_hotkey_name: Arc<Mutex<Option<String>>>,
    /// Like the HUD hotkey, swallowed and never recorded. A press just bumps
    /// a counter the telemetry thread drains and turns into an
    /// `add_cam_waypoint` call — see [`Self::take_cam_waypoint_presses`].
    cam_waypoint_hotkey_name: Arc<Mutex<Option<String>>>,
    /// Undoes the most recently added camera waypoint — the hotkey
    /// counterpart to `undo_cam_waypoint` (see [`crate::commands::scenes::
    /// undo_cam_waypoint_inner`]), for correcting a stop captured in the
    /// wrong spot without alt-tabbing back to the app. Same
    /// swallowed/never-recorded treatment as the other hotkeys here.
    undo_cam_waypoint_hotkey_name: Arc<Mutex<Option<String>>>,
    /// Lengthens the most recently added camera waypoint's leg duration —
    /// fine pacing control without alt-tabbing back to the app. Same
    /// swallowed/never-recorded treatment as the other hotkeys here.
    cam_waypoint_leg_increase_hotkey_name: Arc<Mutex<Option<String>>>,
    /// The mirror of [`Self::cam_waypoint_leg_increase_hotkey_name`] —
    /// shortens the last stop's leg duration by the same step.
    cam_waypoint_leg_decrease_hotkey_name: Arc<Mutex<Option<String>>>,
    /// Expands the HUD overlay's compact Freecam tile into its detailed
    /// view — a display-only toggle the HUD window itself drains (see
    /// [`Self::take_freecam_overlay_detail_toggle`]); no command is
    /// involved, unlike every other hotkey here.
    freecam_overlay_detail_hotkey_name: Arc<Mutex<Option<String>>>,
    hud_toggles: Arc<AtomicU64>,
    /// The key that opens the in-game menu. The plugin listens for it itself;
    /// here it's only kept out of recordings, and stops one that's running so
    /// the menu's own keys can't get in after it.
    game_menu_hotkey_name: Arc<Mutex<Option<String>>>,
    cam_waypoint_presses: Arc<AtomicU64>,
    undo_cam_waypoint_presses: Arc<AtomicU64>,
    cam_waypoint_leg_increase_presses: Arc<AtomicU64>,
    cam_waypoint_leg_decrease_presses: Arc<AtomicU64>,
    freecam_overlay_detail_toggles: Arc<AtomicU64>,
    /// Mid-recording idle-gap threshold in milliseconds, shared with the
    /// listener thread so the hotkey-triggered stop path can apply the
    /// same trimming as the manual Stop button. `0` disables it.
    mid_idle_trim_ms: Arc<std::sync::atomic::AtomicU64>,
    /// Scout-mode position sampler: buffers world-space waypoints while a
    /// recording runs (polled from the companion plugin). Shared with the
    /// hotkey listener thread via a clone, so both stop paths attach the same
    /// samples. Owned here; the plugin dir is pushed in via
    /// [`Self::set_scout_plugin_dir`].
    sampler: PositionSampler,
    /// Plugin dir for closed-loop route drives (Phase 3b) and freecam
    /// flythroughs (Stage D), pushed in via [`Self::set_scout_plugin_dir`]
    /// alongside the sampler's. `None` means [`Self::drive`]/[`Self::fly`]
    /// have no plugin to call and refuse to start. The name predates
    /// flythroughs reusing it; both need the same plugin dir, so one field
    /// serves both rather than a second copy of the same config value.
    drive_plugin_dir: Arc<Mutex<Option<PathBuf>>>,
}

impl Engine {
    /// Starts the global listener thread immediately. Call once, at
    /// startup — a second hook on the same process is unnecessary and on
    /// some systems can misbehave. If the thread itself can't be spawned,
    /// this still returns an `Engine` (playback works fine without it) and
    /// records the failure in [`Self::listener_error`], the same channel a
    /// failed `rdev::listen` uses — see the spawn site for why it doesn't
    /// return `Result`.
    // Spawning the listener thread in `Default` would be a footgun, so no
    // `Default` impl — allow the lint.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let recorder = Arc::new(Mutex::new(RecorderState::default()));
        let recording_blocked = Arc::new(AtomicBool::new(false));
        let listener_error = Arc::new(Mutex::new(None));
        let playback_active = Arc::new(AtomicBool::new(false));

        let recorder_cb = recorder.clone();
        let recording_blocked_cb = recording_blocked.clone();
        let listener_error_cb = listener_error.clone();
        let hotkey_name = Arc::new(Mutex::new(None));
        let hotkey_stopped = Arc::new(Mutex::new(None));
        let hotkey_started = Arc::new(AtomicBool::new(false));
        let hotkey_blocked = Arc::new(AtomicBool::new(false));
        let hotkey_blocked_playback = Arc::new(AtomicBool::new(false));
        let hud_hotkey_name = Arc::new(Mutex::new(None));
        let hud_toggles = Arc::new(AtomicU64::new(0));
        let game_menu_hotkey_name = Arc::new(Mutex::new(None));
        let game_menu_hotkey_cb = game_menu_hotkey_name.clone();
        let cam_waypoint_hotkey_name = Arc::new(Mutex::new(None));
        let cam_waypoint_presses = Arc::new(AtomicU64::new(0));
        let undo_cam_waypoint_hotkey_name = Arc::new(Mutex::new(None));
        let undo_cam_waypoint_presses = Arc::new(AtomicU64::new(0));
        let cam_waypoint_leg_increase_hotkey_name = Arc::new(Mutex::new(None));
        let cam_waypoint_leg_increase_presses = Arc::new(AtomicU64::new(0));
        let cam_waypoint_leg_decrease_hotkey_name = Arc::new(Mutex::new(None));
        let cam_waypoint_leg_decrease_presses = Arc::new(AtomicU64::new(0));
        let freecam_overlay_detail_hotkey_name = Arc::new(Mutex::new(None));
        let freecam_overlay_detail_toggles = Arc::new(AtomicU64::new(0));
        let mid_idle_trim_ms = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let sampler = PositionSampler::default();
        let sampler_cb = sampler.clone();
        let hotkey_name_cb = hotkey_name.clone();
        let hotkey_stopped_cb = hotkey_stopped.clone();
        let hotkey_started_cb = hotkey_started.clone();
        let hotkey_blocked_cb = hotkey_blocked.clone();
        let hotkey_blocked_playback_cb = hotkey_blocked_playback.clone();
        let playback_active_cb = playback_active.clone();
        let hud_hotkey_cb = hud_hotkey_name.clone();
        let hud_toggles_cb = hud_toggles.clone();
        let cam_waypoint_hotkey_cb = cam_waypoint_hotkey_name.clone();
        let cam_waypoint_presses_cb = cam_waypoint_presses.clone();
        let undo_cam_waypoint_hotkey_cb = undo_cam_waypoint_hotkey_name.clone();
        let undo_cam_waypoint_presses_cb = undo_cam_waypoint_presses.clone();
        let cam_waypoint_leg_increase_hotkey_cb = cam_waypoint_leg_increase_hotkey_name.clone();
        let cam_waypoint_leg_increase_presses_cb = cam_waypoint_leg_increase_presses.clone();
        let cam_waypoint_leg_decrease_hotkey_cb = cam_waypoint_leg_decrease_hotkey_name.clone();
        let cam_waypoint_leg_decrease_presses_cb = cam_waypoint_leg_decrease_presses.clone();
        let freecam_overlay_detail_hotkey_cb = freecam_overlay_detail_hotkey_name.clone();
        let freecam_overlay_detail_toggles_cb = freecam_overlay_detail_toggles.clone();
        let mid_idle_trim_ms_cb = mid_idle_trim_ms.clone();
        // Spawn failure degrades instead of propagating: the only caller chain
        // (`App::new` -> `main.rs`) can't recover from a failing constructor,
        // and this thread only gates RECORDING — playback and everything else
        // work fine without it. Recording the failure in `listener_error` (the
        // same channel `rdev::listen`'s own failure below uses) surfaces
        // "recording unavailable" in the UI instead of crashing the whole app
        // at startup over one lost thread.
        if let Err(spawn_err) = std::thread::Builder::new()
            .name("vicebench-input-listener".into())
            .spawn(move || {
                let callback = move |event: Event| {
                    if let EventType::KeyPress(k) = event.event_type {
                        let wants = hotkey_name_cb.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        if let Some(wants) = wants && key_name(k) == wants {
                            toggle_recording_hotkey(
                                &recorder_cb,
                                &recording_blocked_cb,
                                &playback_active_cb,
                                &hotkey_stopped_cb,
                                &hotkey_started_cb,
                                &hotkey_blocked_cb,
                                &hotkey_blocked_playback_cb,
                                &mid_idle_trim_ms_cb,
                                &sampler_cb,
                            );
                            return;
                        }
                        let wants_menu = game_menu_hotkey_cb.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        if let Some(wants) = wants_menu && key_name(k) == wants {
                            stop_if_recording(
                                &recorder_cb,
                                &recording_blocked_cb,
                                &hotkey_stopped_cb,
                                &mid_idle_trim_ms_cb,
                                &sampler_cb,
                            );
                            return;
                        }
                        // The HUD-toggle hotkey gets the same treatment: a
                        // matching press bumps the counter the telemetry
                        // thread drains and is swallowed, never recorded.
                        let wants_hud = hud_hotkey_cb.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        if let Some(wants) = wants_hud && key_name(k) == wants {
                            hud_toggles_cb.fetch_add(1, Ordering::Relaxed);
                            return;
                        }
                        // Same treatment again for the camera-waypoint
                        // hotkey: swallowed, never recorded, just bumps a
                        // counter the telemetry thread drains into an
                        // `add_cam_waypoint` call.
                        let wants_cam = cam_waypoint_hotkey_cb
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .clone();
                        if let Some(wants) = wants_cam && key_name(k) == wants {
                            cam_waypoint_presses_cb.fetch_add(1, Ordering::Relaxed);
                            return;
                        }
                        // Same again for the undo-last-waypoint hotkey.
                        let wants_undo = undo_cam_waypoint_hotkey_cb
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .clone();
                        if let Some(wants) = wants_undo && key_name(k) == wants {
                            undo_cam_waypoint_presses_cb.fetch_add(1, Ordering::Relaxed);
                            return;
                        }
                        // Same again for the two leg-nudge hotkeys.
                        let wants_leg_up = cam_waypoint_leg_increase_hotkey_cb
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .clone();
                        if let Some(wants) = wants_leg_up && key_name(k) == wants {
                            cam_waypoint_leg_increase_presses_cb.fetch_add(1, Ordering::Relaxed);
                            return;
                        }
                        let wants_leg_down = cam_waypoint_leg_decrease_hotkey_cb
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .clone();
                        if let Some(wants) = wants_leg_down && key_name(k) == wants {
                            cam_waypoint_leg_decrease_presses_cb.fetch_add(1, Ordering::Relaxed);
                            return;
                        }
                        // The overlay-detail toggle: same treatment as the
                        // HUD-toggle hotkey above (swallowed, counter-based),
                        // but drained by the HUD window itself rather than
                        // turned into a command — see
                        // `take_freecam_overlay_detail_toggle`'s own doc
                        // comment.
                        let wants_detail = freecam_overlay_detail_hotkey_cb
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .clone();
                        if let Some(wants) = wants_detail && key_name(k) == wants {
                            freecam_overlay_detail_toggles_cb.fetch_add(1, Ordering::Relaxed);
                            return;
                        }
                    }
                    let mut state = recorder_cb.lock().unwrap_or_else(|e| e.into_inner());
                    if !state.active {
                        return;
                    }
                    let Some(kind) = to_kind(&event.event_type) else { return };
                    let Some(start) = state.started else { return };
                    let t_ms = start.elapsed().as_millis() as u64;
                    state.events.push(TimedEvent { t_ms, kind });
                };
                if let Err(e) = rdev::listen(callback) {
                    *listener_error_cb.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(format!("input recording unavailable: {e:?} (on Windows this usually means the app needs to run once as Administrator, or another tool already holds the low-level input hook)"));
                }
            })
        {
            *listener_error.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(format!("input recording unavailable: failed to spawn the input listener thread ({spawn_err})"));
        }

        Self {
            recorder,
            recording_blocked,
            playback_stop: Arc::new(AtomicBool::new(false)),
            playback_active,
            playback_gen: Arc::new(AtomicU64::new(0)),
            listener_error,
            playback_error: Arc::new(Mutex::new(None)),
            hotkey_name,
            hotkey_stopped,
            hotkey_started,
            hotkey_blocked,
            hotkey_blocked_playback,
            hud_hotkey_name,
            hud_toggles,
            game_menu_hotkey_name,
            cam_waypoint_hotkey_name,
            cam_waypoint_presses,
            undo_cam_waypoint_hotkey_name,
            undo_cam_waypoint_presses,
            cam_waypoint_leg_increase_hotkey_name,
            cam_waypoint_leg_increase_presses,
            cam_waypoint_leg_decrease_hotkey_name,
            cam_waypoint_leg_decrease_presses,
            freecam_overlay_detail_hotkey_name,
            freecam_overlay_detail_toggles,
            mid_idle_trim_ms,
            sampler,
            drive_plugin_dir: Arc::new(Mutex::new(None)),
        }
    }

    /// Sets the plugin dir the scout position sampler polls during recordings
    /// and the closed-loop route drive ([`Self::drive`]) steers by. `None`
    /// disables both — recordings still work (they just carry no waypoints),
    /// and drives refuse to start (they have no position feedback). Called at
    /// startup (from the loaded config) and whenever the plugin dir changes
    /// (plugin install).
    pub fn set_scout_plugin_dir(&self, dir: Option<PathBuf>) {
        self.sampler.set_plugin_dir(dir.clone());
        *self
            .drive_plugin_dir
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = dir;
    }

    /// Sets the mid-recording idle-gap threshold, in milliseconds — `0`
    /// disables it. See `trim_mid_idle`'s doc comment for the tradeoff
    /// this makes before turning it on.
    pub fn set_mid_idle_trim_ms(&self, ms: u64) {
        self.mid_idle_trim_ms.store(ms, Ordering::Relaxed);
    }

    /// Keeps the global recording hotkey from starting a new capture while an
    /// unsaved pending scene (or an undrained hotkey stop) would be
    /// overwritten. The App syncs this from its `pending_macro` on every
    /// mutation and after draining the hotkey.
    pub fn set_recording_blocked(&self, blocked: bool) {
        self.recording_blocked.store(blocked, Ordering::Release);
    }

    pub fn recording_blocked(&self) -> bool {
        self.recording_blocked.load(Ordering::Acquire)
    }

    /// True while a hotkey-stopped recording is waiting for the telemetry
    /// thread to drain it into the App's pending slot.
    pub fn has_pending_hotkey_stop(&self) -> bool {
        self.hotkey_stopped
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// Sets (or, with `None`, disables) the global start/stop hotkey.
    /// Takes a human-readable key name as used elsewhere in this module
    /// (e.g. "F10", "F6"). A name that doesn't parse disables the hotkey
    /// rather than panicking on a bad config value, and the returned
    /// `Some(message)` lets the caller tell the person — the config value
    /// is hand-editable, so a typo is easy to make and easy to miss. An
    /// empty/whitespace/`None` value is a deliberate disable and returns
    /// `None` (nothing to report).
    pub fn set_hotkey(&self, key_name_str: Option<&str>) -> Option<String> {
        let raw = key_name_str.map(str::trim).filter(|s| !s.is_empty());
        let resolved = raw.and_then(key_from_name).map(key_name);
        let message = match (raw, &resolved) {
            (Some(name), None) => Some(format!(
                "\"{name}\" isn't a key this app understands — the recording hotkey is off."
            )),
            _ => None,
        };
        *self.hotkey_name.lock().unwrap_or_else(|e| e.into_inner()) = resolved;
        message
    }

    pub fn hotkey_label(&self) -> Option<String> {
        self.hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Drains a recording that the hotkey (not the Scenes tab's button)
    /// just stopped, if any — the caller treats it exactly like a
    /// manually stopped recording (name it, review it, save or discard).
    pub fn take_hotkey_stop(&self) -> Option<Macro> {
        self.hotkey_stopped
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    /// True once, the first time this is called after the hotkey started
    /// a recording — for a one-shot "recording started" toast.
    pub fn take_hotkey_started(&self) -> bool {
        self.hotkey_started.swap(false, Ordering::Acquire)
    }

    /// True once after a hotkey start was refused because a pending scene (or
    /// undrained stop) blocked it — for a one-shot warning instead of a
    /// silently ignored press.
    pub fn take_hotkey_blocked(&self) -> bool {
        self.hotkey_blocked.swap(false, Ordering::Acquire)
    }

    /// True once after a hotkey start was refused because a benchmark/replay is
    /// driving the game — for a one-shot warning distinct from the
    /// pending-scene refusal above.
    pub fn take_hotkey_blocked_playback(&self) -> bool {
        self.hotkey_blocked_playback.swap(false, Ordering::Acquire)
    }

    /// Sets (or, with `None`, disables) the global HUD show/hide hotkey.
    /// Same key-name rules and same disable-on-bad-name as
    /// [`Self::set_hotkey`] — the config value is hand-editable, so it can
    /// be anything. The returned `Some(message)` lets the caller report a
    /// name that didn't parse.
    pub fn set_hud_hotkey(&self, key_name_str: Option<&str>) -> Option<String> {
        let raw = key_name_str.map(str::trim).filter(|s| !s.is_empty());
        let resolved = raw.and_then(key_from_name).map(key_name);
        let message = match (raw, &resolved) {
            (Some(name), None) => Some(format!(
                "\"{name}\" isn't a key this app understands — the HUD hotkey is off."
            )),
            _ => None,
        };
        *self
            .hud_hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = resolved;
        message
    }

    /// Sets (or, with `None`, clears) the key that opens the in-game menu.
    /// Same key-name rules and return value as [`Self::set_hotkey`], except
    /// that the plugin has to be able to listen for it too.
    pub fn set_game_menu_hotkey(&self, key_name_str: Option<&str>) -> Option<String> {
        let raw = key_name_str.map(str::trim).filter(|s| !s.is_empty());
        let resolved = raw
            .filter(|name| crate::hud_bridge::virtual_key(name).is_some())
            .and_then(key_from_name)
            .map(key_name);
        let message = match (raw, &resolved) {
            (Some(name), None) => Some(format!(
                "\"{name}\" can't open the in-game menu — pick another key, such as F11."
            )),
            _ => None,
        };
        *self
            .game_menu_hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = resolved;
        message
    }

    pub fn hud_hotkey_label(&self) -> Option<String> {
        self.hud_hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// True once if the HUD-toggle hotkey was pressed at least once since
    /// the last drain — the telemetry thread treats it as one toggle, so a
    /// press pair landing inside a single poll can't double-fire the
    /// window open/close.
    pub fn take_hud_toggle(&self) -> bool {
        self.hud_toggles.swap(0, Ordering::Relaxed) > 0
    }

    /// Sets (or, with `None`, disables) the global camera-waypoint hotkey.
    /// Same key-name rules and disable-on-bad-name as [`Self::set_hotkey`].
    pub fn set_cam_waypoint_hotkey(&self, key_name_str: Option<&str>) -> Option<String> {
        let raw = key_name_str.map(str::trim).filter(|s| !s.is_empty());
        let resolved = raw.and_then(key_from_name).map(key_name);
        let message = match (raw, &resolved) {
            (Some(name), None) => Some(format!(
                "\"{name}\" isn't a key this app understands — the camera-waypoint hotkey is off."
            )),
            _ => None,
        };
        *self
            .cam_waypoint_hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = resolved;
        message
    }

    pub fn cam_waypoint_hotkey_label(&self) -> Option<String> {
        self.cam_waypoint_hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// How many camera-waypoint hotkey presses landed since the last drain.
    /// Unlike [`Self::take_hud_toggle`] (a press is a toggle, so only
    /// "at least one" matters), each press here should add its own waypoint
    /// if the person taps it quickly a few times in a row, so this returns
    /// the count rather than collapsing it to a bool.
    pub fn take_cam_waypoint_presses(&self) -> u64 {
        self.cam_waypoint_presses.swap(0, Ordering::Relaxed)
    }

    /// Sets (or, with `None`, disables) the global undo-last-waypoint
    /// hotkey. Same key-name rules and disable-on-bad-name as
    /// [`Self::set_hotkey`].
    pub fn set_undo_cam_waypoint_hotkey(&self, key_name_str: Option<&str>) -> Option<String> {
        let raw = key_name_str.map(str::trim).filter(|s| !s.is_empty());
        let resolved = raw.and_then(key_from_name).map(key_name);
        let message = match (raw, &resolved) {
            (Some(name), None) => Some(format!(
                "\"{name}\" isn't a key this app understands — the undo-waypoint hotkey is off."
            )),
            _ => None,
        };
        *self
            .undo_cam_waypoint_hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = resolved;
        message
    }

    pub fn undo_cam_waypoint_hotkey_label(&self) -> Option<String> {
        self.undo_cam_waypoint_hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// How many undo-waypoint hotkey presses landed since the last drain —
    /// same counted-not-toggled reasoning as [`Self::take_cam_waypoint_presses`].
    pub fn take_undo_cam_waypoint_presses(&self) -> u64 {
        self.undo_cam_waypoint_presses.swap(0, Ordering::Relaxed)
    }

    /// Sets (or, with `None`, disables) the global leg-increase hotkey.
    /// Same key-name rules and disable-on-bad-name as [`Self::set_hotkey`].
    pub fn set_cam_waypoint_leg_increase_hotkey(
        &self,
        key_name_str: Option<&str>,
    ) -> Option<String> {
        let raw = key_name_str.map(str::trim).filter(|s| !s.is_empty());
        let resolved = raw.and_then(key_from_name).map(key_name);
        let message = match (raw, &resolved) {
            (Some(name), None) => Some(format!(
                "\"{name}\" isn't a key this app understands — the leg-increase hotkey is off."
            )),
            _ => None,
        };
        *self
            .cam_waypoint_leg_increase_hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = resolved;
        message
    }

    pub fn cam_waypoint_leg_increase_hotkey_label(&self) -> Option<String> {
        self.cam_waypoint_leg_increase_hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// How many leg-increase hotkey presses landed since the last drain —
    /// each press should nudge the duration again, same counted-not-toggled
    /// reasoning as [`Self::take_cam_waypoint_presses`].
    pub fn take_cam_waypoint_leg_increase_presses(&self) -> u64 {
        self.cam_waypoint_leg_increase_presses
            .swap(0, Ordering::Relaxed)
    }

    /// Sets (or, with `None`, disables) the global leg-decrease hotkey.
    /// Same key-name rules and disable-on-bad-name as [`Self::set_hotkey`].
    pub fn set_cam_waypoint_leg_decrease_hotkey(
        &self,
        key_name_str: Option<&str>,
    ) -> Option<String> {
        let raw = key_name_str.map(str::trim).filter(|s| !s.is_empty());
        let resolved = raw.and_then(key_from_name).map(key_name);
        let message = match (raw, &resolved) {
            (Some(name), None) => Some(format!(
                "\"{name}\" isn't a key this app understands — the leg-decrease hotkey is off."
            )),
            _ => None,
        };
        *self
            .cam_waypoint_leg_decrease_hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = resolved;
        message
    }

    pub fn cam_waypoint_leg_decrease_hotkey_label(&self) -> Option<String> {
        self.cam_waypoint_leg_decrease_hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// How many leg-decrease hotkey presses landed since the last drain.
    pub fn take_cam_waypoint_leg_decrease_presses(&self) -> u64 {
        self.cam_waypoint_leg_decrease_presses
            .swap(0, Ordering::Relaxed)
    }

    /// Sets (or, with `None`, disables) the global overlay-detail-toggle
    /// hotkey. Same key-name rules and disable-on-bad-name as
    /// [`Self::set_hotkey`].
    pub fn set_freecam_overlay_detail_hotkey(&self, key_name_str: Option<&str>) -> Option<String> {
        let raw = key_name_str.map(str::trim).filter(|s| !s.is_empty());
        let resolved = raw.and_then(key_from_name).map(key_name);
        let message = match (raw, &resolved) {
            (Some(name), None) => Some(format!(
                "\"{name}\" isn't a key this app understands — the overlay-detail hotkey is off."
            )),
            _ => None,
        };
        *self
            .freecam_overlay_detail_hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = resolved;
        message
    }

    pub fn freecam_overlay_detail_hotkey_label(&self) -> Option<String> {
        self.freecam_overlay_detail_hotkey_name
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// True once if the overlay-detail hotkey was pressed at least once
    /// since the last drain — same toggle-not-count reasoning as
    /// [`Self::take_hud_toggle`]. `telemetry.rs` drains this and emits a
    /// plain event, same as every other hotkey here, but unlike the others
    /// the HUD window listens to it directly and flips its own local
    /// compact/expanded state — there's no command to call, since which
    /// tier to show is a display concern of that window alone.
    pub fn take_freecam_overlay_detail_toggle(&self) -> bool {
        self.freecam_overlay_detail_toggles
            .swap(0, Ordering::Relaxed)
            > 0
    }

    pub fn listener_error(&self) -> Option<String> {
        self.listener_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// The last playback's injection failure or unmappable-event skip, if any
    /// (see [`Self::playback_error`]).
    pub fn playback_error(&self) -> Option<String> {
        self.playback_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Starts a recording, returning `false` if one is already in progress.
    /// Clearing the buffer and re-stamping the start time while recording is
    /// live would silently throw away everything captured so far, so the
    /// caller refuses instead of clobbering the running recording (a double
    /// click, a stale snapshot, or the global hotkey already having started
    /// one). `true` means a fresh recording has begun.
    pub fn start_recording(&self) -> bool {
        let mut state = self.recorder.lock().unwrap_or_else(|e| e.into_inner());
        if state.active {
            return false;
        }
        // A hotkey stop waiting for its telemetry drain is about to become the
        // pending scene; starting now would create a second recording the
        // drained macro would overwrite. Check under the recorder lock so a
        // stop that lands during this call either precedes us (and refuses the
        // start) or stops the recording we just began.
        if self.recording_blocked.load(Ordering::Acquire)
            || self
                .hotkey_stopped
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some()
        {
            return false;
        }
        state.events.clear();
        state.started = Some(Instant::now());
        state.active = true;
        // Start sampling scout waypoints for this recording (no-op without a
        // plugin dir). Spawned under the recorder lock, but spawning a thread
        // never blocks, so the lock is held only for microseconds.
        self.sampler.start();
        true
    }

    pub fn is_recording(&self) -> bool {
        self.recorder
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active
    }

    pub fn recorded_event_count(&self) -> usize {
        self.recorder
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .events
            .len()
    }

    pub fn recording_elapsed(&self) -> Duration {
        self.recorder
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .started
            .map(|s| s.elapsed())
            .unwrap_or_default()
    }

    /// Stops recording and returns the captured macro (empty name — the
    /// caller fills that in before saving).
    pub fn stop_recording(&self, name: String) -> Macro {
        let events = {
            let mut state = self.recorder.lock().unwrap_or_else(|e| e.into_inner());
            state.active = false;
            state.started = None;
            std::mem::take(&mut state.events)
        };
        let events = trim_leading_idle(events);
        let events = trim_mid_idle(events, self.mid_idle_trim_ms.load(Ordering::Relaxed));
        let duration_ms = events.last().map(|e| e.t_ms).unwrap_or(0);
        // Scout waypoints sampled while this recording ran (empty when the
        // plugin isn't loaded — sampling is best-effort metadata). Stopped after
        // the recorder lock is released, and never joined, so a stuck plugin
        // can't hold the lock for its full timeout.
        let waypoints = self.sampler.stop();
        Macro {
            name,
            created_at: chrono::Local::now().to_rfc3339(),
            duration_ms,
            events,
            waypoints,
            ..Macro::default()
        }
    }

    /// Drives the exact hotkey-listener toggle path for tests.
    #[cfg(test)]
    pub(crate) fn hotkey_toggle_for_test(&self) {
        toggle_recording_hotkey(
            &self.recorder,
            &self.recording_blocked,
            &self.playback_active,
            &self.hotkey_stopped,
            &self.hotkey_started,
            &self.hotkey_blocked,
            &self.hotkey_blocked_playback,
            &self.mid_idle_trim_ms,
            &self.sampler,
        );
    }

    /// Test-only seam: buffers one scout waypoint as if the plugin had answered
    /// with this position, so tests can exercise the stop path's
    /// starting-position auto-stamp without a live plugin.
    #[cfg(test)]
    pub(crate) fn push_scout_sample_for_test(&self, x: f32, y: f32, z: f32, heading: f32) {
        self.sampler.push_sample_for_test(x, y, z, heading);
    }

    /// Appends one event through the recorder's buffer for tests that need a
    /// non-empty recording without a live OS input hook.
    #[cfg(test)]
    pub(crate) fn push_recorded_event_for_test(&self) {
        let mut state = self.recorder.lock().unwrap_or_else(|e| e.into_inner());
        let t_ms = state
            .started
            .map(|s| s.elapsed().as_millis() as u64)
            .unwrap_or(0);
        state.events.push(TimedEvent {
            t_ms,
            kind: scene::MacroEventKind::KeyDown("KeyA".to_string()),
        });
    }

    pub fn is_playing(&self) -> bool {
        self.playback_active.load(Ordering::Relaxed)
    }

    /// Test-only seam: flips `playback_active` without actually spawning a
    /// player thread or injecting any input, so a test can exercise the
    /// "don't record over a live replay" guard deterministically. The guard
    /// lives in two places: `start_recording_inner` (the button path) and
    /// `toggle_recording_hotkey` (the always-reachable hotkey path, which both
    /// the listener closure and [`Self::hotkey_toggle_for_test`] drive).
    #[cfg(test)]
    pub(crate) fn set_playback_active_for_test(&self, active: bool) {
        self.playback_active.store(active, Ordering::Relaxed);
    }

    pub fn stop_playback(&self) {
        self.playback_stop.store(true, Ordering::Relaxed);
    }

    /// Plays the macro back on its own thread. `target_hwnd`, if given, is
    /// brought to the foreground right after `pre_roll` so the injected
    /// input lands on the game rather than this tool. If `loop_for` is
    /// longer than one playthrough, the macro repeats until that much
    /// total time has elapsed (looping a short lap to fill a longer
    /// benchmark duration); otherwise it plays exactly once.
    ///
    /// Returns `Err` only if the player thread itself can't be spawned (an
    /// OS-level resource failure); on that path `playback_active` is reset
    /// to `false` before returning, so the UI never shows a playback that
    /// isn't running.
    pub fn play(
        &self,
        macro_: Macro,
        pre_roll: Duration,
        loop_for: Option<Duration>,
        target_hwnd: Option<isize>,
    ) -> Result<()> {
        // Bump the generation BEFORE touching stop/active or spawning: any
        // previous player thread still inside its exit latency sees itself
        // superseded on its next check and stands down without touching shared
        // state. Doing this first (rather than after the flag writes) shrinks
        // the window in which a stale thread could read `stop=true`, pass its
        // gen check, and then write `active=false` on top of this call's
        // `active=true` — the old "stop flag reset by the new play()" race.
        let my_gen = self.playback_gen.fetch_add(1, Ordering::Relaxed) + 1;
        self.playback_stop.store(false, Ordering::Relaxed);
        self.playback_active.store(true, Ordering::Relaxed);
        let stop = self.playback_stop.clone();
        let active = self.playback_active.clone();
        let gen_shared = self.playback_gen.clone();
        let events = macro_.events;
        let playback_error_cb = self.playback_error.clone();
        // Clear any error from a previous playback so this run starts clean.
        *self
            .playback_error
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;

        match std::thread::Builder::new()
            .name("vicebench-input-player".into())
            .spawn(move || {
                // `checked_add`, not `+`: a hand-edited config or a caller bug
                // could pass a `pre_roll` long enough to overflow `Instant`,
                // which `+` panics on. An absurd pre-roll is treated as "no
                // wait" and the replay starts immediately.
                let deadline = Instant::now().checked_add(pre_roll);
                while deadline.is_some_and(|d| Instant::now() < d) {
                    if gen_shared.load(Ordering::Relaxed) != my_gen {
                        return; // superseded during pre-roll: do nothing
                    }
                    if stop.load(Ordering::Relaxed) {
                        // Re-check the generation before writing `active`: a
                        // newer `play()` that landed between the stop read and
                        // this write owns `active` now, and a stale `false` here
                        // would clobber it. (Residual: a new `play()` landing in
                        // the gap between this re-check and the store still wins
                        // `active=true` last only if it runs first — eliminating
                        // that last few-instruction window needs a lock around
                        // the flag pair, which isn't worth it for a UI flag.)
                        if gen_shared.load(Ordering::Relaxed) == my_gen {
                            active.store(false, Ordering::Relaxed);
                        }
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                if gen_shared.load(Ordering::Relaxed) != my_gen {
                    return;
                }
                if let Some(hwnd) = target_hwnd {
                    crate::window_util::bring_to_foreground(hwnd);
                }
                player_loop(
                    &events,
                    loop_for,
                    &stop,
                    my_gen,
                    &gen_shared,
                    &active,
                    |event_type| {
                        if let Err(e) = rdev::simulate(&event_type) {
                            // Record only the first failure: a systemic problem
                            // (no admin rights, secure input) fails every event,
                            // so one message is enough and we don't lock per event.
                            let mut slot =
                                playback_error_cb.lock().unwrap_or_else(|p| p.into_inner());
                            if slot.is_none() {
                                *slot = Some(format!(
                                    "Playback injection failed: {e:?} — the macro is replaying but its inputs aren't reaching the game. On Windows this usually means ViceBench needs to run as Administrator, or the game is blocking synthetic input."
                                ));
                            }
                        }
                    },
                    |kind| {
                        // Same first-only rule as the injection failure above:
                        // one message is enough to diagnose the drop (the kind
                        // names the unrecognized key/button), and a looping pass
                        // would otherwise lock the slot on every repetition.
                        let mut slot =
                            playback_error_cb.lock().unwrap_or_else(|p| p.into_inner());
                        if slot.is_none() {
                            *slot = Some(format!(
                                "Playback skipped an event this build can't map to input ({kind:?}) — the replay runs, but that input never reaches the game. This usually means the scene was recorded with a different ViceBench/rdev version, or hand-edited; re-record it."
                            ));
                        }
                    },
                );
            }) {
            Ok(_) => Ok(()),
            Err(e) => {
                // No thread exists to clear `active` when the replay ends, so
                // undo the `active=true` write above before reporting the
                // failure — otherwise the UI would show a playback running
                // forever.
                self.playback_active.store(false, Ordering::Relaxed);
                Err(e).context("failed to spawn the input player thread")
            }
        }
    }

    /// Drives the game along a waypoint route in closed loop (Phase 3b):
    /// polls the companion plugin's `get_position` at a control rate and
    /// injects throttle/steer input through the same `SendInput` path
    /// [`Self::play`] uses, steering toward each waypoint until the route is
    /// traversed. Shares the playback stop/active/generation flags, so
    /// [`Self::is_playing`] covers drives and [`Self::stop_playback`] ends
    /// them.
    ///
    /// Returns `Err` if no plugin dir is set (a drive needs position feedback
    /// to steer by) or the drive thread can't be spawned; on the spawn-
    /// failure path `playback_active` is reset before returning, same as
    /// [`Self::play`]. A drive that ends short of the route (timeout, plugin
    /// silence) surfaces through [`Self::playback_error`], like a playback's
    /// injection failures do.
    pub fn drive(&self, waypoints: Vec<Waypoint>, options: DriveOptions) -> Result<()> {
        let dir = self
            .drive_plugin_dir
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let Some(dir) = dir else {
            return Err(anyhow!(
                "no ViceHook plugin folder configured — closed-loop drives need the plugin's get_position feedback to steer by"
            ));
        };
        // Same generation-first ordering as `play()`: any previous driver
        // thread still winding down sees itself superseded on its next check
        // and stands down without touching shared state.
        let my_gen = self.playback_gen.fetch_add(1, Ordering::Relaxed) + 1;
        self.playback_stop.store(false, Ordering::Relaxed);
        self.playback_active.store(true, Ordering::Relaxed);
        let stop = self.playback_stop.clone();
        let active = self.playback_active.clone();
        let gen_shared = self.playback_gen.clone();
        let playback_error_cb = self.playback_error.clone();
        // Clear any error from a previous playback/drive so this run starts
        // clean.
        *self
            .playback_error
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;

        match std::thread::Builder::new()
            .name("vicebench-route-driver".into())
            .spawn(move || {
                let outcome = drive_loop(
                    &waypoints,
                    &options,
                    &stop,
                    my_gen,
                    &gen_shared,
                    &active,
                    || crate::vicehook_plugin::get_position(&dir),
                    |event_type| {
                        if let Err(e) = rdev::simulate(&event_type) {
                            // First-only rule, same as playback's injection
                            // failure: a systemic problem fails every event,
                            // so one message is enough.
                            let mut slot =
                                playback_error_cb.lock().unwrap_or_else(|p| p.into_inner());
                            if slot.is_none() {
                                *slot = Some(format!(
                                    "Drive injection failed: {e:?} — the route drive is running but its inputs aren't reaching the game. On Windows this usually means ViceBench needs to run as Administrator, or the game is blocking synthetic input."
                                ));
                            }
                        }
                    },
                );
                // Surface a short-of-route finish through the same error slot
                // playback uses, so a drive that timed out or lost plugin
                // feedback doesn't look like a clean run. `Stopped` is a
                // deliberate press and `Superseded` is the newer driver's
                // business — neither is an error.
                let message = match outcome.status {
                    DriveStatus::Completed | DriveStatus::Stopped | DriveStatus::Superseded => None,
                    DriveStatus::TimedOut => Some(format!(
                        "Route drive timed out — reached {} of {} waypoints.",
                        outcome.reached, outcome.total
                    )),
                    DriveStatus::Failed(reason) => Some(format!(
                        "Route drive failed after {} of {} waypoints: {reason}",
                        outcome.reached, outcome.total
                    )),
                };
                if let Some(message) = message {
                    let mut slot = playback_error_cb.lock().unwrap_or_else(|p| p.into_inner());
                    if slot.is_none() {
                        *slot = Some(message);
                    }
                }
            }) {
            Ok(_) => Ok(()),
            Err(e) => {
                self.playback_active.store(false, Ordering::Relaxed);
                Err(e).context("failed to spawn the route driver thread")
            }
        }
    }

    /// Starts a freecam flythrough: flies the scripted camera through a
    /// scene's captured [`CamWaypoint`]s in order (Stage D). Open-loop —
    /// unlike [`Self::drive`], there's no position feedback to poll, so this
    /// only needs the plugin dir to send `freecam_start`/`freecam_set`/
    /// `freecam_stop`, not to read anything back.
    pub fn fly(&self, waypoints: Vec<CamWaypoint>, options: FlyOptions) -> Result<()> {
        let dir = self
            .drive_plugin_dir
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let Some(dir) = dir else {
            return Err(anyhow!(
                "no ViceHook plugin folder configured — a freecam flythrough needs the plugin to drive the camera"
            ));
        };
        // Same generation-first ordering as `play()`/`drive()`: any previous
        // driver thread still winding down sees itself superseded on its
        // next check and stands down without touching shared state.
        let my_gen = self.playback_gen.fetch_add(1, Ordering::Relaxed) + 1;
        self.playback_stop.store(false, Ordering::Relaxed);
        self.playback_active.store(true, Ordering::Relaxed);
        let stop = self.playback_stop.clone();
        let active = self.playback_active.clone();
        let gen_shared = self.playback_gen.clone();
        let playback_error_cb = self.playback_error.clone();
        // Clear any error from a previous playback/drive/flythrough so this
        // run starts clean.
        *self
            .playback_error
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;

        let to_pose = |wp: &CamWaypoint| crate::vicehook_plugin::CamPose {
            x: wp.x,
            y: wp.y,
            z: wp.z,
            pitch: wp.pitch,
            yaw: wp.yaw,
        };

        match std::thread::Builder::new()
            .name("vicebench-freecam-flythrough".into())
            .spawn(move || {
                let start_dir = dir.clone();
                let set_dir = dir.clone();
                let stop_dir = dir;
                // Copied out before the closures below move anything, so
                // borrowing `options` by reference for `fly_loop` itself
                // (right after) and moving `options.ease` into the start_cam
                // closure don't conflict — `f32`/`Option<f32>` are both
                // trivially `Copy`.
                let ease = options.ease;
                let outcome = fly_loop(
                    &waypoints,
                    &options,
                    &stop,
                    my_gen,
                    &gen_shared,
                    &active,
                    move |wp| {
                        crate::vicehook_plugin::freecam_start(&start_dir, Some(to_pose(wp)), ease)
                    },
                    move |wp| crate::vicehook_plugin::freecam_set(&set_dir, to_pose(wp)),
                    move || crate::vicehook_plugin::freecam_stop(&stop_dir),
                );
                // Surface a short-of-flythrough finish through the same error
                // slot playback/drive use, so a flythrough that timed out or
                // lost the plugin doesn't look like a clean run. `Stopped` is
                // a deliberate press and `Superseded` is the newer driver's
                // business — neither is an error.
                let message = match outcome.status {
                    FlyStatus::Completed | FlyStatus::Stopped | FlyStatus::Superseded => None,
                    FlyStatus::TimedOut => Some(format!(
                        "Freecam flythrough timed out — reached {} of {} waypoints.",
                        outcome.reached, outcome.total
                    )),
                    FlyStatus::Failed(reason) => Some(format!(
                        "Freecam flythrough failed after {} of {} waypoints: {reason}",
                        outcome.reached, outcome.total
                    )),
                };
                if let Some(message) = message {
                    let mut slot = playback_error_cb.lock().unwrap_or_else(|p| p.into_inner());
                    if slot.is_none() {
                        *slot = Some(message);
                    }
                }
            }) {
            Ok(_) => Ok(()),
            Err(e) => {
                self.playback_active.store(false, Ordering::Relaxed);
                Err(e).context("failed to spawn the freecam flythrough thread")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::sync::{Arc, Barrier, atomic::Ordering};
    use std::time::{Duration, Instant};

    use super::{Engine, Macro, scene::MacroEventKind, scene::TimedEvent};

    /// Drives `start_recording`/`stop_recording` from several threads at
    /// once (standing in for the global hotkey thread racing the Scenes
    /// tab's button) to prove the recorder lock actually serializes the
    /// two paths: exactly one concurrent start wins, and exactly one
    /// concurrent stop gets the captured buffer -- it must never come back
    /// split between two "winners" or silently lost.
    #[test]
    fn start_and_stop_recording_are_mutually_exclusive_under_concurrency() {
        let engine = Arc::new(Engine::new());

        let start_barrier = Arc::new(Barrier::new(4));
        let starts: Vec<_> = (0..4)
            .map(|_| {
                let engine = Arc::clone(&engine);
                let start_barrier = Arc::clone(&start_barrier);
                std::thread::spawn(move || {
                    start_barrier.wait();
                    engine.start_recording()
                })
            })
            .collect();
        let won: usize = starts
            .into_iter()
            .map(|h| h.join().unwrap())
            .filter(|&won| won)
            .count();
        assert_eq!(won, 1, "exactly one concurrent start must win");
        assert!(engine.is_recording());

        // Seed the buffer as if real input had already been captured during
        // the recording that just started.
        const TOTAL_EVENTS: usize = 50;
        {
            let mut state = engine.recorder.lock().unwrap();
            for i in 0..TOTAL_EVENTS {
                state.events.push(TimedEvent {
                    t_ms: i as u64,
                    kind: MacroEventKind::KeyDown("w".to_string()),
                });
            }
        }

        let stop_barrier = Arc::new(Barrier::new(4));
        let stops: Vec<_> = (0..4)
            .map(|_| {
                let engine = Arc::clone(&engine);
                let stop_barrier = Arc::clone(&stop_barrier);
                std::thread::spawn(move || {
                    stop_barrier.wait();
                    engine.stop_recording(String::new())
                })
            })
            .collect();
        let macros: Vec<Macro> = stops.into_iter().map(|h| h.join().unwrap()).collect();
        let non_empty: Vec<&Macro> = macros.iter().filter(|m| !m.events.is_empty()).collect();
        assert_eq!(
            non_empty.len(),
            1,
            "exactly one concurrent stop must get the captured events, not several partial copies"
        );
        assert_eq!(
            non_empty[0].events.len(),
            TOTAL_EVENTS,
            "the buffer must come back whole, not split across stops"
        );
        assert!(!engine.is_recording());
    }

    /// A bad hotkey name (unknown, empty, whitespace) disables the hotkey
    /// instead of panicking — the config value is hand-editable, so it can
    /// be anything. An unparseable name reports a message so the caller can
    /// tell the person; empty/whitespace/`None` are deliberate disables and
    /// report nothing. `Engine::new` is the only way to get an `Engine`; its
    /// listener thread is harmless in a test binary (same reasoning as
    /// app.rs's `epoch_app` helper).
    #[test]
    fn bad_hotkey_names_disable_instead_of_panicking() {
        let engine = Engine::new();
        assert!(engine.set_hotkey(Some("DefinitelyNotAKey")).is_some());
        assert_eq!(engine.hotkey_label(), None);
        assert_eq!(engine.set_hotkey(Some("")), None);
        assert_eq!(engine.hotkey_label(), None);
        assert_eq!(engine.set_hotkey(Some("   ")), None);
        assert_eq!(engine.hotkey_label(), None);
        assert_eq!(engine.set_hotkey(None), None);
        assert_eq!(engine.hotkey_label(), None);
        // A valid name round-trips through the same parse the listener uses.
        assert_eq!(engine.set_hotkey(Some("F10")), None);
        assert_eq!(engine.hotkey_label().as_deref(), Some("F10"));
    }

    /// The HUD-toggle hotkey follows the same rules as the recording one:
    /// a bad name disables it silently, a valid name round-trips, and the
    /// press counter drains once per burst (one drain = one window toggle,
    /// so a double-press inside a single poll can't double-fire it).
    #[test]
    fn hud_hotkey_names_parse_and_toggles_drain_once() {
        let engine = Engine::new();
        assert!(engine.set_hud_hotkey(Some("DefinitelyNotAKey")).is_some());
        assert_eq!(engine.hud_hotkey_label(), None);
        assert_eq!(engine.set_hud_hotkey(Some("")), None);
        assert_eq!(engine.hud_hotkey_label(), None);
        assert_eq!(engine.set_hud_hotkey(Some("   ")), None);
        assert_eq!(engine.hud_hotkey_label(), None);
        assert_eq!(engine.set_hud_hotkey(None), None);
        assert_eq!(engine.hud_hotkey_label(), None);
        assert_eq!(engine.set_hud_hotkey(Some("F9")), None);
        assert_eq!(engine.hud_hotkey_label().as_deref(), Some("F9"));

        // No presses yet: the drain reports nothing.
        assert!(!engine.take_hud_toggle());
        // A burst of presses (what the listener thread does on each match)
        // drains as exactly one toggle, and the next drain is empty again.
        engine.hud_toggles.store(3, Ordering::Relaxed);
        assert!(engine.take_hud_toggle());
        assert!(!engine.take_hud_toggle());
    }

    #[test]
    fn cam_waypoint_hotkey_names_parse_and_presses_drain_as_count() {
        let engine = Engine::new();
        assert!(
            engine
                .set_cam_waypoint_hotkey(Some("DefinitelyNotAKey"))
                .is_some()
        );
        assert_eq!(engine.cam_waypoint_hotkey_label(), None);
        assert_eq!(engine.set_cam_waypoint_hotkey(Some("F8")), None);
        assert_eq!(engine.cam_waypoint_hotkey_label().as_deref(), Some("F8"));

        // No presses yet.
        assert_eq!(engine.take_cam_waypoint_presses(), 0);
        // Unlike the HUD toggle, each press should add its own waypoint, so
        // a burst of three drains as three, not collapsed to one.
        engine.cam_waypoint_presses.store(3, Ordering::Relaxed);
        assert_eq!(engine.take_cam_waypoint_presses(), 3);
        assert_eq!(engine.take_cam_waypoint_presses(), 0);
    }

    #[test]
    fn undo_cam_waypoint_hotkey_names_parse_and_presses_drain_as_count() {
        let engine = Engine::new();
        assert!(
            engine
                .set_undo_cam_waypoint_hotkey(Some("DefinitelyNotAKey"))
                .is_some()
        );
        assert_eq!(engine.undo_cam_waypoint_hotkey_label(), None);
        assert_eq!(engine.set_undo_cam_waypoint_hotkey(Some("End")), None);
        assert_eq!(
            engine.undo_cam_waypoint_hotkey_label().as_deref(),
            Some("End")
        );

        assert_eq!(engine.take_undo_cam_waypoint_presses(), 0);
        engine.undo_cam_waypoint_presses.store(2, Ordering::Relaxed);
        assert_eq!(engine.take_undo_cam_waypoint_presses(), 2);
        assert_eq!(engine.take_undo_cam_waypoint_presses(), 0);
    }

    /// A scene carrying an event whose key name this build can't map
    /// (`from_kind` → `None`) must surface the skip through `playback_error`:
    /// the replay "runs" but that input never reaches the game, and the
    /// channel's whole purpose is that such silent drops don't look like a
    /// clean run. Only unmappable events are used, so `rdev::simulate` is
    /// never called — the assertion can't depend on whether injection
    /// succeeds in the test environment.
    #[test]
    fn unmappable_events_surface_through_playback_error() {
        let engine = Engine::new();
        let macro_ = Macro {
            events: vec![TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("DefinitelyNotAKey".to_string()),
            }],
            ..Default::default()
        };
        engine.play(macro_, Duration::ZERO, None, None).unwrap();

        // The player thread records the skip asynchronously; poll briefly.
        let deadline = Instant::now() + Duration::from_secs(5);
        let err = loop {
            if let Some(e) = engine.playback_error() {
                break e;
            }
            assert!(
                Instant::now() < deadline,
                "the skip never surfaced through playback_error"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(
            err.contains("DefinitelyNotAKey"),
            "the message must name the unmappable kind: {err}"
        );
    }
}
