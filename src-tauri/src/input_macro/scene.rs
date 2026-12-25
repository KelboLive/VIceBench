use anyhow::{Context, Result, bail};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum MacroEventKind {
    KeyDown(String),
    KeyUp(String),
    MouseMove {
        x: f64,
        y: f64,
    },
    /// Movement while the cursor was hidden: looking around (see `look.rs`).
    MouseLook {
        dx: i32,
        dy: i32,
    },
    MouseDown(String),
    MouseUp(String),
    Wheel {
        dx: i64,
        dy: i64,
    },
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
    /// The stable `source_id` of the [`crate::location_catalog::LocationRow`]
    /// this scene's (x, y) was stamped from, when it was authored by picking
    /// a catalog location rather than a live Capture Position. `None` for a
    /// position that was captured in-game (or never set) — the authoring
    /// alternative mirrors [`Self::vehicle_name`]/[`Self::weapon_name`], but
    /// this one tags the already-present x/y instead of resolving a separate
    /// field at apply time, since the catalog's own (x, y) IS what gets
    /// written here (no backend resolution step is needed to use it).
    /// Carried through so a run's outcome can promote the catalog location's
    /// own `vicebench_status` (see `crate::location_confirmations`) — never
    /// read by the apply path itself. Cleared whenever the position is
    /// re-captured by hand (`capture_position`/`capture_all`), since a fresh
    /// manual capture supersedes whatever catalog pick it may have started
    /// from.
    #[serde(default)]
    pub location_catalog_id: Option<String>,
    /// x and y were clicked on the map, so there's no height to go to: a drive
    /// starts on the nearest road, anything else on the ground there.
    #[serde(skip_serializing_if = "is_false")]
    pub from_map: bool,
    /// A weather type id from the game's own weather list (e.g. `"am_clear"`,
    /// `"am_rain"`) -- empty leaves the current weather alone.
    pub weather: String,
    pub weather_frozen: bool,
    pub clear_wanted_level: bool,
    /// A specific wanted level (0-5 stars) to apply at checkpoint time,
    /// captured from the player's actual in-game stars via "Capture Wanted
    /// Level" -- mirroring [`Self::weapon_hash`]/[`Self::vehicle_model_key`].
    /// `None` means this scene only carries the older [`Self::clear_wanted_level`]
    /// on/off toggle (every scene saved before this field existed, and any
    /// scene that never captured a specific level); `apply_scene_state` falls
    /// back to that toggle whenever this is `None`, so old scenes apply
    /// exactly as they always have. `Some(0)` is a captured "no stars" --
    /// distinct from `None` ("not captured") -- and applies the same as
    /// `clear_wanted_level: true` would.
    #[serde(default)]
    pub captured_wanted_level: Option<u8>,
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
    /// The recording began at the wheel of [`Self::vehicle_model_key`], so a
    /// run has to begin there too: the recorded keys would otherwise walk the
    /// player around. Set from what the plugin reports, never by hand.
    #[serde(skip_serializing_if = "is_false")]
    pub seated: bool,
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
    /// The weapon's display name, when the scene author picked one by name
    /// from the verified catalog. This is the authoring alternative to a
    /// captured [`Self::weapon_hash`]: a name-only scene leaves the hash
    /// `None` and the backend resolves it through the verified catalog at
    /// apply time (see `resolve_checkpoint_weapon`), so the raw hash never
    /// has to cross the wire for a name-authored weapon. A captured hash
    /// wins over an authored name. `None` when the scene captured a hash
    /// directly or has no weapon. Unique variants (a gun with a one-of-a-kind
    /// part) can't be armed by a single give -- resolving their name is a
    /// hard error that names the base weapon (see [`crate::weapon_catalog`]).
    #[serde(default)]
    pub weapon_name: Option<String>,
    /// Whether the player should be made invincible before the recording
    /// plays. Unlike the fields above this can't be read back from the
    /// game -- there's no native or addon call that reports whether god
    /// mode is currently on -- so it's a plain checkbox you set by hand,
    /// not something "Capture" can discover on its own.
    pub invincible: bool,
}

impl SceneState {
    /// Picked from the location catalog or the map and never stood on: a point
    /// with no height to go to.
    pub fn height_unknown(&self) -> bool {
        self.from_map || (self.z == 0.0 && self.location_catalog_id.is_some())
    }
}

/// The scene creator's graphical settings, captured into the scene at save
/// time so a different runner can reproduce the creator's run 1:1 — the
/// runner applies these for that one run and restores their own afterwards,
/// never keeping them. Optional and additive: a scene without this behaves
/// exactly as it always has (the runner just uses their own settings).
///
/// The values are the creator's whole settings picture — every registry
/// setting resolved to the value in effect at capture (the file's literal
/// state, or the registry's own default) — exactly what
/// [`crate::settings_ini::capture_effective`] records for a run. The
/// machine-specific paths (`settings_ini_path`/`runner_root`) are deliberately
/// NOT carried: they describe where the creator's copy lived, which is
/// meaningless on another machine.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreatorSettings {
    /// The layer this was captured on. Settings map 1:1 onto the SAME layer
    /// only; a runner on a different layer is flagged, not silently handed
    /// values that layer's registry doesn't share.
    pub runner: crate::runner::LayerId,
    /// Every registry setting (file + launch-only) resolved to the value in
    /// effect at capture. Launch-only settings (VODKA's Resolution) carry
    /// [`crate::run_record::NO_DEFAULT_TEXT`] — they're passed at launch, not
    /// written to the file.
    pub values: std::collections::BTreeMap<String, String>,
    /// Which registry interpreted the values (vendored snapshot or a runtime
    /// override), with its provenance — so a run applying these can record the
    /// same reproducibility pair a fresh capture would.
    pub registry: crate::run_record::RegistrySource,
    /// When captured (RFC3339 local time).
    pub captured_at: String,
}

/// The settings of a layer this VIceBench doesn't know are no use to it. The
/// scene itself still is.
fn settings_of_a_known_layer<'de, D: serde::Deserializer<'de>>(
    from: D,
) -> Result<Option<CreatorSettings>, D::Error> {
    let settings = Option::<serde_json::Value>::deserialize(from)?;
    Ok(settings.and_then(|settings| serde_json::from_value(settings).ok()))
}

impl CreatorSettings {
    /// Builds the scene-carried settings from a fresh [`EffectiveSettings`]
    /// capture taken under `runner`, stamping `captured_at`. The machine-specific
    /// paths (`settings_ini_path`/`runner_root`) are dropped — they describe
    /// where the creator's copy lived, which is meaningless on another machine
    /// (see the struct docs). Pure: no I/O, no global state, so tests drive it
    /// directly.
    pub fn from_effective(
        runner: crate::runner::LayerId,
        effective: crate::run_record::EffectiveSettings,
        captured_at: String,
    ) -> Self {
        Self {
            runner,
            values: effective.values,
            registry: effective.registry,
            captured_at,
        }
    }
}

/// A world-space position sampled during a recording: where the player
/// actually was, and when. Purely metadata on the pure-input path — the replay
/// uses the timed [`Macro::events`], never these — so they feed the route's
/// shape (fingerprint, map visualization) and let a future closed-loop drive
/// (Phase 3b) steer along the same path. Coarse on purpose: positions come from
/// the companion plugin's ~4 Hz file protocol, so these mark the route's shape,
/// not a high-resolution track.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Waypoint {
    /// Milliseconds from the start of the recording at which this position was
    /// sampled. `0` for a generator-authored path, which has no recording time.
    pub t_ms: u64,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// Player heading in radians, matching [`SceneState::heading`].
    pub heading: f32,
}

