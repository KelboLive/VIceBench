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
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use rdev::{Button, Event, EventType, Key};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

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

/// `vehicle_model_key` is a 64-bit hash, but the Tauri wire deserializes
/// numbers into JavaScript's `number` (an IEEE-754 double), which only
/// represents integers up to 2^53 exactly. A key like `0x96F79E5E3405B7E9`
/// would silently lose its low bits crossing that boundary and spawn the
/// wrong vehicle, so the key crosses the wire — and is written to disk — as a
/// decimal string. Deserialization still accepts a plain integer, so
/// `.vmacro.json` scenes recorded before this change keep loading.
fn serialize_vehicle_model_key<S: Serializer>(
    key: &Option<u64>,
    ser: S,
) -> Result<S::Ok, S::Error> {
    match key {
        Some(k) => ser.serialize_str(&k.to_string()),
        None => ser.serialize_none(),
    }
}

/// Accepts either encoding of `vehicle_model_key`: a decimal string (what we
/// now write, so the 64-bit value survives JavaScript untouched) or a plain
/// integer (what older `.vmacro.json` scenes and the wire hold).
struct VehicleKeyVisitor;

impl serde::de::Visitor<'_> for VehicleKeyVisitor {
    type Value = Option<u64>;

    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a vehicle model key: a decimal string or an integer")
    }

    // New format: a decimal string, so no precision is lost in JS.
    fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
        v.trim().parse::<u64>().map(Some).map_err(E::custom)
    }

    // Old format (and any plain integer): a u64/i64 on disk or the wire.
    fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Self::Value, E> {
        Ok(Some(v))
    }

    fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Self::Value, E> {
        u64::try_from(v).map(Some).map_err(E::custom)
    }

    fn visit_none<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
        Ok(None)
    }
}

fn deserialize_vehicle_model_key<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u64>, D::Error> {
    deserializer.deserialize_any(VehicleKeyVisitor)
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
    /// A weather type id from the game's own weather list (e.g. `"am_clear"`,
    /// `"am_rain"`) -- empty leaves the current weather alone.
    pub weather: String,
    pub weather_frozen: bool,
    pub clear_wanted_level: bool,
    /// The 64-bit model key of a vehicle to spawn at (x, y, z, heading)
    /// before the recorded input plays, captured from Kerosene's own
    /// `KEROSENE_EVENT_ENTITY_SPAWNED` the moment you spawn one with its
    /// Vehicle Spawner -- not a name, since there's no reliable way to turn
    /// a model key back into one; `None` spawns nothing. Encoded as a decimal
    /// string on the wire and on disk (see [`serialize_vehicle_model_key`]) so
    /// the 64-bit value survives the trip through JavaScript untouched.
    #[serde(
        default,
        serialize_with = "serialize_vehicle_model_key",
        deserialize_with = "deserialize_vehicle_model_key"
    )]
    pub vehicle_model_key: Option<u64>,
    /// The vehicle's display name, when the scene author picked one by name.
    /// This is the authoring alternative to a captured [`Self::vehicle_model_key`]:
    /// a name-only scene leaves the key `None` and the backend resolves it
    /// through the verified catalog at apply time (see `apply_checkpoint`), so
    /// the raw key never has to cross the wire for a name-authored vehicle.
    /// `None` when the scene captured a key directly or has no vehicle.
    #[serde(default)]
    pub vehicle_name: Option<String>,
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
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
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Ok(serde_json::from_str(&text)?)
    }

    /// Every saved scene in a folder, newest first.
    pub fn list(dir: &std::path::Path) -> Vec<(std::path::PathBuf, Macro)> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut found: Vec<_> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|e| e == "json")
                    && p.to_string_lossy().ends_with(".vmacro.json")
            })
            .filter_map(|p| Macro::load(&p).ok().map(|m| (p, m)))
            .collect();
        // Sort newest first by REAL time, not by the raw RFC3339 string: two
        // scenes saved in different UTC offsets (e.g. a scene imported from
        // another person's machine) would otherwise sort by their offset text
        // instead of when they actually happened. Older scenes have an empty
        // `created_at` and fall back to the file's mtime; anything with no
        // usable timestamp sorts last.
        found.sort_by(|a, b| {
            let ta = scene_sort_time(&a.0, &a.1);
            let tb = scene_sort_time(&b.0, &b.1);
            use std::cmp::Ordering;
            match (ta, tb) {
                (Some(x), Some(y)) => y.cmp(&x),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            }
        });
        found
    }
}

