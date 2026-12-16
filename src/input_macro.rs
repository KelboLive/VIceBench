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
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use rdev::{Button, Event, EventType, Key};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum MacroEventKind {
    KeyDown(String),
    KeyUp(String),
    MouseMove { x: f64, y: f64 },
    MouseDown(String),
    MouseUp(String),
    Wheel { dx: i64, dy: i64 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TimedEvent {
    pub t_ms: u64,
    pub kind: MacroEventKind,
}

/// What used to be a manual "teleport here, set this weather, clear your
/// stars" checklist before a scene's recorded input could start making
/// sense, captured once and reapplied automatically by the
/// `vicehook-plugin` companion plugin. Optional and additive: a scene with
/// none of this still works exactly as it always has, just with the old
/// manual "in position?" confirmation instead of an automatic one.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SceneState {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub heading: f32,
    /// A weather type id from GTA VI's own weather list (e.g. `"am_clear"`,
    /// `"am_rain"`) -- empty leaves the current weather alone.
    pub weather: String,
    pub weather_frozen: bool,
    pub clear_wanted_level: bool,
    /// The 64-bit model key of a vehicle to spawn at (x, y, z, heading)
    /// before the recorded input plays, captured from Kerosene's own
    /// `KEROSENE_EVENT_ENTITY_SPAWNED` the moment you spawn one with its
    /// Vehicle Spawner -- not a name, since there's no reliable way to turn
    /// a model key back into one; `None` spawns nothing.
    pub vehicle_model_key: Option<u64>,
    /// The 32-bit hash of a weapon to re-equip, captured from whichever
    /// weapon is selected in your hands at the moment you click "Capture
    /// weapon" -- only the one weapon, not a full loadout or ammo count.
    /// `None` gives nothing.
    pub weapon_hash: Option<u32>,
    /// Whether the player should be made invincible before the recording
    /// plays. Unlike the fields above this can't be read back from the
    /// game -- there's no native or addon call that reports whether god
    /// mode is currently on -- so it's a plain checkbox you set by hand,
    /// not something "Capture" can discover on its own.
    pub invincible: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Macro {
    pub name: String,
    pub created_at: String,
    pub duration_ms: u64,
    pub events: Vec<TimedEvent>,
    /// Captured once via the `vicehook-plugin` companion's "Capture
    /// position" action; `None` for a scene recorded the old way, or one
    /// where the plugin wasn't running at capture time. Doesn't change
    /// `content_hash` -- it's about getting to the start of the recording,
    /// not about what the recording itself replays.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene_state: Option<SceneState>,
    /// Free text describing where the scene must start from (an in-game
    /// save, a trainer bookmark name, etc.) — shown to anyone who loads
    /// this scene so a cross-user comparison starts from the same place.
    /// `#[serde(default)]` on the whole struct keeps older `.vmacro.json`
    /// scenes (recorded before this field existed) loading fine with it
    /// left empty.
    pub starting_checkpoint: String,
    /// Third-party tools this recording depends on, e.g. a trainer used
    /// mid-recording to teleport between legs or set up weather/traffic
    /// (`"Kerosene"`). Purely informational — vicebench itself only
    /// ever replays ordinary keyboard/mouse input either way, whether
    /// that input happens to open a trainer's menu or not; this field
    /// just tells a future user (including a different person importing
    /// the scene) what else needs to be installed for it to work.
    pub requires_mods: Vec<String>,
    /// A short free-text label grouping what this scene is meant to
    /// stress — e.g. "Driving (CPU+GPU)", "Mayhem (CPU-heavy)", "Crowd
    /// (GPU-heavy)". Purely for display/grouping in Scenes and History;
    /// nothing parses it.
    pub category: String,
}

impl Default for Macro {
    fn default() -> Self {
        Self {
            name: String::new(),
            created_at: String::new(),
            duration_ms: 0,
            events: Vec::new(),
            starting_checkpoint: String::new(),
            requires_mods: Vec::new(),
            category: String::new(),
            scene_state: None,
        }
    }
}

impl Macro {
    /// A stable identity for *what this recording actually does*,
    /// independent of its name, category or metadata — two `.vmacro.json`
    /// files with the same events hash the same even if renamed; two
    /// scenes that happen to share a name (the common case for an
    /// imported "Mayhem" from someone else) hash differently the moment
    /// their actual input differs. Used to warn in Compare when runs
    /// claiming the same scene name didn't actually replay the same
    /// input, rather than silently treating them as comparable.
    pub fn content_hash(&self) -> String {
        // Hash a compact, deterministic encoding of just the timed
        // events — not the whole struct via serde_json, since field
        // order there isn't guaranteed stable across serde/serde_json
        // versions, and not including name/category/metadata, which are
        // allowed to differ (a renamed copy of the same recording should
        // still hash identically).
        let mut hasher = blake3::Hasher::new();
        for event in &self.events {
            hasher.update(&event.t_ms.to_le_bytes());
            let kind_bytes = format!("{:?}", event.kind);
            hasher.update(&(kind_bytes.len() as u32).to_le_bytes());
            hasher.update(kind_bytes.as_bytes());
        }
        hasher.finalize().to_hex().to_string()
    }

    pub fn save(&self, dir: &std::path::Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(format!("{}.vmacro.json", sanitize_filename(&self.name)));
        let text = serde_json::to_string_pretty(self)?;
        std::fs::write(path, text)?;
        Ok(())
    }

    pub fn load(path: &std::path::Path) -> Result<Self> {
        let text = std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Ok(serde_json::from_str(&text)?)
    }

    /// Every saved scene in a folder, newest first.
    pub fn list(dir: &std::path::Path) -> Vec<(std::path::PathBuf, Macro)> {
        let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
        let mut found: Vec<_> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json") && p.to_string_lossy().ends_with(".vmacro.json"))
            .filter_map(|p| Macro::load(&p).ok().map(|m| (p, m)))
            .collect();
        found.sort_by(|a, b| b.1.created_at.cmp(&a.1.created_at));
        found
    }
}

fn sanitize_filename(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

fn key_name(key: Key) -> String {
    format!("{key:?}")
}

fn button_name(button: Button) -> String {
    format!("{button:?}")
}

/// Reverses [`key_name`]. Covers every variant `rdev` 0.5 ships; a key
/// whose name no longer matches after an `rdev` upgrade is simply
/// skipped on playback rather than failing the whole macro.
fn key_from_name(name: &str) -> Option<Key> {
    use Key::*;
    Some(match name {
        "Alt" => Alt,
        "AltGr" => AltGr,
        "Backspace" => Backspace,
        "CapsLock" => CapsLock,
        "ControlLeft" => ControlLeft,
        "ControlRight" => ControlRight,
        "Delete" => Delete,
        "DownArrow" => DownArrow,
        "End" => End,
        "Escape" => Escape,
        "F1" => F1, "F2" => F2, "F3" => F3, "F4" => F4, "F5" => F5, "F6" => F6,
        "F7" => F7, "F8" => F8, "F9" => F9, "F10" => F10, "F11" => F11, "F12" => F12,
        "Home" => Home,
        "LeftArrow" => LeftArrow,
        "MetaLeft" => MetaLeft,
        "MetaRight" => MetaRight,
        "PageDown" => PageDown,
        "PageUp" => PageUp,
        "Return" => Return,
        "RightArrow" => RightArrow,
        "ShiftLeft" => ShiftLeft,
        "ShiftRight" => ShiftRight,
        "Space" => Space,
        "Tab" => Tab,
        "UpArrow" => UpArrow,
        "PrintScreen" => PrintScreen,
        "ScrollLock" => ScrollLock,
        "Pause" => Pause,
        "NumLock" => NumLock,
        "BackQuote" => BackQuote,
        "Num0" => Num0, "Num1" => Num1, "Num2" => Num2, "Num3" => Num3, "Num4" => Num4,
        "Num5" => Num5, "Num6" => Num6, "Num7" => Num7, "Num8" => Num8, "Num9" => Num9,
        "KeyA" => KeyA, "KeyB" => KeyB, "KeyC" => KeyC, "KeyD" => KeyD, "KeyE" => KeyE,
        "KeyF" => KeyF, "KeyG" => KeyG, "KeyH" => KeyH, "KeyI" => KeyI, "KeyJ" => KeyJ,
        "KeyK" => KeyK, "KeyL" => KeyL, "KeyM" => KeyM, "KeyN" => KeyN, "KeyO" => KeyO,
        "KeyP" => KeyP, "KeyQ" => KeyQ, "KeyR" => KeyR, "KeyS" => KeyS, "KeyT" => KeyT,
        "KeyU" => KeyU, "KeyV" => KeyV, "KeyW" => KeyW, "KeyX" => KeyX, "KeyY" => KeyY,
        "KeyZ" => KeyZ,
        "Minus" => Minus,
        "Equal" => Equal,
        "LeftBracket" => LeftBracket,
        "RightBracket" => RightBracket,
        "BackSlash" => BackSlash,
        "SemiColon" => SemiColon,
        "Quote" => Quote,
        "Comma" => Comma,
        "Dot" => Dot,
        "Slash" => Slash,
        "Insert" => Insert,
        "KpReturn" => KpReturn,
        "KpMinus" => KpMinus,
        "KpPlus" => KpPlus,
        "KpMultiply" => KpMultiply,
        "KpDivide" => KpDivide,
        "Kp0" => Kp0, "Kp1" => Kp1, "Kp2" => Kp2, "Kp3" => Kp3, "Kp4" => Kp4,
        "Kp5" => Kp5, "Kp6" => Kp6, "Kp7" => Kp7, "Kp8" => Kp8, "Kp9" => Kp9,
        "KpDelete" => KpDelete,
        "Function" => Function,
        _ => return None,
    })
}

fn button_from_name(name: &str) -> Option<Button> {
    Some(match name {
        "Left" => Button::Left,
        "Right" => Button::Right,
        "Middle" => Button::Middle,
        _ => return None,
    })
}

/// Shifts every event so the first one starts at t=0, dropping whatever
/// idle gap came before it (typically the second or two spent alt-tabbing
/// back into the game after clicking Start, or walking back to the
/// keyboard after the hotkey). Harmless if there's no gap; applied to
/// every recording, hotkey-triggered or manual, so both paths behave the
/// same way.
fn trim_leading_idle(events: Vec<TimedEvent>) -> Vec<TimedEvent> {
    let Some(offset) = events.first().map(|e| e.t_ms) else { return events };
    if offset == 0 {
        return events;
    }
    events.into_iter().map(|mut e| { e.t_ms -= offset; e }).collect()
}

/// Collapses any single gap between consecutive events longer than
/// `max_gap_ms` down to a fixed `COLLAPSED_GAP_MS`, re-basing every
/// later event's timestamp to follow — opt-in (see `max_gap_ms == 0`),
/// because it's a real tradeoff: a gap with no new input looks
/// identical whether you stepped away from the keyboard for ten seconds
/// or were simply holding a key down through a long straight stretch of
/// road with no steering input. Set the threshold well above your
/// longest legitimate "nothing changed" stretch, or leave it off.
const COLLAPSED_GAP_MS: u64 = 150;

fn trim_mid_idle(events: Vec<TimedEvent>, max_gap_ms: u64) -> Vec<TimedEvent> {
    if max_gap_ms == 0 || events.len() < 2 {
        return events;
    }
    let mut out = Vec::with_capacity(events.len());
    let mut shift: u64 = 0;
    let mut prev_original_t: u64 = 0;
    for (i, mut event) in events.into_iter().enumerate() {
        if i > 0 {
            let gap = event.t_ms.saturating_sub(prev_original_t);
            if gap > max_gap_ms {
                shift += gap - COLLAPSED_GAP_MS;
            }
        }
        prev_original_t = event.t_ms;
        event.t_ms = event.t_ms.saturating_sub(shift);
        out.push(event);
    }
    out
}

fn to_kind(event_type: &EventType) -> Option<MacroEventKind> {
    Some(match *event_type {
        EventType::KeyPress(k) => MacroEventKind::KeyDown(key_name(k)),
        EventType::KeyRelease(k) => MacroEventKind::KeyUp(key_name(k)),
        EventType::ButtonPress(b) => MacroEventKind::MouseDown(button_name(b)),
        EventType::ButtonRelease(b) => MacroEventKind::MouseUp(button_name(b)),
        EventType::MouseMove { x, y } => MacroEventKind::MouseMove { x, y },
        EventType::Wheel { delta_x, delta_y } => MacroEventKind::Wheel { dx: delta_x, dy: delta_y },
    })
}

fn from_kind(kind: &MacroEventKind) -> Option<EventType> {
    Some(match kind {
        MacroEventKind::KeyDown(name) => EventType::KeyPress(key_from_name(name)?),
        MacroEventKind::KeyUp(name) => EventType::KeyRelease(key_from_name(name)?),
        MacroEventKind::MouseDown(name) => EventType::ButtonPress(button_from_name(name)?),
        MacroEventKind::MouseUp(name) => EventType::ButtonRelease(button_from_name(name)?),
        MacroEventKind::MouseMove { x, y } => EventType::MouseMove { x: *x, y: *y },
        MacroEventKind::Wheel { dx, dy } => EventType::Wheel { delta_x: *dx, delta_y: *dy },
    })
}

/// Owns the one persistent global input hook for the app's lifetime, plus
/// whatever recording/playback is active right now.
pub struct Engine {
    recording: Arc<AtomicBool>,
    record_start: Arc<Mutex<Option<Instant>>>,
    buffer: Arc<Mutex<Vec<TimedEvent>>>,
    playback_stop: Arc<AtomicBool>,
    playback_active: Arc<AtomicBool>,
    listener_error: Arc<Mutex<Option<String>>>,
    /// A global key (e.g. "F10") that starts/stops recording without
    /// needing vicebench focused — so you never have to alt-tab away
    /// from the game mid-drive to hit a button. `None` disables it. The
    /// key press itself is swallowed, never recorded into the macro.
    hotkey_name: Arc<Mutex<Option<String>>>,
    hotkey_stopped: Arc<Mutex<Option<Macro>>>,
    hotkey_started: Arc<AtomicBool>,
    /// Mid-recording idle-gap threshold in milliseconds, shared with the
    /// listener thread so the hotkey-triggered stop path can apply the
    /// same trimming as the manual Stop button. `0` disables it.
    mid_idle_trim_ms: Arc<std::sync::atomic::AtomicU64>,
}

impl Engine {
    /// Starts the global listener thread immediately. Call once, at
    /// startup — a second hook on the same process is unnecessary and on
    /// some systems can misbehave.
    pub fn new() -> Self {
        let recording = Arc::new(AtomicBool::new(false));
        let record_start = Arc::new(Mutex::new(None));
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let listener_error = Arc::new(Mutex::new(None));

        let recording_cb = recording.clone();
        let record_start_cb = record_start.clone();
        let buffer_cb = buffer.clone();
        let listener_error_cb = listener_error.clone();
        let hotkey_name = Arc::new(Mutex::new(None));
        let hotkey_stopped = Arc::new(Mutex::new(None));
        let hotkey_started = Arc::new(AtomicBool::new(false));
        let mid_idle_trim_ms = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let hotkey_name_cb = hotkey_name.clone();
        let hotkey_stopped_cb = hotkey_stopped.clone();
        let hotkey_started_cb = hotkey_started.clone();
        let mid_idle_trim_ms_cb = mid_idle_trim_ms.clone();
        std::thread::Builder::new()
            .name("vicebench-input-listener".into())
            .spawn(move || {
                let callback = move |event: Event| {
                    if let EventType::KeyPress(k) = event.event_type {
                        let wants = hotkey_name_cb.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        if let Some(wants) = wants {
                            if key_name(k) == wants {
                                if recording_cb.load(Ordering::Relaxed) {
                                    recording_cb.store(false, Ordering::Relaxed);
                                    let events = std::mem::take(&mut *buffer_cb.lock().unwrap_or_else(|e| e.into_inner()));
                                    let events = trim_leading_idle(events);
                                    let events = trim_mid_idle(events, mid_idle_trim_ms_cb.load(Ordering::Relaxed));
                                    let duration_ms = events.last().map(|e| e.t_ms).unwrap_or(0);
                                    *hotkey_stopped_cb.lock().unwrap_or_else(|e| e.into_inner()) =
                                        Some(Macro { name: String::new(), created_at: chrono::Local::now().to_rfc3339(), duration_ms, events, ..Macro::default() });
                                } else {
                                    buffer_cb.lock().unwrap_or_else(|e| e.into_inner()).clear();
                                    *record_start_cb.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                                    recording_cb.store(true, Ordering::Relaxed);
                                    hotkey_started_cb.store(true, Ordering::Relaxed);
                                }
                                return;
                            }
                        }
                    }
                    if !recording_cb.load(Ordering::Relaxed) {
                        return;
                    }
                    let Some(kind) = to_kind(&event.event_type) else { return };
                    let start = { *record_start_cb.lock().unwrap_or_else(|e| e.into_inner()) };
                    let Some(start) = start else { return };
                    let t_ms = start.elapsed().as_millis() as u64;
                    buffer_cb.lock().unwrap_or_else(|e| e.into_inner()).push(TimedEvent { t_ms, kind });
                };
                if let Err(e) = rdev::listen(callback) {
                    *listener_error_cb.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(format!("input recording unavailable: {e:?} (on Windows this usually means the app needs to run once as Administrator, or another tool already holds the low-level input hook)"));
                }
            })
            .expect("failed to spawn the input listener thread");

        Self {
            recording,
            record_start,
            buffer,
            playback_stop: Arc::new(AtomicBool::new(false)),
            playback_active: Arc::new(AtomicBool::new(false)),
            listener_error,
            hotkey_name,
            hotkey_stopped,
            hotkey_started,
            mid_idle_trim_ms,
        }
    }

    /// Sets the mid-recording idle-gap threshold, in milliseconds — `0`
    /// disables it. See `trim_mid_idle`'s doc comment for the tradeoff
    /// this makes before turning it on.
    pub fn set_mid_idle_trim_ms(&self, ms: u64) {
        self.mid_idle_trim_ms.store(ms, Ordering::Relaxed);
    }

    /// Sets (or, with `None`, disables) the global start/stop hotkey.
    /// Takes a human-readable key name as used elsewhere in this module
    /// (e.g. "F10", "F6") — silently disables the hotkey if the name
    /// doesn't parse, rather than panicking on a bad config value.
    pub fn set_hotkey(&self, key_name_str: Option<&str>) {
        let resolved = key_name_str.filter(|s| !s.trim().is_empty()).and_then(|s| key_from_name(s.trim())).map(|k| key_name(k));
        *self.hotkey_name.lock().unwrap_or_else(|e| e.into_inner()) = resolved;
    }

    pub fn hotkey_label(&self) -> Option<String> {
        self.hotkey_name.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Drains a recording that the hotkey (not the Scenes tab's button)
    /// just stopped, if any — the caller treats it exactly like a
    /// manually stopped recording (name it, review it, save or discard).
    pub fn take_hotkey_stop(&self) -> Option<Macro> {
        self.hotkey_stopped.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// True once, the first time this is called after the hotkey started
    /// a recording — for a one-shot "recording started" toast.
    pub fn take_hotkey_started(&self) -> bool {
        self.hotkey_started.swap(false, Ordering::Relaxed)
    }

    pub fn listener_error(&self) -> Option<String> {
        self.listener_error.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn start_recording(&self) {
        self.buffer.lock().unwrap_or_else(|e| e.into_inner()).clear();
        *self.record_start.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        self.recording.store(true, Ordering::Relaxed);
    }

    pub fn is_recording(&self) -> bool {
        self.recording.load(Ordering::Relaxed)
    }

    pub fn recorded_event_count(&self) -> usize {
        self.buffer.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn recording_elapsed(&self) -> Duration {
        self.record_start
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .map(|s| s.elapsed())
            .unwrap_or_default()
    }

    /// Stops recording and returns the captured macro (empty name — the
    /// caller fills that in before saving).
    pub fn stop_recording(&self, name: String) -> Macro {
        self.recording.store(false, Ordering::Relaxed);
        let events = std::mem::take(&mut *self.buffer.lock().unwrap_or_else(|e| e.into_inner()));
        let events = trim_leading_idle(events);
        let events = trim_mid_idle(events, self.mid_idle_trim_ms.load(Ordering::Relaxed));
        let duration_ms = events.last().map(|e| e.t_ms).unwrap_or(0);
        Macro { name, created_at: chrono::Local::now().to_rfc3339(), duration_ms, events, ..Macro::default() }
    }

    pub fn is_playing(&self) -> bool {
        self.playback_active.load(Ordering::Relaxed)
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
    pub fn play(&self, macro_: Macro, pre_roll: Duration, loop_for: Option<Duration>, target_hwnd: Option<isize>) {
        self.playback_stop.store(false, Ordering::Relaxed);
        self.playback_active.store(true, Ordering::Relaxed);
        let stop = self.playback_stop.clone();
        let active = self.playback_active.clone();

        std::thread::Builder::new()
            .name("vicebench-input-player".into())
            .spawn(move || {
                let deadline = Instant::now() + pre_roll;
                while Instant::now() < deadline {
                    if stop.load(Ordering::Relaxed) {
                        active.store(false, Ordering::Relaxed);
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                if let Some(hwnd) = target_hwnd {
                    crate::window_util::bring_to_foreground(hwnd);
                }

                let session_start = Instant::now();
                'looping: loop {
                    let mut last_t = 0u64;
                    for event in &macro_.events {
                        if stop.load(Ordering::Relaxed) {
                            break 'looping;
                        }
                        if let Some(target) = loop_for
                            && session_start.elapsed() >= target
                        {
                            break 'looping;
                        }
                        let delta = event.t_ms.saturating_sub(last_t);
                        last_t = event.t_ms;
                        if delta > 0 {
                            sleep_interruptible(Duration::from_millis(delta), &stop);
                        }
                        if let Some(event_type) = from_kind(&event.kind) {
                            let _ = rdev::simulate(&event_type);
                        }
                    }
                    if loop_for.is_none() || macro_.events.is_empty() {
                        break;
                    }
                }
                active.store(false, Ordering::Relaxed);
            })
            .expect("failed to spawn the input player thread");
    }
}

fn sleep_interruptible(total: Duration, stop: &AtomicBool) {
    let deadline = Instant::now() + total;
    while Instant::now() < deadline {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5).min(deadline.saturating_duration_since(Instant::now())));
    }
}