/// One stop in a freecam flythrough: a position plus where the camera looks
/// from it. Unlike [`Waypoint`] (metadata about a route's *shape*, never
/// itself replayed), this list IS the replayed payload for a freecam scene --
/// at playback the camera is driven from stop to stop in order, easing
/// smoothly between them (see `vicehook_plugin::freecam_set`'s own per-frame
/// interpolation), with no path-planning or spline math exposed to whoever
/// authors it.
///
/// Authoring one is meant to need nothing but walking (or driving, or flying
/// with any existing noclip/freecam) to a spot and pressing "Add camera
/// waypoint" -- exactly the same button and the same `get_position` call the
/// Scenes tab's existing "Capture position" already uses, so a freecam scene
/// is just a short, readable, ordered list of stops, the same mental model as
/// a scout route's waypoints.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct CamWaypoint {
    /// Milliseconds from the start of the recording at which this stop was
    /// captured. Two adjacent stops' time gap becomes how long the camera
    /// takes to travel and linger between them at playback -- so pausing a
    /// moment before capturing the next stop is how dwell time gets
    /// authored, with no separate "duration" field to fill in. `0` for a
    /// generator-authored stop, which has no recording time of its own; a
    /// generator fills in its own even spacing instead.
    pub t_ms: u64,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// Metres above the ground this stop is meant to be, when it was put on
    /// the map and nobody has measured the ground there yet. `z` means nothing
    /// until then (see [`crate::ground_survey`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub above_ground: Option<f32>,
    /// Degrees, where the camera looks up (+) or down (-) from level.
    /// Defaults to `0.0` (level) -- most captured stops want this, since the
    /// player ped has no meaningful "pitch" of its own to capture it from.
    #[serde(default)]
    pub pitch: f32,
    /// Degrees, matching the plugin's `freecam_set`/`freecam_start` (not
    /// radians like [`Waypoint::heading`] -- camera yaw and player heading
    /// are tracked in different units on the two existing paths already,
    /// `vicehook_plugin::get_position`'s `heading` being radians while the
    /// native camera natives take degrees, so this keeps each field in the
    /// unit its own consumer expects rather than silently converting).
    pub yaw: f32,
    /// An explicit override for this stop's own leg duration — how long the
    /// camera takes to glide in from the previous stop, in ms. `None` means
    /// "use the default even spacing" (the only behavior this app had before
    /// per-leg timing existed), so every already-captured scene keeps
    /// playing back exactly as it always has. Set via the waypoint editor's
    /// duration field or the in-game leg-nudge hotkeys; because it lives on
    /// the stop itself, it travels along with it through any later
    /// remove/reorder — `renumber_cam_waypoints` is what folds it into the
    /// authoritative absolute [`Self::t_ms`] schedule whenever the list
    /// changes. Meaningless (and never set) on the first stop, which has no
    /// leg of its own — the camera starts there directly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub leg_ms_override: Option<u64>,
    /// An optional display name for this stop, set via the waypoint editor's
    /// inline label field. `None` means "unlabeled" — the editor shows "Stop
    /// N" in its place, exactly as before this field existed.
    /// `#[serde(default)]` so every scene saved before this field existed
    /// loads with `None` rather than failing to parse. Display-only: it
    /// doesn't affect playback, so (like `t_ms`'s derivation and unlike
    /// `x`/`y`/`z`/`pitch`/`yaw`) it's deliberately excluded from
    /// [`Macro::content_hash`] — renaming a stop shouldn't register as a
    /// "different" scene for whatever gates on that hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Degrees the camera leans to the right, as a drone does in a turn.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub roll: f32,
    /// What the camera keeps in the middle on its way here and past it,
    /// instead of looking along `pitch` and `yaw`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub looks_at: Option<CamTarget>,
}

/// A place a camera watches ([`CamWaypoint::looks_at`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CamTarget {
    pub x: f32,
    pub y: f32,
    /// `None` until somebody has measured the ground there (see
    /// [`crate::ground_survey`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<f32>,
}

fn is_zero(v: &f32) -> bool {
    *v == 0.0
}

/// How the game's driver takes a route (`kStyles` in
/// `vicehook-plugin/auto_drive.h`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriveStyle {
    /// Keeps to its lane and stops at red lights: the most repeatable.
    #[default]
    Calm,
    /// Goes around traffic and runs red lights.
    Fast,
    /// Cuts through anywhere, as fast as it can.
    Getaway,
}

impl DriveStyle {
    fn is_calm(&self) -> bool {
        *self == Self::Calm
    }