/// The moment a scene was recorded, for [`Macro::list`]'s ordering: the
/// parsed `created_at` when present (so a different UTC offset still compares
/// by real time), else the file's mtime, else `None` (sorts last).
fn scene_sort_time(path: &std::path::Path, m: &Macro) -> Option<chrono::DateTime<chrono::Local>> {
    if !m.created_at.is_empty()
        && let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&m.created_at)
    {
        return Some(dt.with_timezone(&chrono::Local));
    }
    std::fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .map(chrono::DateTime::<chrono::Local>::from)
}

/// The file-name form of a scene name: anything that isn't alphanumeric,
/// `-` or `_` becomes `_`. Shared by [`Macro::save`] (so a saved scene's
/// file name always matches its name) and the rename command (so a rename
/// validates against the same rules and can't escape the scenes folder).
pub(crate) fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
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
        "F1" => F1,
        "F2" => F2,
        "F3" => F3,
        "F4" => F4,
        "F5" => F5,
        "F6" => F6,
        "F7" => F7,
        "F8" => F8,
        "F9" => F9,
        "F10" => F10,
        "F11" => F11,
        "F12" => F12,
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
        "Num0" => Num0,
        "Num1" => Num1,
        "Num2" => Num2,
        "Num3" => Num3,
        "Num4" => Num4,
        "Num5" => Num5,
        "Num6" => Num6,
        "Num7" => Num7,
        "Num8" => Num8,
        "Num9" => Num9,
        "KeyA" => KeyA,
        "KeyB" => KeyB,
        "KeyC" => KeyC,
        "KeyD" => KeyD,
        "KeyE" => KeyE,
        "KeyF" => KeyF,
        "KeyG" => KeyG,
        "KeyH" => KeyH,
        "KeyI" => KeyI,
        "KeyJ" => KeyJ,
        "KeyK" => KeyK,
        "KeyL" => KeyL,
        "KeyM" => KeyM,
        "KeyN" => KeyN,
        "KeyO" => KeyO,
        "KeyP" => KeyP,
        "KeyQ" => KeyQ,
        "KeyR" => KeyR,
        "KeyS" => KeyS,
        "KeyT" => KeyT,
        "KeyU" => KeyU,
        "KeyV" => KeyV,
        "KeyW" => KeyW,
        "KeyX" => KeyX,
        "KeyY" => KeyY,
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
        "Kp0" => Kp0,
        "Kp1" => Kp1,
        "Kp2" => Kp2,
        "Kp3" => Kp3,
        "Kp4" => Kp4,
        "Kp5" => Kp5,
        "Kp6" => Kp6,
        "Kp7" => Kp7,
        "Kp8" => Kp8,
        "Kp9" => Kp9,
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
    let Some(offset) = events.first().map(|e| e.t_ms) else {
        return events;
    };
    if offset == 0 {
        return events;
    }
    // `saturating_sub`, not plain subtraction: the recorded buffer is
    // chronological so this can't underflow today, but a hand-edited scene
    // with out-of-order `t_ms` values would panic in debug — saturating keeps
    // the same guard style as `trim_mid_idle` and `player_loop`.
    events
        .into_iter()
        .map(|mut e| {
            e.t_ms = e.t_ms.saturating_sub(offset);
            e
        })
        .collect()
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
                // `saturating_sub`, not plain subtraction: a threshold below
                // `COLLAPSED_GAP_MS` (a hand-edited config, or a value that
                // slipped past `sanitize`) can put `gap` in (max_gap_ms, 150),
                // where `gap - 150` would underflow — panic in debug (poisoning
                // the state lock), wrap to ~2⁶⁴ in release (every event
                // collapsing onto t=0). Clamping to 0 leaves such a gap alone
                // instead of corrupting the timeline.
                shift += gap.saturating_sub(COLLAPSED_GAP_MS);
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
        EventType::Wheel { delta_x, delta_y } => MacroEventKind::Wheel {
            dx: delta_x,
            dy: delta_y,
        },
    })
}