    /// The game's own flags for it.
    pub fn flags(self) -> i32 {
        match self {
            Self::Calm => 786_603,
            Self::Fast => 786_468,
            Self::Getaway => 1_074_528_293 | 256 | 512 | 2_097_152,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Macro {
    pub name: String,
    pub created_at: String,
    pub duration_ms: u64,
    pub events: Vec<TimedEvent>,
    /// The creator's graphical settings, captured automatically at save so a
    /// different runner can reproduce the creator's run 1:1 (see
    /// [`CreatorSettings`]). `None` for a scene recorded before this field
    /// existed, or one saved with no layer in effect — the struct-level
    /// `#[serde(default)]` keeps older `.vmacro.json` scenes loading with it
    /// `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(deserialize_with = "settings_of_a_known_layer")]
    pub creator_settings: Option<CreatorSettings>,
    /// The layer this scene was recorded on, captured at save time so Start
    /// can launch that same layer for consistency between benchmarks (the
    /// scene dictates the layer, even when it isn't the active runner pick).
    /// Recorded independently of [`Self::creator_settings`] — the settings
    /// capture is best-effort and can fail, but the layer in effect is always
    /// known. `None` for a scene saved before this field existed, one saved
    /// with no layer in effect, or an imported scene — the struct-level
    /// `#[serde(default)]` keeps older `.vmacro.json` scenes loading with it
    /// `None`. Doesn't change [`Self::content_hash`] (it hashes only the timed
    /// events), same rule as [`Self::creator_settings`].
    #[serde(deserialize_with = "crate::runner::known_layer")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_on: Option<crate::runner::LayerId>,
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
    /// Marks this scene as one of the reference benchmark scenes, so the
    /// reference suite runs it regardless of the exact name it was saved
    /// under. Stamped automatically when a recording is saved from a selected
    /// template (`apply_selected_template`) or installed from the reference
    /// pack (`install_reference_pack`); `false` for everything else. The
    /// suite still accepts a scene whose name matches a template exactly, so
    /// scenes recorded before this field existed keep working. Not part of
    /// `content_hash` (it's metadata about intent, not about the input).
    #[serde(default, skip_serializing_if = "is_false")]
    pub reference: bool,
    /// World-space positions sampled during a recording (see [`Waypoint`]).
    /// Empty when the position plugin isn't installed — the sampler runs
    /// automatically on every recording once the plugin dir is set, filling
    /// these as metadata about the route's shape. They don't change
    /// [`Self::content_hash`] (which hashes only the timed events) — same rule
    /// as [`Self::scene_state`]: they describe the route, not the input that
    /// gets replayed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waypoints: Vec<Waypoint>,
    /// The flythrough for a freecam scene: an ordered list of camera stops,
    /// in playback order (see [`CamWaypoint`]). Empty for every scene that
    /// isn't a freecam flythrough. Unlike [`Self::waypoints`], this field IS
    /// part of what gets replayed, so it's included in [`Self::content_hash`]
    /// -- but only when non-empty, so every already-persisted
    /// `scene_macro_hash`/`scene_fingerprint` for every non-freecam scene
    /// that predates this field keeps hashing exactly as it always has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cam_waypoints: Vec<CamWaypoint>,
    /// Overrides `AppConfig::freecam_ease` for this one scene's Fly
    /// playback — `None` means "use the app-wide default." Set at save time
    /// from the Scenes tab's save form; empty for every scene that isn't a
    /// freecam flythrough, and for a freecam flythrough that hasn't set a
    /// custom feel. Not part of [`Self::content_hash`] — it's a playback-feel
    /// setting, not part of the recorded path, same reasoning as
    /// [`Self::scene_state`] above.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cam_ease_override: Option<f32>,
    /// The camera flies through its stops like a drone, with no corners and a
    /// gentle start and finish, instead of straight from one to the next.
    /// Only for scenes made since it could: it's another path, so an older
    /// scene's results would no longer compare with its new ones.
    #[serde(default, skip_serializing_if = "is_false")]
    pub cam_smooth: bool,
    /// The route is walked, not driven.
    #[serde(default, skip_serializing_if = "is_false")]
    pub on_foot: bool,
    #[serde(default, skip_serializing_if = "DriveStyle::is_calm")]
    pub drive_style: DriveStyle,
    /// The model being driven when the recording began, for
    /// [`Self::stamp_starting_position`].
    #[serde(skip)]
    pub start_vehicle: Option<u64>,
    /// Came from someone else's file. Only then does a run borrow
    /// [`Self::creator_settings`]: a scene of your own runs under whatever
    /// settings you have now, or comparing settings would be impossible.
    #[serde(default, skip_serializing_if = "is_false")]
    pub imported: bool,
    /// Memoizes [`Self::content_hash`] — `commands.rs`'s `snapshot()` calls
    /// it for every scene on every single command dispatch (A/B fairness and
    /// the Compare view read it), so recomputing the blake3 hash of the
    /// whole event list each time is wasted work the moment a scene is more
    /// than trivially long. Never serialized: a freshly loaded/constructed
    /// `Macro` always starts with this empty, and nothing mutates `events`
    /// in place on an existing instance (every edit path builds a fresh
    /// `Macro`), so there's no staleness to invalidate.
    #[serde(skip)]
    pub content_hash_cache: std::cell::OnceCell<String>,
    /// Memoizes [`Self::scene_fingerprint`] — same discipline as
    /// [`Self::content_hash_cache`]: never serialized, always empty on a
    /// freshly loaded/constructed `Macro`, and nothing mutates the hashed
    /// parts in place on an existing instance.
    #[serde(skip)]
    pub fingerprint_cache: std::cell::OnceCell<String>,
}

/// `skip_serializing_if` helper for [`Macro::reference`]: keeps
/// `"reference": false` out of scene files that aren't reference scenes (the
/// common case), so the field only appears in the JSON once it's actually set.
fn is_false(b: &bool) -> bool {
    !*b
}

/// Length-prefixed string into the fingerprint hasher: the prefix keeps two
/// adjacent strings from sliding into each other's bytes ("ab" + "c" can't
/// hash like "a" + "bc").
fn hash_str(hasher: &mut blake3::Hasher, s: &str) {
    hasher.update(&(s.len() as u64).to_le_bytes());
    hasher.update(s.as_bytes());
}

/// Tagged optional string into the fingerprint hasher: `None` and `Some("")`
/// must not hash the same, so the tag goes in first.
fn hash_opt_str(hasher: &mut blake3::Hasher, s: Option<&str>) {
    match s {
        None => {
            hasher.update(&[0u8]);
        }
        Some(s) => {
            hasher.update(&[1u8]);
            hash_str(hasher, s);
        }
    }
}

impl Macro {
    /// How long one pass takes: the recording, or the flight, or the route as
    /// it was driven.
    pub fn length_ms(&self) -> u64 {
        if self.duration_ms > 0 {
            return self.duration_ms;
        }
        let flight = self.cam_waypoints.last().map(|w| w.t_ms);
        let route = self.waypoints.last().map(|w| w.t_ms);
        flight.or(route).unwrap_or(0)
    }

    /// A flight planned on the map whose heights haven't been measured yet.
    pub fn needs_heights(&self) -> bool {
        self.cam_waypoints.iter().any(|w| w.above_ground.is_some())
    }

    /// Whether anything has to be put in place in the game before this scene
    /// means anything: a captured start, or one described in words.
    pub fn needs_setup(&self) -> bool {
        self.scene_state.is_some() || !self.starting_checkpoint.trim().is_empty()
    }

    /// Stamps the recording's starting position from the position sampler's
    /// first waypoint, so a fresh recording carries where the player actually began
    /// without a manual "Capture position" step. Fills the position
    /// (x/y/z/heading) and the vehicle being driven, if any — weather and
    /// weapon stay at their defaults —
    /// and only when the macro has no start state yet and the sampler produced
    /// at least one sample. A no-op otherwise: with no plugin dir there are no
    /// waypoints, so the recording simply stays position-less, exactly as before.
    /// Doesn't touch [`Self::content_hash`] (it hashes only the timed events);
    /// it does change [`Self::scene_fingerprint`], which is why this runs only
    /// at stop time on a freshly recorded macro, never on an existing scene.
    pub fn stamp_starting_position(&mut self) {
        if self.scene_state.is_some() {
            return;
        }
        let Some(first) = self.waypoints.first() else {
            return;
        };
        self.scene_state = Some(SceneState {
            x: first.x,
            y: first.y,
            z: first.z,
            heading: first.heading,
            vehicle_model_key: self.start_vehicle,
            seated: self.start_vehicle.is_some(),
            ..SceneState::default()
        });
    }

    /// A stable identity for *what this recording actually does*,
    /// independent of its name, category or metadata — two `.vmacro.json`
    /// files with the same events hash the same even if renamed; two
    /// scenes that happen to share a name (the common case for an
    /// imported "Mayhem" from someone else) hash differently the moment
    /// their actual input differs. Used to warn in Compare when runs
    /// claiming the same scene name didn't actually replay the same
    /// input, rather than silently treating them as comparable.
    pub fn content_hash(&self) -> String {
        self.content_hash_cache
            .get_or_init(|| {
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
                // `cam_waypoints` is the replayed payload for a freecam
                // scene (see its own doc comment) the same way `events` is
                // for an ordinary one, so it belongs in this hash too — but
                // only appended when non-empty, so a scene with none (every
                // scene recorded before this field existed, and every
                // non-freecam scene from now on) hashes byte-for-byte
                // identically to what this function already produced,
                // keeping every already-persisted `scene_macro_hash` valid.
                if !self.cam_waypoints.is_empty() {
                    for stop in &self.cam_waypoints {
                        hasher.update(&stop.t_ms.to_le_bytes());
                        hasher.update(&stop.x.to_le_bytes());
                        hasher.update(&stop.y.to_le_bytes());
                        hasher.update(&stop.z.to_le_bytes());
                        hasher.update(&stop.pitch.to_le_bytes());
                        hasher.update(&stop.yaw.to_le_bytes());
                        // Only when used, so older scenes keep their identity.
                        if stop.roll != 0.0 {
                            hasher.update(b"roll");
                            hasher.update(&stop.roll.to_le_bytes());
                        }
                        if let Some(at) = &stop.looks_at {
                            hasher.update(b"looks at");
                            for f in [at.x, at.y, at.z.unwrap_or(0.0)] {
                                hasher.update(&f.to_le_bytes());
                            }
                        }
                    }
                    if self.cam_smooth {
                        hasher.update(b"smooth");
                    }
                }
                hasher.finalize().to_hex().to_string()
            })
            .clone()
    }

    /// The full comparability identity for *what this scene is*: the timed
    /// input (composed from [`Self::content_hash`]) PLUS the start state
    /// ([`Self::scene_state`]), the free-text start description
    /// ([`Self::starting_checkpoint`]) and the route shape
    /// ([`Self::waypoints`]).
    ///
    /// Where [`Self::content_hash`] only answers "did the same input get
    /// replayed", this answers "is this the same scene to benchmark": two
    /// scenes with identical input but a different checkpoint, weather,
    /// vehicle or route are NOT comparable, even though their content hashes
    /// match. That's the gate A/B eligibility, the regression watch and
    /// repeatability grouping compare on (see
    /// [`crate::run_record::scene_identities_match`]).
    ///
    /// Deliberately EXCLUDED, same as [`Self::content_hash`]: name, category,
    /// `created_at`, `reference` (metadata that may differ), `created_on` and
    /// `creator_settings` — the latter carries a capture timestamp, so
    /// including it would make two identical re-saves of the same scene hash
    /// differently. The encoding is explicit (not serde_json) for the same
    /// reason [`Self::content_hash`] avoids it: field order there isn't
    /// guaranteed stable across serde/serde_json versions, and run records
    /// persist fingerprints across app versions.
    pub fn scene_fingerprint(&self) -> String {
        self.fingerprint_cache
            .get_or_init(|| {
                let mut hasher = blake3::Hasher::new();
                // Domain separation: a fingerprint must never collide with a
                // content hash (same bytes, different meaning).
                hasher.update(b"vicebench-scene-fingerprint-v1");
                // The input identity, composed from content_hash so the two
                // can never disagree about what the input is.
                hasher.update(self.content_hash().as_bytes());
                // Start state: present vs absent is itself a difference.
                match &self.scene_state {
                    None => {
                        hasher.update(&[0u8]);
                    }
                    Some(s) => {
                        hasher.update(&[1u8]);
                        for f in [s.x, s.y, s.z, s.heading] {
                            hasher.update(&f.to_bits().to_le_bytes());
                        }
                        hash_str(&mut hasher, &s.weather);
                        hasher.update(&[s.weather_frozen as u8, s.clear_wanted_level as u8]);
                        match s.captured_wanted_level {
                            None => {
                                hasher.update(&[0u8]);
                            }
                            Some(level) => {
                                hasher.update(&[1u8, level]);
                            }
                        }
                        match s.vehicle_model_key {
                            None => {
                                hasher.update(&[0u8]);
                            }
                            Some(k) => {
                                hasher.update(&[1u8]);
                                hasher.update(&k.to_le_bytes());
                            }
                        }
                        hash_opt_str(&mut hasher, s.vehicle_name.as_deref());
                        match s.weapon_hash {
                            None => {
                                hasher.update(&[0u8]);
                            }
                            Some(h) => {
                                hasher.update(&[1u8]);
                                hasher.update(&h.to_le_bytes());
                            }
                        }
                        hash_opt_str(&mut hasher, s.weapon_name.as_deref());
                        hasher.update(&[s.invincible as u8]);
                        // Only when set, so older scenes keep their identity.
                        if s.seated {
                            hasher.update(b"seated");
                        }
                        if s.from_map {
                            hasher.update(b"from map");
                        }
                    }
                }
                // Free-text start description (an in-game save, a trainer
                // bookmark name) — part of what makes the start state match.
                hash_str(&mut hasher, &self.starting_checkpoint);
                // Route shape: every waypoint, in order.
                hasher.update(&(self.waypoints.len() as u64).to_le_bytes());
                for wp in &self.waypoints {
                    hasher.update(&wp.t_ms.to_le_bytes());
                    for f in [wp.x, wp.y, wp.z, wp.heading] {
                        hasher.update(&f.to_bits().to_le_bytes());
                    }
                }
                if self.on_foot {
                    hasher.update(b"on foot");
                }
                if !self.drive_style.is_calm() {
                    hasher.update(b"driven");
                    hasher.update(&self.drive_style.flags().to_le_bytes());
                }
                hasher.finalize().to_hex().to_string()
            })
            .clone()
    }

    /// The layer this scene was recorded on, if it carries one: [`Self::created_on`]
    /// when present, else the layer its [`Self::creator_settings`] picture was
    /// captured on (scenes saved before `created_on` existed still know their
    /// layer through the picture). `None` when the scene carries no layer
    /// signal at all — the caller then falls back to the active runner.
    pub fn layer(&self) -> Option<crate::runner::LayerId> {
        self.created_on
            .or_else(|| self.creator_settings.as_ref().map(|c| c.runner))
    }

    pub fn save(&self, dir: &std::path::Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let filename = sanitize_filename(&self.name);
        // Mirrors `run_record::validate_run_id`'s reserved-name check: a
        // name that sanitizes to e.g. "CON" would produce "CON.vmacro.json",
        // which Windows treats as the CON device regardless of extension —
        // the file could never actually be created.
        if crate::run_record::is_reserved_device_name(&filename) {
            bail!(
                "scene name \"{}\" isn't allowed (it's a reserved Windows device name) — pick another name",
                self.name
            );
        }
        let path = dir.join(format!("{filename}.vmacro.json"));
        // Two differently-named scenes can sanitize to the same filename
        // (e.g. "race 1" and "race_1" both become "race_1") — without this
        // check the second save would silently overwrite the first's file.
        // Saving under the SAME name again (a re-record or edit) is still
        // allowed. A file that exists but can't be parsed is refused too:
        // its name can't be checked, so overwriting it would silently
        // destroy whatever it holds (mirrors the command-level guard in
        // `crate::commands::scenes`). A missing file is not a collision —
        // the first save lands there.
        if path.exists() {
            match Macro::load(&path) {
                Ok(existing) if existing.name == self.name => {}
                Ok(existing) => bail!(
                    "scene name \"{}\" sanitizes to the same file as the existing scene \"{}\" — rename one of them",
                    self.name,
                    existing.name
                ),
                Err(e) => bail!(
                    "scene name \"{}\" sanitizes to an existing file that can't be read ({e:#}) — pick a different name or delete the file",
                    self.name
                ),
            }
        }
        let text = serde_json::to_string_pretty(self)?;
        crate::store_util::write_atomic(&path, text.as_bytes())?;
        Ok(())
    }

    pub fn load(path: &std::path::Path) -> Result<Self> {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Ok(serde_json::from_str(&text)?)
    }

    /// Every saved scene in a folder, newest first.
    pub fn list(dir: &std::path::Path) -> Vec<(std::path::PathBuf, Macro)> {
        Self::list_with_skipped(dir).0
    }

    /// Like [`Self::list`], but also reports how many scene files were
    /// skipped because they're missing, unreadable, or unparseable. Each
    /// skip is announced on stderr — the app's diagnostic channel — so a
    /// corrupt scene never vanishes from the Scenes tab without a trace.
    /// Files that aren't `.vmacro.json` aren't scene candidates and don't
    /// count as skips. The count lets a caller (or a test) see how many
    /// entries were dropped.
    fn list_with_skipped(dir: &std::path::Path) -> (Vec<(std::path::PathBuf, Macro)>, usize) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return (Vec::new(), 0);
        };
        let mut found: Vec<(std::path::PathBuf, Macro)> = Vec::new();
        let mut skipped = 0usize;
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) => {
                    skipped += 1;
                    eprintln!(
                        "scenes: skipping an unreadable entry under {}: {e}",
                        dir.display()
                    );
                    continue;
                }
            };
            let path = entry.path();
            let is_scene_file = path.extension().is_some_and(|e| e == "json")
                && path.to_string_lossy().ends_with(".vmacro.json");
            if !is_scene_file {
                continue;
            }
            match Macro::load(&path) {
                Ok(m) => found.push((path, m)),
                Err(e) => {
                    skipped += 1;
                    eprintln!("scenes: skipping {}: {e:#}", path.display());
                }
            }
        }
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
        (found, skipped)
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::collections::BTreeMap;

    use super::{
        CamWaypoint, CreatorSettings, Macro, MacroEventKind, SceneState, TimedEvent, Waypoint,
        sanitize_filename,
    };
    use crate::run_record::{RegistryKind, RegistrySource};
    use crate::runner::LayerId;

    /// A scene named after a Windows reserved device name would sanitize to
    /// e.g. "CON.vmacro.json" -- a file Windows can never actually create,
    /// regardless of extension -- so `save` must reject it up front instead
    /// of failing confusingly deep inside `std::fs::write`.
    #[test]
    fn save_rejects_a_reserved_device_name() {
        let dir = tempfile::tempdir().unwrap();
        let scene = Macro {
            name: "CON".to_string(),
            ..Macro::default()
        };
        let err = scene.save(dir.path()).unwrap_err().to_string();
        assert!(
            err.contains("reserved"),
            "expected a reserved-device-name error, got: {err}"
        );
        assert!(!dir.path().join("CON.vmacro.json").exists());
    }

    /// Two differently-named scenes that sanitize to the same filename
    /// (spaces vs. underscores) must not silently overwrite each other --
    /// the second save is rejected instead.
    #[test]
    fn save_rejects_a_filename_collision_from_a_different_name() {
        let dir = tempfile::tempdir().unwrap();
        let first = Macro {
            name: "race 1".to_string(),
            ..Macro::default()
        };
        first.save(dir.path()).unwrap();

        let second = Macro {
            name: "race_1".to_string(),
            ..Macro::default()
        };
        let err = second.save(dir.path()).unwrap_err().to_string();
        assert!(
            err.contains("sanitizes to the same file"),
            "expected a collision error, got: {err}"
        );

        // The first scene's file must be untouched -- still "race 1", not
        // silently overwritten by the second save attempt.
        let on_disk = Macro::load(&dir.path().join("race_1.vmacro.json")).unwrap();
        assert_eq!(on_disk.name, "race 1");
    }

    /// A file that exists at the target path but can't be parsed must be
    /// refused, not silently overwritten -- its name can't be checked, so
    /// saving over it would destroy whatever it holds. Before this the
    /// collision guard passed on an unparseable file and the save clobbered it.
    #[test]
    fn save_refuses_a_target_file_that_cant_be_parsed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("race_1.vmacro.json"), b"{not json").unwrap();

        let scene = Macro {
            name: "race 1".to_string(),
            ..Macro::default()
        };
        let err = scene.save(dir.path()).unwrap_err().to_string();
        assert!(
            err.contains("can't be read"),
            "expected a corrupt-file refusal, got: {err}"
        );
        // The corrupt file is untouched.
        assert_eq!(
            std::fs::read_to_string(dir.path().join("race_1.vmacro.json")).unwrap(),
            "{not json"
        );
    }

    /// Re-saving a scene under its own (unchanged) name is still allowed --
    /// the collision check must only reject a DIFFERENT name landing on the
    /// same sanitized file.
    #[test]
    fn save_allows_resaving_the_same_scene() {
        let dir = tempfile::tempdir().unwrap();
        let mut scene = Macro {
            name: "race 1".to_string(),
            duration_ms: 1000,
            ..Macro::default()
        };
        scene.save(dir.path()).unwrap();
        scene.duration_ms = 2000;
        scene.save(dir.path()).unwrap();

        let on_disk = Macro::load(&dir.path().join("race_1.vmacro.json")).unwrap();
        assert_eq!(on_disk.duration_ms, 2000);
    }

    /// `save` goes through `store_util::write_atomic`, so a successful save
    /// never leaves a `.tmp` sibling behind.
    #[test]
    fn save_leaves_no_temp_file_behind() {
        let dir = tempfile::tempdir().unwrap();
        let scene = Macro {
            name: "race 1".to_string(),
            ..Macro::default()
        };
        scene.save(dir.path()).unwrap();
        assert!(!dir.path().join("race_1.vmacro.json.tmp").exists());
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

    /// A scene saved before `captured_wanted_level` existed has no such key
    /// at all — `#[serde(default)]` on the struct must still load it, with the
    /// field defaulting to `None` (not captured), so the scene applies exactly
    /// as it always did (via the older `clear_wanted_level` toggle alone).
    #[test]
    fn old_scene_without_captured_wanted_level_still_loads() {
        let old = r#"{"x": 1.0, "y": 2.0, "z": 3.0, "heading": 0.0, "clear_wanted_level": true}"#;
        let state: SceneState = serde_json::from_str(old).unwrap();
        assert_eq!(state.captured_wanted_level, None);
        assert!(state.clear_wanted_level);
    }

    /// Two scenes differing only in their captured wanted level must not
    /// collide on the same fingerprint — this is the one place the field is
    /// hashed, so a hand-rolled fingerprint is the only way it would be missed.
    #[test]
    fn captured_wanted_level_changes_the_scene_fingerprint() {
        let base = Macro {
            scene_state: Some(SceneState {
                captured_wanted_level: Some(2),
                ..Default::default()
            }),
            ..Macro::default()
        };
        let different = Macro {
            scene_state: Some(SceneState {
                captured_wanted_level: Some(3),
                ..Default::default()
            }),
            ..Macro::default()
        };
        assert_ne!(base.scene_fingerprint(), different.scene_fingerprint());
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

    /// Scout waypoints must survive a serde round-trip intact, and a scene saved
    /// before the field existed (no `waypoints` key at all) must still load with
    /// it empty — the struct-level `#[serde(default)]` is what makes that safe.
    #[test]
    fn waypoints_round_trip_and_default_empty_for_old_scenes() {
        let scene = Macro {
            name: "Scout Route".to_string(),
            waypoints: vec![
                Waypoint {
                    t_ms: 0,
                    x: 100.5,
                    y: -200.25,
                    z: 30.0,
                    heading: 2.5,
                },
                Waypoint {
                    t_ms: 250,
                    x: 101.0,
                    y: -201.0,
                    z: 30.0,
                    heading: 1.6,
                },
            ],
            ..Macro::default()
        };

        let json = serde_json::to_string(&scene).unwrap();
        let back: Macro = serde_json::from_str(&json).unwrap();
        assert_eq!(back.waypoints.len(), 2);
        assert_eq!(back.waypoints[1].t_ms, 250);
        assert_eq!(back.waypoints[0].x, 100.5);
        assert_eq!(back.waypoints[0].heading, 2.5);

        // An old scene file with no `waypoints` key loads with it empty.
        let old = r#"{"name":"Legacy","created_at":"","duration_ms":0,"events":[]}"#;
        let legacy: Macro = serde_json::from_str(old).unwrap();
        assert!(legacy.waypoints.is_empty());

        // An empty waypoint list is omitted from the JSON (skip_serializing_if),
        // so ordinary scenes don't grow a `"waypoints": []` field.
        let plain = serde_json::to_string(&Macro::default()).unwrap();
        assert!(!plain.contains("waypoints"));
    }

    /// Waypoints describe the route's shape, not the input that gets replayed, so
    /// they must NOT change `content_hash` — same rule as `scene_state`. Two
    /// scenes with identical events but different waypoints hash identically.
    #[test]
    fn waypoints_do_not_change_content_hash() {
        let events = vec![TimedEvent {
            t_ms: 100,
            kind: MacroEventKind::KeyDown("W".to_string()),
        }];
        let without = Macro {
            name: "Route".to_string(),
            events: events.clone(),
            ..Macro::default()
        };
        let with = Macro {
            name: "Route".to_string(),
            events,
            waypoints: vec![Waypoint {
                t_ms: 0,
                x: 1.0,
                y: 2.0,
                z: 3.0,
                heading: 0.0,
            }],
            ..Macro::default()
        };
        assert_eq!(without.content_hash(), with.content_hash());
    }

    /// A camera stop's `label` is display-only metadata (see its own doc
    /// comment) — renaming a stop must not register as a "different" scene
    /// for whatever `content_hash` gates, same rule as `creator_settings` and
    /// `created_on` above.
    #[test]
    fn cam_waypoint_label_does_not_change_content_hash() {
        let stop = CamWaypoint {
            above_ground: None,
            t_ms: 0,
            x: 1.0,
            y: 2.0,
            z: 3.0,
            pitch: 0.0,
            yaw: 0.0,
            leg_ms_override: None,
            label: None,
            ..CamWaypoint::default()
        };
        let unlabeled = Macro {
            name: "Flythrough".to_string(),
            cam_waypoints: vec![stop.clone()],
            ..Macro::default()
        };
        let labeled = Macro {
            name: "Flythrough".to_string(),
            cam_waypoints: vec![CamWaypoint {
                label: Some("Rooftop".to_string()),
                ..stop
            }],
            ..Macro::default()
        };
        assert_eq!(unlabeled.content_hash(), labeled.content_hash());
    }

    /// A `CamWaypoint` saved before `label` existed (no `label` key at all)
    /// must still load with it `None` — the field's own `#[serde(default)]`
    /// is what makes that safe, same discipline as every other field added
    /// to this struct after the fact.
    #[test]
    fn cam_waypoint_label_defaults_to_none_for_old_scenes() {
        let old = r#"{"t_ms":0,"x":1.0,"y":2.0,"z":3.0,"pitch":0.0,"yaw":0.0}"#;
        let stop: CamWaypoint = serde_json::from_str(old).unwrap();
        assert_eq!(stop.label, None);

        // And a labeled stop round-trips its label intact, while an
        // unlabeled one omits the key entirely (skip_serializing_if).
        let labeled = CamWaypoint {
            label: Some("Rooftop".to_string()),
            ..stop.clone()
        };
        let text = serde_json::to_string(&labeled).unwrap();
        assert!(text.contains("\"label\":\"Rooftop\""));
        let back: CamWaypoint = serde_json::from_str(&text).unwrap();
        assert_eq!(back.label.as_deref(), Some("Rooftop"));

        let unlabeled_text = serde_json::to_string(&stop).unwrap();
        assert!(!unlabeled_text.contains("label"));
    }

    /// Auto-stamping the starting position fills only the position from the
    /// sampler's FIRST waypoint (the recording's start), leaving weather/vehicle/
    /// weapon at their defaults.
    #[test]
    fn stamp_starting_position_fills_only_position_from_the_first_waypoint() {
        let mut scene = Macro {
            waypoints: vec![
                Waypoint {
                    t_ms: 0,
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                    heading: 0.5,
                },
                Waypoint {
                    t_ms: 250,
                    x: 9.0,
                    y: 8.0,
                    z: 7.0,
                    heading: 0.0,
                },
            ],
            ..Macro::default()
        };
        scene.stamp_starting_position();
        let state = scene
            .scene_state
            .expect("the first waypoint stamps a start state");
        assert_eq!(state.x, 1.0);
        assert_eq!(state.y, 2.0);
        assert_eq!(state.z, 3.0);
        assert_eq!(state.heading, 0.5);
        // Only position is filled — the rest stay at their defaults.
        assert_eq!(state.weather, "");
        assert!(state.weapon_hash.is_none());
        assert!(state.vehicle_model_key.is_none());
        assert!(!state.invincible);
    }

    /// With no waypoints there's nothing to stamp, and an already-captured state
    /// is never overwritten — the manual "Capture position" still wins.
    #[test]
    fn stamp_starting_position_is_a_noop_without_waypoints_or_over_existing_state() {
        let mut plain = Macro::default();
        plain.stamp_starting_position();
        assert!(plain.scene_state.is_none());

        let mut captured = Macro {
            scene_state: Some(SceneState {
                x: 7.0,
                ..SceneState::default()
            }),
            waypoints: vec![Waypoint {
                t_ms: 0,
                x: 1.0,
                y: 2.0,
                z: 3.0,
                heading: 0.0,
            }],
            ..Macro::default()
        };
        captured.stamp_starting_position();
        assert_eq!(captured.scene_state.expect("state kept").x, 7.0);
    }

    /// `scene_fingerprint` is the full comparability identity: the same scene
    /// always fingerprints the same, and the memo makes repeat calls stable
    /// (the A/B gate and the Compare view call it per dispatch).
    #[test]
    fn scene_fingerprint_is_stable_for_an_identical_scene() {
        let events = vec![TimedEvent {
            t_ms: 100,
            kind: MacroEventKind::KeyDown("W".to_string()),
        }];
        let a = Macro {
            name: "Route".to_string(),
            events: events.clone(),
            ..Macro::default()
        };
        let b = Macro {
            name: "Route".to_string(),
            events,
            ..Macro::default()
        };
        assert_eq!(a.scene_fingerprint(), b.scene_fingerprint());
        // Memoized: a second call on the same instance returns the same value.
        assert_eq!(a.scene_fingerprint(), a.scene_fingerprint());
    }

    /// Domain separation: a fingerprint must never equal the content hash of
    /// the same scene — same bytes, different meaning.
    #[test]
    fn scene_fingerprint_never_equals_the_content_hash() {
        let scene = Macro {
            name: "Route".to_string(),
            events: vec![TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("w".to_string()),
            }],
            ..Macro::default()
        };
        assert_ne!(scene.content_hash(), scene.scene_fingerprint());
    }

    /// The fingerprint's whole reason to exist: identical input but a
    /// different start state (here: weather) is NOT the same scene, even
    /// though the content hashes match.
    #[test]
    fn scene_fingerprint_separates_identical_input_with_different_start_state() {
        let events = vec![TimedEvent {
            t_ms: 0,
            kind: MacroEventKind::KeyDown("w".to_string()),
        }];
        let plain = Macro {
            name: "Route".to_string(),
            events: events.clone(),
            ..Macro::default()
        };
        let rainy = Macro {
            name: "Route".to_string(),
            events,
            scene_state: Some(SceneState {
                weather: "am_rain".to_string(),
                ..SceneState::default()
            }),
            ..Macro::default()
        };
        assert_eq!(plain.content_hash(), rainy.content_hash());
        assert_ne!(plain.scene_fingerprint(), rainy.scene_fingerprint());
    }

    /// Waypoints are part of the route's shape: they change the fingerprint
    /// even though they don't change the content hash.
    #[test]
    fn scene_fingerprint_separates_identical_input_with_different_route() {
        let events = vec![TimedEvent {
            t_ms: 0,
            kind: MacroEventKind::KeyDown("w".to_string()),
        }];
        let without = Macro {
            name: "Route".to_string(),
            events: events.clone(),
            ..Macro::default()
        };
        let with = Macro {
            name: "Route".to_string(),
            events,
            waypoints: vec![Waypoint {
                t_ms: 0,
                x: 1.0,
                y: 2.0,
                z: 3.0,
                heading: 0.0,
            }],
            ..Macro::default()
        };
        assert_eq!(without.content_hash(), with.content_hash());
        assert_ne!(without.scene_fingerprint(), with.scene_fingerprint());
    }

    /// The free-text start description (an in-game save, a trainer bookmark
    /// name) is part of the start state — it changes the fingerprint.
    #[test]
    fn scene_fingerprint_separates_identical_input_with_different_checkpoint() {
        let events = vec![TimedEvent {
            t_ms: 0,
            kind: MacroEventKind::KeyDown("w".to_string()),
        }];
        let a = Macro {
            name: "Route".to_string(),
            events: events.clone(),
            starting_checkpoint: "Downtown bookmark".to_string(),
            ..Macro::default()
        };
        let b = Macro {
            name: "Route".to_string(),
            events,
            starting_checkpoint: "Beach bookmark".to_string(),
            ..Macro::default()
        };
        assert_ne!(a.scene_fingerprint(), b.scene_fingerprint());
    }

    /// Metadata (name, category, created_at, reference) and the creator's
    /// settings picture — which carries a capture timestamp — must NOT change
    /// the fingerprint: two identical re-saves of the same scene stay
    /// comparable, exactly like `content_hash`.
    #[test]
    fn scene_fingerprint_ignores_metadata_and_creator_settings() {
        let scene = Macro {
            name: "Beach Patrol".to_string(),
            events: vec![TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("w".to_string()),
            }],
            ..Macro::default()
        };
        let plain_fp = scene.scene_fingerprint();

        let mut renamed = scene.clone();
        renamed.name = "Beach Patrol (v2)".to_string();
        renamed.category = "races".to_string();
        renamed.created_at = "2026-12-20T10:00:00+00:00".to_string();
        renamed.reference = true;
        assert_eq!(plain_fp, renamed.scene_fingerprint());

        let mut with_settings = scene.clone();
        with_settings.creator_settings = Some(CreatorSettings {
            runner: LayerId::VODKA,
            values: BTreeMap::from([("hdr".to_string(), "on".to_string())]),
            registry: RegistrySource {
                kind: RegistryKind::Vendored,
                source_url: None,
                fetched_at: None,
            },
            captured_at: "2026-12-19T10:00:00+00:00".to_string(),
        });
        assert_eq!(
            plain_fp,
            with_settings.scene_fingerprint(),
            "the settings picture carries a capture timestamp; identical scenes must stay comparable"
        );
    }

    /// Tagged options: `None` and `Some("")` must not hash the same — the
    /// tag goes in before the string, so an absent vehicle name and an
    /// author-picked empty one are different start states.
    #[test]
    fn scene_fingerprint_distinguishes_none_from_some_empty_string() {
        let none = Macro {
            name: "Route".to_string(),
            ..Macro::default()
        };
        let empty_name = Macro {
            name: "Route".to_string(),
            scene_state: Some(SceneState {
                vehicle_name: Some(String::new()),
                ..SceneState::default()
            }),
            ..Macro::default()
        };
        assert_ne!(none.scene_fingerprint(), empty_name.scene_fingerprint());
    }

    /// `Macro::save` must land the `.vmacro.json` via temp-then-rename: a
    /// blocked temp write fails without touching the scene already on disk, and
    /// a successful save/overwrite leaves no `.tmp` sibling. Before the fix the
    /// direct write ignored the blocked `.tmp` path, silently overwrote the
    /// scene and returned `Ok`.
    #[test]
    fn save_is_atomic_and_preserves_the_previous_scene_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let scene = Macro {
            name: "Beach Patrol".to_string(),
            duration_ms: 1500,
            ..Default::default()
        };
        scene.save(dir.path()).unwrap();

        let path = dir.path().join("Beach_Patrol.vmacro.json");
        assert_eq!(Macro::load(&path).unwrap().duration_ms, 1500);
        assert!(
            !dir.path().join("Beach_Patrol.vmacro.json.tmp").exists(),
            "successful save must not leave a temp file"
        );

        // Block the sibling temp path with a directory so staging fails.
        let tmp_blocker = dir.path().join("Beach_Patrol.vmacro.json.tmp");
        std::fs::create_dir_all(&tmp_blocker).unwrap();

        let mut changed = scene.clone();
        changed.duration_ms = 9999;
        assert!(
            changed.save(dir.path()).is_err(),
            "save must fail when its temp file can't be written"
        );
        let after = Macro::load(&path).expect("old scene must survive");
        assert_eq!(
            after.duration_ms, 1500,
            "failed save must not touch the scene"
        );

        // Remove the blocker: overwriting still works and leaves no temp.
        std::fs::remove_dir_all(&tmp_blocker).unwrap();
        changed.save(dir.path()).unwrap();
        assert_eq!(Macro::load(&path).unwrap().duration_ms, 9999);
        assert!(!tmp_blocker.exists(), "rename must consume the temp file");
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

    /// A corrupt `.vmacro.json` must not vanish from the Scenes tab without
    /// a trace: `list()` still skips it, but `list_with_skipped()` counts it.
    /// Files that aren't scene files aren't scene candidates and don't count.
    /// Before the fix a `filter_map` chain dropped the entry with no
    /// diagnostic and no count.
    #[test]
    fn scene_list_counts_skipped_corrupt_files() {
        let dir = tempfile::tempdir().unwrap();
        let good = Macro {
            name: "Beach Patrol".to_string(),
            duration_ms: 1500,
            ..Default::default()
        };
        good.save(dir.path()).unwrap();

        std::fs::write(dir.path().join("Broken.vmacro.json"), "{ not json at all").unwrap();
        // A non-scene file is not a scene candidate: it must not count.
        std::fs::write(dir.path().join("notes.txt"), "hello").unwrap();

        let (scenes, skipped) = Macro::list_with_skipped(dir.path());
        assert_eq!(scenes.len(), 1, "the healthy scene must still be listed");
        assert_eq!(scenes[0].1.name, "Beach Patrol");
        assert_eq!(skipped, 1, "only the corrupt scene file counts as a skip");
        assert_eq!(Macro::list(dir.path()).len(), 1, "list() keeps skipping it");
    }

    /// A vendored-registry [`crate::run_record::EffectiveSettings`] with the
    /// machine-specific paths filled in — the input [`CreatorSettings::from_effective`]
    /// must strip those paths from.
    fn effective_with_paths() -> crate::run_record::EffectiveSettings {
        crate::run_record::EffectiveSettings {
            values: BTreeMap::from([("hdr".to_string(), "on".to_string())]),
            settings_ini_path: Some("C:\\creator\\settings.ini".to_string()),
            runner_root: Some("C:\\creator".to_string()),
            registry: RegistrySource {
                kind: RegistryKind::Vendored,
                source_url: None,
                fetched_at: None,
            },
        }
    }

    /// `from_effective` carries the values, registry, runner and capture stamp,
    /// and drops the machine-specific paths (the struct simply has no fields for
    /// them — this pins that the values/registry survive the conversion).
    #[test]
    fn creator_settings_from_effective_keeps_values_and_drops_paths() {
        let cs = CreatorSettings::from_effective(
            LayerId::VODKA,
            effective_with_paths(),
            "2026-12-19T10:00:00+00:00".to_string(),
        );
        assert_eq!(cs.runner, LayerId::VODKA);
        assert_eq!(cs.values.get("hdr").map(String::as_str), Some("on"));
        assert_eq!(cs.registry.kind, RegistryKind::Vendored);
        assert_eq!(cs.captured_at, "2026-12-19T10:00:00+00:00");
    }

    /// The creator's settings must survive a save/load round-trip intact — the
    /// whole point is that a different runner reads them back off disk.
    #[test]
    fn creator_settings_round_trip_through_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let scene = Macro {
            name: "Beach Patrol".to_string(),
            creator_settings: Some(CreatorSettings {
                runner: LayerId::LARP_MORE_BETTER,
                values: BTreeMap::from([("hdr".to_string(), "on".to_string())]),
                registry: RegistrySource {
                    kind: RegistryKind::Vendored,
                    source_url: None,
                    fetched_at: None,
                },
                captured_at: "2026-12-19T10:00:00+00:00".to_string(),
            }),
            ..Macro::default()
        };
        scene.save(dir.path()).unwrap();

        let back = Macro::load(&dir.path().join("Beach_Patrol.vmacro.json")).unwrap();
        let cs = back
            .creator_settings
            .expect("creator settings must survive the round-trip");
        assert_eq!(cs.runner, LayerId::LARP_MORE_BETTER);
        assert_eq!(cs.values.get("hdr").map(String::as_str), Some("on"));
        assert_eq!(cs.captured_at, "2026-12-19T10:00:00+00:00");
    }

    /// A scene with no creator settings omits the field from the file (so older
    /// scenes stay byte-identical) and loads back as `None`.
    #[test]
    fn a_scene_without_creator_settings_omits_the_field_and_loads_as_none() {
        let dir = tempfile::tempdir().unwrap();
        let scene = Macro {
            name: "Plain".to_string(),
            ..Macro::default()
        };
        scene.save(dir.path()).unwrap();

        let text = std::fs::read_to_string(dir.path().join("Plain.vmacro.json")).unwrap();
        assert!(
            !text.contains("creator_settings"),
            "None must be omitted from the file, got: {text}"
        );
        let back = Macro::load(&dir.path().join("Plain.vmacro.json")).unwrap();
        assert!(back.creator_settings.is_none());
    }

    /// The settings are about reproducing the run, not about what the recording
    /// replays, so they must not change the scene's `content_hash` — a renamed
    /// copy with different creator settings still hashes identically.
    #[test]
    fn creator_settings_do_not_change_the_content_hash() {
        let scene = Macro {
            name: "Beach Patrol".to_string(),
            events: vec![TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("w".to_string()),
            }],
            ..Macro::default()
        };
        let plain_hash = scene.content_hash();

        let mut with_settings = scene.clone();
        with_settings.creator_settings = Some(CreatorSettings {
            runner: LayerId::VODKA,
            values: BTreeMap::from([("hdr".to_string(), "on".to_string())]),
            registry: RegistrySource {
                kind: RegistryKind::Vendored,
                source_url: None,
                fetched_at: None,
            },
            captured_at: "2026-12-19T10:00:00+00:00".to_string(),
        });
        assert_eq!(
            plain_hash,
            with_settings.content_hash(),
            "settings are not part of what the recording replays"
        );
    }

    /// `created_on` must survive a save/load round-trip intact — Start reads it
    /// back off disk to launch the layer the scene was recorded on.
    #[test]
    fn created_on_round_trip_through_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let scene = Macro {
            name: "Beach Patrol".to_string(),
            created_on: Some(LayerId::LARP_CITY),
            ..Macro::default()
        };
        scene.save(dir.path()).unwrap();

        let back = Macro::load(&dir.path().join("Beach_Patrol.vmacro.json")).unwrap();
        assert_eq!(back.created_on, Some(LayerId::LARP_CITY));
    }

    /// A scene with no layer signal omits `created_on` from the file (so older
    /// scenes stay byte-identical) and loads back as `None`.
    #[test]
    fn a_scene_without_created_on_omits_the_field_and_loads_as_none() {
        let dir = tempfile::tempdir().unwrap();
        let scene = Macro {
            name: "Plain".to_string(),
            ..Macro::default()
        };
        scene.save(dir.path()).unwrap();

        let text = std::fs::read_to_string(dir.path().join("Plain.vmacro.json")).unwrap();
        assert!(
            !text.contains("created_on"),
            "None must be omitted from the file, got: {text}"
        );
        let back = Macro::load(&dir.path().join("Plain.vmacro.json")).unwrap();
        assert!(back.created_on.is_none());
    }

    /// `layer()` prefers `created_on`, falls back to the picture's layer for
    /// scenes saved before `created_on` existed, and is `None` with no signal.
    #[test]
    fn layer_prefers_created_on_then_falls_back_to_the_picture() {
        let picture = CreatorSettings {
            runner: LayerId::VODKA,
            values: BTreeMap::new(),
            registry: RegistrySource {
                kind: RegistryKind::Vendored,
                source_url: None,
                fetched_at: None,
            },
            captured_at: "2026-12-19T10:00:00+00:00".to_string(),
        };

        // No signal at all.
        let bare = Macro {
            name: "Bare".to_string(),
            ..Macro::default()
        };
        assert_eq!(bare.layer(), None);

        // Legacy scene: picture only — its layer comes from the picture.
        let legacy = Macro {
            name: "Legacy".to_string(),
            creator_settings: Some(picture.clone()),
            ..Macro::default()
        };
        assert_eq!(legacy.layer(), Some(LayerId::VODKA));

        // created_on wins over the picture's layer.
        let both = Macro {
            name: "Both".to_string(),
            created_on: Some(LayerId::LARP_CITY),
            creator_settings: Some(picture),
            ..Macro::default()
        };
        assert_eq!(both.layer(), Some(LayerId::LARP_CITY));
    }

    /// The layer is metadata about where the scene was recorded, not about what
    /// the recording replays, so it must not change the scene's `content_hash`.
    #[test]
    fn created_on_does_not_change_the_content_hash() {
        let scene = Macro {
            name: "Beach Patrol".to_string(),
            events: vec![TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("w".to_string()),
            }],
            ..Macro::default()
        };
        let plain_hash = scene.content_hash();

        let mut with_layer = scene.clone();
        with_layer.created_on = Some(LayerId::VODKA);
        assert_eq!(
            plain_hash,
            with_layer.content_hash(),
            "the layer is not part of what the recording replays"
        );
    }
}