fn from_kind(kind: &MacroEventKind) -> Option<EventType> {
    Some(match kind {
        MacroEventKind::KeyDown(name) => EventType::KeyPress(key_from_name(name)?),
        MacroEventKind::KeyUp(name) => EventType::KeyRelease(key_from_name(name)?),
        MacroEventKind::MouseDown(name) => EventType::ButtonPress(button_from_name(name)?),
        MacroEventKind::MouseUp(name) => EventType::ButtonRelease(button_from_name(name)?),
        MacroEventKind::MouseMove { x, y } => EventType::MouseMove { x: *x, y: *y },
        MacroEventKind::Wheel { dx, dy } => EventType::Wheel {
            delta_x: *dx,
            delta_y: *dy,
        },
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
    /// Bumped by every `play()` call. Each player thread captures the
    /// generation it was started with and re-checks it before every
    /// injection and before its final `active` write — a thread superseded
    /// by a newer `play()` does nothing at all, so it can neither double-
    /// inject nor clobber the new thread's `active=true` (the old
    /// "stop flag reset by the new play()" race).
    playback_gen: Arc<AtomicU64>,
    listener_error: Arc<Mutex<Option<String>>>,
    /// Set when a playback's synthetic input fails to inject (see `play`), so a
    /// replay that silently drops its events surfaces instead of looking like it
    /// ran. Mirrors `listener_error`. Cleared at the start of each `play()`.
    playback_error: Arc<Mutex<Option<String>>>,
    /// A global key (e.g. "F10") that starts/stops recording without
    /// needing vicebench focused — so you never have to alt-tab away
    /// from the game mid-drive to hit a button. `None` disables it. The
    /// key press itself is swallowed, never recorded into the macro.
    hotkey_name: Arc<Mutex<Option<String>>>,
    hotkey_stopped: Arc<Mutex<Option<Macro>>>,
    hotkey_started: Arc<AtomicBool>,
    /// A second global key (e.g. "F9") that shows/hides the HUD overlay
    /// without needing vicebench focused — so the overlay can be toggled
    /// mid-drive without alt-tabbing out of the game. `None` disables it.
    /// Like the recording hotkey, the press is swallowed, never recorded
    /// into the macro. Each press bumps a counter the telemetry thread
    /// drains; one drain = one toggle, so a press pair landing inside a
    /// single poll can't double-fire the window.
    hud_hotkey_name: Arc<Mutex<Option<String>>>,
    hud_toggles: Arc<AtomicU64>,
    /// Mid-recording idle-gap threshold in milliseconds, shared with the
    /// listener thread so the hotkey-triggered stop path can apply the
    /// same trimming as the manual Stop button. `0` disables it.
    mid_idle_trim_ms: Arc<std::sync::atomic::AtomicU64>,
}

impl Engine {
    /// Starts the global listener thread immediately. Call once, at
    /// startup — a second hook on the same process is unnecessary and on
    /// some systems can misbehave. If the thread itself can't be spawned,
    /// this still returns an `Engine` (playback works fine without it) and
    /// records the failure in [`Self::listener_error`], the same channel a
    /// failed `rdev::listen` uses — see the spawn site for why it doesn't
    /// return `Result`.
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
        let hud_hotkey_name = Arc::new(Mutex::new(None));
        let hud_toggles = Arc::new(AtomicU64::new(0));
        let mid_idle_trim_ms = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let hotkey_name_cb = hotkey_name.clone();
        let hotkey_stopped_cb = hotkey_stopped.clone();
        let hotkey_started_cb = hotkey_started.clone();
        let hud_hotkey_cb = hud_hotkey_name.clone();
        let hud_toggles_cb = hud_toggles.clone();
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
                        // The HUD-toggle hotkey gets the same treatment: a
                        // matching press bumps the counter the telemetry
                        // thread drains and is swallowed, never recorded.
                        let wants_hud = hud_hotkey_cb.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        if let Some(wants) = wants_hud && key_name(k) == wants {
                            hud_toggles_cb.fetch_add(1, Ordering::Relaxed);
                            return;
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
        {
            *listener_error.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(format!("input recording unavailable: failed to spawn the input listener thread ({spawn_err})"));
        }

        Self {
            recording,
            record_start,
            buffer,
            playback_stop: Arc::new(AtomicBool::new(false)),
            playback_active: Arc::new(AtomicBool::new(false)),
            playback_gen: Arc::new(AtomicU64::new(0)),
            listener_error,
            playback_error: Arc::new(Mutex::new(None)),
            hotkey_name,
            hotkey_stopped,
            hotkey_started,
            hud_hotkey_name,
            hud_toggles,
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
        self.hotkey_started.swap(false, Ordering::Relaxed)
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

    pub fn listener_error(&self) -> Option<String> {
        self.listener_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// The last playback's injection failure, if any (see [`Self::playback_error`]).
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
        if self.recording.load(Ordering::Relaxed) {
            return false;
        }
        self.buffer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        *self.record_start.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        self.recording.store(true, Ordering::Relaxed);
        true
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
        Macro {
            name,
            created_at: chrono::Local::now().to_rfc3339(),
            duration_ms,
            events,
            ..Macro::default()
        }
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
}

/// The replay half of a player thread. `inject` is the only side effect,
/// so tests can count injections without a live game or `SendInput`.
/// Every step first checks `my_gen` against `current_gen`: a superseded
/// thread returns WITHOUT touching `active`, so a stale thread can never
/// clobber the new thread's state or inject its events.
fn player_loop(
    events: &[TimedEvent],
    loop_for: Option<Duration>,
    stop: &AtomicBool,
    my_gen: u64,
    current_gen: &AtomicU64,
    active: &AtomicBool,
    mut inject: impl FnMut(EventType),
) {
    let session_start = Instant::now();
    'looping: loop {
        // Each event's deadline is absolute against the start of this pass
        // (`pass_start + t_ms`), not an accumulated inter-event delta:
        // sleeping each gap in turn lets wake-up overshoot compound across
        // the whole macro, so a long replay drifts late against its own
        // timeline. A looping pass restarts from its own `pass_start`, so a
        // looped replay still takes the full timeline per pass.
        let pass_start = Instant::now();
        for event in events {
            if current_gen.load(Ordering::Relaxed) != my_gen {
                return;
            }
            if stop.load(Ordering::Relaxed) {
                break 'looping;
            }
            if let Some(target) = loop_for
                && session_start.elapsed() >= target
            {
                break 'looping;
            }
            match pass_start.checked_add(Duration::from_millis(event.t_ms)) {
                Some(deadline) => sleep_until(deadline, stop),
                // A `t_ms` near u64::MAX (a malformed scene file) saturates
                // past `Instant`'s range, so the deadline is unreachable:
                // wait as the old countdown did — interruptibly, so a stop
                // press still ends it.
                None => sleep_interruptible(Duration::from_millis(event.t_ms), stop),
            }
            // Re-check after the sleep: a newer `play()` that landed during
            // it must not let this event through.
            if current_gen.load(Ordering::Relaxed) != my_gen {
                return;
            }
            if let Some(event_type) = from_kind(&event.kind) {
                inject(event_type);
            }
        }
        if loop_for.is_none() || events.is_empty() {
            break;
        }
    }
    if current_gen.load(Ordering::Relaxed) == my_gen {
        active.store(false, Ordering::Relaxed);
    }
}

fn sleep_interruptible(total: Duration, stop: &AtomicBool) {
    // Countdown, not a deadline: `Instant::now() + total` panics when `total`
    // is large enough to overflow `Instant` — reachable from a malformed scene
    // file (a `t_ms` near u64::MAX makes the inter-event gap, and thus `total`
    // here, enormous). Subtracting in 5 ms chunks is panic-free for any
    // `total` and keeps the same stop responsiveness.
    let mut remaining = total;
    while !remaining.is_zero() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let chunk = Duration::from_millis(5).min(remaining);
        std::thread::sleep(chunk);
        remaining = remaining.saturating_sub(chunk);
    }
}

/// Sleeps until `deadline`, checking `stop` every 5 ms so a stop press
/// interrupts promptly. Countdowns the remaining time in 5 ms chunks rather
/// than computing `now + remaining` per iteration — that would overflow for
/// a far-future deadline. `deadline - now` below is safe because the loop
/// only runs while `now < deadline`.
fn sleep_until(deadline: Instant, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        if now >= deadline {
            return;
        }
        let chunk = Duration::from_millis(5).min(deadline - now);
        std::thread::sleep(chunk);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use super::{
        COLLAPSED_GAP_MS, Engine, Macro, MacroEventKind, SceneState, TimedEvent, button_from_name,
        key_from_name, player_loop, sanitize_filename, sleep_interruptible, sleep_until,
        trim_leading_idle, trim_mid_idle,
    };

    /// Three events that all map to a real `EventType` (so `from_kind`
    /// yields `Some` and the inject closure actually fires), all at t=0 so
    /// no interruptible sleep stretches the test out.
    fn three_events() -> Vec<TimedEvent> {
        vec![
            TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("KeyA".to_string()),
            },
            TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("KeyA".to_string()),
            },
            TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("KeyA".to_string()),
            },
        ]
    }

    /// The generation race this fix closes: a player thread superseded by a
    /// newer `play()` must stand down completely — no injection, and crucially
    /// no `active=false` write that would clobber the new thread's `active=true`.
    #[test]
    fn stale_thread_does_not_inject_and_does_not_clobber_active() {
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(2); // a newer play() already bumped it
        let active = AtomicBool::new(true); // the new thread owns it
        let count = Cell::new(0);
        player_loop(
            &three_events(),
            None,
            &stop,
            1,
            &current_gen,
            &active,
            |_| {
                count.set(count.get() + 1);
            },
        );
        assert_eq!(count.get(), 0);
        assert!(active.load(Ordering::Relaxed));
    }

    /// The happy path: a thread whose generation still matches injects every
    /// event and clears `active` when the replay ends.
    #[test]
    fn current_thread_injects_every_event_and_clears_active() {
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        let count = Cell::new(0);
        player_loop(
            &three_events(),
            None,
            &stop,
            1,
            &current_gen,
            &active,
            |_| {
                count.set(count.get() + 1);
            },
        );
        assert_eq!(count.get(), 3);
        assert!(!active.load(Ordering::Relaxed));
    }

    /// The stop flag halts injection before any event fires, and the thread
    /// still clears `active` on the way out.
    #[test]
    fn stop_flag_halts_injection() {
        let stop = AtomicBool::new(true);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        let count = Cell::new(0);
        player_loop(
            &three_events(),
            None,
            &stop,
            1,
            &current_gen,
            &active,
            |_| {
                count.set(count.get() + 1);
            },
        );
        assert_eq!(count.get(), 0);
        assert!(!active.load(Ordering::Relaxed));
    }

    /// `loop_for` bounds a looping replay: it terminates on its own (no hang)
    /// and clears `active`. The exact injection count varies with wall-clock
    /// timing, so only termination + the cleared flag are asserted.
    #[test]
    fn loop_for_target_ends_playback() {
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        let count = Cell::new(0);
        player_loop(
            &three_events(),
            Some(Duration::from_millis(10)),
            &stop,
            1,
            &current_gen,
            &active,
            |_| {
                count.set(count.get() + 1);
            },
        );
        assert!(!active.load(Ordering::Relaxed));
    }

    fn ev(t_ms: u64) -> TimedEvent {
        TimedEvent {
            t_ms,
            kind: MacroEventKind::KeyDown("KeyA".to_string()),
        }
    }

    /// A threshold below `COLLAPSED_GAP_MS` (a hand-edited config, or a value
    /// that slipped past `sanitize`) puts a gap in (max_gap_ms, 150), where
    /// plain `gap - COLLAPSED_GAP_MS` would underflow — panic in debug, wrap
    /// to ~2⁶⁴ in release. `saturating_sub` must leave such a gap alone.
    #[test]
    fn trim_mid_idle_threshold_below_collapsed_gap_does_not_underflow() {
        let events = vec![ev(0), ev(120)]; // gap 120 ∈ (100, 150)
        let out = trim_mid_idle(events, 100);
        assert_eq!(out.iter().map(|e| e.t_ms).collect::<Vec<_>>(), vec![0, 120]);
    }

    /// The normal path: a gap over the threshold collapses to
    /// `COLLAPSED_GAP_MS` and every later event shifts to follow.
    #[test]
    fn trim_mid_idle_collapses_long_gaps() {
        let events = vec![ev(0), ev(100), ev(2100)]; // gap 2000 > 500
        let out = trim_mid_idle(events, 500);
        // shift = 2000 - 150 = 1850, so 2100 → 250.
        assert_eq!(
            out.iter().map(|e| e.t_ms).collect::<Vec<_>>(),
            vec![0, 100, 250]
        );
    }

    /// `max_gap_ms == 0` is the "off" switch: events pass through untouched.
    #[test]
    fn trim_mid_idle_zero_threshold_is_a_noop() {
        let events = vec![ev(0), ev(10), ev(5000)];
        let out = trim_mid_idle(events, 0);
        assert_eq!(
            out.iter().map(|e| e.t_ms).collect::<Vec<_>>(),
            vec![0, 10, 5000]
        );
    }

    /// Sanity-check the constant the underflow guard revolves around.
    #[test]
    fn collapsed_gap_is_150ms() {
        assert_eq!(COLLAPSED_GAP_MS, 150);
    }

    /// Both `Macro::save` and the rename command derive a scene's file name
    /// through this, so nothing path-unsafe may survive: separators and dots
    /// become `_` (a traversal like `..\..\evil` can't escape the scenes
    /// folder), while letters, digits, `-` and `_` pass through untouched.
    #[test]
    fn sanitize_filename_neutralizes_path_unsafe_characters() {
        assert_eq!(sanitize_filename("Beach Patrol"), "Beach_Patrol");
        assert_eq!(sanitize_filename("race-01_final"), "race-01_final");
        assert_eq!(sanitize_filename("..\\..\\evil"), "______evil");
        assert_eq!(sanitize_filename("a/b\\c.d:e"), "a_b_c_d_e");
        assert_eq!(sanitize_filename(""), "");
    }

    /// The 64-bit `vehicle_model_key` is larger than JavaScript's safe-integer
    /// range (2^53), so it must cross the wire and the disk as a decimal string
    /// and come back as the exact same u64 — a bare number would silently drop
    /// the low bits and spawn the wrong vehicle. Older scenes stored it as a
    /// plain integer and must still load.
    #[test]
    fn vehicle_model_key_round_trips_as_a_string_and_reads_old_integers() {
        let key: u64 = 0x96F79E5E3405B7E9; // > 2^53: the case that lost precision
        let state = SceneState {
            vehicle_model_key: Some(key),
            ..Default::default()
        };
        let json = serde_json::to_string(&state).unwrap();
        assert!(
            json.contains(&format!("\"{}\"", key)),
            "key should be encoded as a decimal string, got {json}"
        );

        let back: SceneState = serde_json::from_str(&json).unwrap();
        assert_eq!(back.vehicle_model_key, Some(key));

        // Old format: a plain integer still deserializes to the same key.
        let old = format!(r#"{{"vehicle_model_key": {key}}}"#);
        let old_state: SceneState = serde_json::from_str(&old).unwrap();
        assert_eq!(old_state.vehicle_model_key, Some(key));

        // `None` encodes as null and round-trips back to `None`.
        let none_json = serde_json::to_string(&SceneState::default()).unwrap();
        assert!(
            none_json.contains("\"vehicle_model_key\":null"),
            "None should be null, got {none_json}"
        );
        assert_eq!(
            serde_json::from_str::<SceneState>(&none_json)
                .unwrap()
                .vehicle_model_key,
            None
        );
    }

    /// The name→key/button parse is total: unknown or empty names yield
    /// `None` (playback skips those events) instead of panicking, so a
    /// hand-edited or truncated scene file can't crash the player thread.
    #[test]
    fn key_and_button_name_parsing_is_total() {
        assert!(key_from_name("F10").is_some());
        assert!(key_from_name("KeyA").is_some());
        assert!(key_from_name("").is_none());
        assert!(key_from_name("DefinitelyNotAKey").is_none());
        assert!(button_from_name("Left").is_some());
        assert!(button_from_name("").is_none());
        assert!(button_from_name("DefinitelyNotAButton").is_none());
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

    /// An empty event list (a recording stopped before any input, or a
    /// stripped file) replays as an immediate no-op that still clears
    /// `active` — no panic, no hang, even with `loop_for` set.
    #[test]
    fn empty_macro_playback_terminates_immediately() {
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        player_loop(&[], None, &stop, 1, &current_gen, &active, |_| {});
        assert!(!active.load(Ordering::Relaxed));
        // With `loop_for` set the empty list must not spin forever: the
        // `events.is_empty()` guard breaks out after the first pass.
        player_loop(
            &[],
            Some(Duration::from_secs(3600)),
            &stop,
            1,
            &current_gen,
            &active,
            |_| {},
        );
        assert!(!active.load(Ordering::Relaxed));
    }

    /// Degenerate timing: every event at the same `t_ms` yields zero deltas
    /// (no sleeps), and out-of-order timestamps must saturate rather than
    /// underflow — plain subtraction panics in debug builds.
    #[test]
    fn degenerate_timing_neither_hangs_nor_underflows() {
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        let count = Cell::new(0);
        player_loop(
            &three_events(),
            None,
            &stop,
            1,
            &current_gen,
            &active,
            |_| {
                count.set(count.get() + 1);
            },
        );
        assert_eq!(count.get(), 3);

        // Descending timestamps: the old `t_ms -= offset` would underflow.
        let unsorted = vec![ev(500), ev(100)];
        let out = trim_leading_idle(unsorted);
        assert_eq!(out.iter().map(|e| e.t_ms).collect::<Vec<_>>(), vec![0, 0]);
    }

    /// A malformed scene file can carry `t_ms` values near u64::MAX, making
    /// the inter-event gap — and thus the sleep `total` — enormous. The old
    /// `Instant::now() + total` deadline panicked on overflow; the countdown
    /// sleep must survive any `total` (here: stop is set, so it returns at
    /// once — the old code panicked before ever checking stop).
    #[test]
    fn sleep_interruptible_survives_absurd_durations() {
        let stop = AtomicBool::new(true);
        sleep_interruptible(Duration::from_millis(u64::MAX), &stop);
        sleep_interruptible(Duration::ZERO, &stop);
    }

    /// `sleep_until` returns immediately for a deadline already in the past,
    /// and a set `stop` interrupts even a far-future deadline without waiting.
    #[test]
    fn sleep_until_respects_past_deadlines_and_stop() {
        let stop = AtomicBool::new(false);
        let start = Instant::now();
        sleep_until(start, &stop); // deadline already passed
        stop.store(true, Ordering::Relaxed);
        sleep_until(start + Duration::from_secs(30), &stop); // stop set: no wait
    }

    /// Loading a malformed scene file surfaces as `Err`, never a panic: a
    /// missing file, garbage JSON, and a JSON document with the wrong shape
    /// all fail cleanly (the Scenes list skips unloadable files the same way).
    #[test]
    fn malformed_scene_files_load_as_err() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.vmacro.json");
        assert!(Macro::load(&missing).is_err());

        let garbage = dir.path().join("garbage.vmacro.json");
        std::fs::write(&garbage, "{ not json at all").unwrap();
        assert!(Macro::load(&garbage).is_err());

        let wrong_shape = dir.path().join("wrong_shape.vmacro.json");
        std::fs::write(&wrong_shape, r#"{"name": 42}"#).unwrap();
        assert!(Macro::load(&wrong_shape).is_err());

        // A directory where a file is expected also fails cleanly.
        assert!(Macro::load(dir.path()).is_err());
    }
}
