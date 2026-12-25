//! The app's half of the in-game HUD (`vicehook-plugin/hud.h`).
//!
//! The plugin draws the menu and the route timeline and does whatever only
//! touches the game's world. Recording, previewing and saving scenes stay
//! here, behind the same commands the Scenes tab uses, so a scene made in the
//! game is no different from one made in the app.
//!
//! They talk through small text files in a `vicebench-hud` folder beside the
//! plugin (`hud_link.h` has the plugin's side):
//!
//! - `state.txt`, from here: what's being recorded, the pending route's legs,
//!   the hotkeys. Written when it changes and every few seconds besides, which
//!   is how the HUD knows the app is open. Never while a benchmark runs.
//! - `catalog.txt`, from here: vehicles, weapons and places.
//! - `request.txt`, from the HUD: one request, deleted once read.
//!
//! The folder also gets the HUD's pictures and typeface, so installing the
//! plugin stays a matter of one file.

use std::{
    collections::HashMap,
    fmt::Write as _,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use crate::{
    app::{App, MessageKind},
    commands::{SharedApp, scenes},
    input_macro::{DriveStyle, Macro, SceneState},
    scene_plan::{PlanKind, PlanLook, PlanPoint, ScenePlan},
};

const FOLDER: &str = "vicebench-hud";
const POLL: Duration = Duration::from_millis(100);
/// The HUD treats the app as closed after eight seconds of silence.
const HEARTBEAT: Duration = Duration::from_secs(3);
/// The scene's start counts as the place the player was sent to when it's
/// this close to where they landed, in game units (metres).
const SAME_SPOT: f32 = 3.0;

macro_rules! assets {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../hud-assets/", $name)).as_slice())),*]
    };
}
/// Everything the HUD draws with; `tools/hud-assets/make.py` makes them.
const ASSETS: &[(&str, &[u8])] = assets![
    "button-soft.png",
    "button.png",
    "check.png",
    "eye.png",
    "field.png",
    "font-bold.ttf",
    "font-license.txt",
    "font-medium.ttf",
    "icon-climb-on.png",
    "icon-climb.png",
    "icon-close-on.png",
    "icon-close.png",
    "icon-discard-on.png",
    "icon-discard.png",
    "icon-drive-on.png",
    "icon-drive.png",
    "icon-fly-on.png",
    "icon-fly.png",
    "icon-god-on.png",
    "icon-god.png",
    "icon-goto-on.png",
    "icon-goto.png",
    "icon-height-on.png",
    "icon-height.png",
    "icon-lean-on.png",
    "icon-lean.png",
    "icon-look-on.png",
    "icon-look.png",
    "icon-loop-on.png",
    "icon-loop.png",
    "icon-orbit-on.png",
    "icon-orbit.png",
    "icon-places-on.png",
    "icon-places.png",
    "icon-preview-on.png",
    "icon-preview.png",
    "icon-route-on.png",
    "icon-route.png",
    "icon-search-on.png",
    "icon-search.png",
    "icon-speed-on.png",
    "icon-speed.png",
    "icon-start-on.png",
    "icon-start.png",
    "icon-streets-on.png",
    "icon-streets.png",
    "icon-tilt-on.png",
    "icon-tilt.png",
    "icon-vehicle-on.png",
    "icon-vehicle.png",
    "icon-walk-on.png",
    "icon-walk.png",
    "icon-wanted-on.png",
    "icon-wanted.png",
    "icon-weapon-on.png",
    "icon-weapon.png",
    "icon-weather-on.png",
    "icon-weather.png",
    "key-1.png",
    "key-2.png",
    "key-3.png",
    "left-dim.png",
    "left.png",
    "line-edge.png",
    "line-soft.png",
    "line.png",
    "logo.png",
    "map-bar.png",
    "map-button.png",
    "map-frame.png",
    "map-panel.png",
    "map.jpg",
    "mover.png",
    "pin.png",
    "place.png",
    "playhead.png",
    "point-end.png",
    "point-on.png",
    "point-start.png",
    "point.png",
    "pointer.png",
    "record.png",
    "recording.png",
    "right-dim.png",
    "right.png",
    "roads.txt",
    "row-place.png",
    "row.png",
    "segment.png",
    "segments.png",
    "shade-foot.png",
    "shade-left.png",
    "star-off.png",
    "star-on.png",
    "stop-last.png",
    "stop.png",
    "toast.png",
    "toggle-off.png",
    "toggle-on.png",
    "track.png",
    "you.png",
];

/// The position a request carries: where the player stood when they asked.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spot {
    x: f32,
    y: f32,
    z: f32,
    heading: f32,
}

impl Spot {
    fn put_on(self, state: &mut SceneState) {
        (state.x, state.y, state.z, state.heading) = (self.x, self.y, self.z, self.heading);
    }

    fn near(self, state: &SceneState) -> bool {
        let (dx, dy, dz) = (self.x - state.x, self.y - state.y, self.z - state.z);
        (dx * dx + dy * dy + dz * dz).sqrt() <= SAME_SPOT
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Kind {
    #[default]
    Walk,
    Drive,
}

/// What was chosen in the game since the last save, waiting for a scene to go
/// on. Weather, wanted level and god mode describe the world and stay for the
/// scenes after it; a vehicle and a weapon belong to the one being built.
#[derive(Debug, Default)]
struct Setup {
    weather: Option<String>,
    wanted: Option<u8>,
    invincible: Option<bool>,
    vehicle: Option<u64>,
    weapon: Option<u32>,
}

#[derive(Default)]
pub(crate) struct Bridge {
    kind: Kind,
    /// The pending camera route came from "Orbit this spot".
    orbit: bool,
    /// Where the pending scene was begun.
    began: Option<Spot>,
    /// Save start point, waiting for the next camera route.
    start_point: Option<Spot>,
    /// The last mapped place the player was sent to, and where they landed.
    place: Option<(String, Spot)>,
    setup: Setup,
    /// How many routes planned in the game were saved, and the last one's name:
    /// the HUD's sign that one was.
    planned: (u32, String),
    beat: u64,
    written: Option<(String, Instant)>,
    /// The folder the assets and catalog were last put in, and the catalog's
    /// own stamp, which tells the HUD to read it again.
    prepared: Option<(PathBuf, String)>,
    failed: bool,
}

type Fields = HashMap<String, String>;

fn parse(text: &str) -> Fields {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

fn number<T: std::str::FromStr>(fields: &Fields, key: &str) -> Option<T> {
    fields.get(key)?.parse().ok()
}

fn spot(fields: &Fields) -> Option<Spot> {
    let read = |key| number::<f32>(fields, key).filter(|v| v.is_finite());
    Some(Spot {
        x: read("x")?,
        y: read("y")?,
        z: read("z")?,
        heading: read("heading")?,
    })
}

fn point(text: &str) -> Option<PlanPoint> {
    let (x, y) = text.split_once(',')?;
    Some(PlanPoint {
        x: x.parse().ok()?,
        y: y.parse().ok()?,
    })
}

/// A route planned on the map in the game.
fn plan(fields: &Fields) -> Result<ScenePlan, String> {
    let text = |key: &str| fields.get(key).map(String::as_str).unwrap_or_default();
    let path: Option<Vec<PlanPoint>> = text("path").split_whitespace().map(point).collect();
    let vehicle = number::<u64>(fields, "vehicle").and_then(|key| {
        crate::vehicle_catalog::all()
            .iter()
            .find(|v| v.model_key == key)
            .map(|v| v.name.clone())
    });
    Ok(ScenePlan {
        name: text("name").to_string(),
        kind: match text("kind") {
            "drive" => PlanKind::Drive,
            "walk" => PlanKind::Walk,
            "fly" => PlanKind::Fly,
            other => return Err(format!("the HUD planned something unknown: {other:?}")),
        },
        path: path.ok_or("The route didn't come through. Try again")?,
        speed: number(fields, "speed").unwrap_or(15.0),
        style: match text("style") {
            "Fast" => DriveStyle::Fast,
            "Getaway" => DriveStyle::Getaway,
            _ => DriveStyle::Calm,
        },
        vehicle,
        height: number(fields, "height").unwrap_or(40.0),
        tilt: number(fields, "tilt").unwrap_or(0.0),
        look: match text("look") {
            "spot" => PlanLook::Spot,
            "sides" => PlanLook::Sides,
            "around" => PlanLook::Around,
            _ => PlanLook::Ahead,
        },
        spot: point(text("spot")),
        end_height: number(fields, "end_height"),
        lean: text("lean") == "1",
        weather: text("weather").to_string(),
    })
}

/// The Windows virtual-key code for one of this app's key names, for the menu
/// key the plugin listens for.
pub(crate) fn virtual_key(name: &str) -> Option<u32> {
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=12).contains(&n).then_some(0x6F + n);
    }
    if let Some(letter) = name.strip_prefix("Key").and_then(|l| l.bytes().next()) {
        return letter.is_ascii_uppercase().then_some(letter.into());
    }
    if let Some(digit) = name.strip_prefix("Num").and_then(|d| d.parse::<u32>().ok()) {
        return Some(0x30 + digit);
    }
    if let Some(digit) = name.strip_prefix("Kp").and_then(|d| d.parse::<u32>().ok()) {
        return Some(0x60 + digit);
    }
    Some(match name {
        "Insert" => 0x2D,
        "Delete" => 0x2E,
        "Home" => 0x24,
        "End" => 0x23,
        "PageUp" => 0x21,
        "PageDown" => 0x22,
        "Pause" => 0x13,
        "ScrollLock" => 0x91,
        "BackQuote" => 0xC0,
        "Minus" => 0xBD,
        "Equal" => 0xBB,
        "LeftBracket" => 0xDB,
        "RightBracket" => 0xDD,
        "BackSlash" => 0xDC,
        "SemiColon" => 0xBA,
        "Quote" => 0xDE,
        "Comma" => 0xBC,
        "Dot" => 0xBE,
        "Slash" => 0xBF,
        "KpMultiply" => 0x6A,
        "KpPlus" => 0x6B,
        "KpMinus" => 0x6D,
        "KpDivide" => 0x6F,
        _ => return None,
    })
}

/// `|` and line breaks are the catalog's own punctuation.
fn plain(text: &str) -> String {
    text.replace(['|', '\r', '\n'], " ")
}

fn catalog(app: &App) -> String {
    let mut out = String::new();
    let mut seen = std::collections::HashSet::new();
    // Plain rows first: a captured variant shares its model's key, and only
    // the model is spawned here.
    let (variants, models): (Vec<_>, Vec<_>) = crate::vehicle_catalog::all()
        .iter()
        .partition(|r| r.variant);
    for row in models.into_iter().chain(variants) {
        if seen.insert(row.model_key) {
            let name = row.title.as_deref().unwrap_or(&row.name);
            let _ = writeln!(
                out,
                "v|{:016X}|{}|{}",
                row.model_key,
                plain(name),
                plain(&row.category)
            );
        }
    }
    for row in crate::weapon_catalog::all() {
        if row.kind == crate::weapon_catalog::WeaponKind::Weapon {
            let _ = writeln!(
                out,
                "w|{:08X}|{}|{}",
                row.hash,
                plain(&row.name),
                plain(&row.category)
            );
        }
    }
    for row in crate::location_catalog::all() {
        if let Some((x, y)) = row.position {
            let mut kind = row.category.clone();
            if let Some(first) = kind.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            let _ = writeln!(
                out,
                "p|{}|{}|{}|{}|{x}|{y}|{}",
                plain(&row.source_id),
                plain(&row.name),
                plain(&row.region),
                plain(&kind),
                u8::from(app.location_confirmations.is_confirmed(&row.source_id))
            );
        }
    }
    out
}

fn name_taken(app: &App, name: &str) -> bool {
    app.scenes
        .iter()
        .any(|(_, m)| m.name.eq_ignore_ascii_case(name))
        || scenes::scene_name_collision(app, name).is_some()
}

/// "Orbit 3": the first number no saved scene has.
fn free_name(app: &App, prefix: &str) -> String {
    let taken = |name: &str| name_taken(app, name);
    (1..)
        .map(|n| format!("{prefix} {n}"))
        .find(|name| !taken(name))
        .unwrap_or_else(|| prefix.to_string())
}

fn is_camera(m: &Macro) -> bool {
    !m.cam_waypoints.is_empty() || m.category == "Freecam"
}

impl Bridge {
    /// Everything the HUD shows, without the heartbeat.
    fn state(&self, app: &App) -> String {
        // From the moment a run is being set up, not only once it measures.
        let hidden = app.active_run.is_some()
            || app.suite_active
            || app.relaunching()
            || app.checkpoint_apply_in_flight
            || app.checkpoint_settle_until.is_some();
        let mut out = format!(
            "hidden={}\nrecording={}\nplaying={}\n",
            u8::from(hidden),
            u8::from(app.input.is_recording()),
            u8::from(!hidden && app.input.is_playing()),
        );
        if let Some(pending) = &app.pending_macro {
            let kind = match (is_camera(pending), self.orbit, self.kind) {
                (true, true, _) => "orbit",
                (true, false, _) => "route",
                (false, _, Kind::Walk) => "walk",
                (false, _, Kind::Drive) => "drive",
            };
            let stops = &pending.cam_waypoints;
            let legs: Vec<String> = stops
                .windows(2)
                .map(|w| w[1].t_ms.saturating_sub(w[0].t_ms).to_string())
                .collect();
            let _ = write!(
                out,
                "pending={kind}\nstops={}\nlegs={}\n",
                stops.len(),
                legs.join(",")
            );
        }
        if self.planned.0 > 0 {
            let _ = writeln!(out, "planned={}|{}", self.planned.0, plain(&self.planned.1));
        }
        let menu = app.config.game_menu_hotkey.as_deref().unwrap_or_default();
        // 0 is no key at all: the menu stays shut.
        let _ = write!(
            out,
            "menu_key={}\nmenu_label={}\n",
            virtual_key(menu).unwrap_or(0),
            crate::input_macro::key_cap(menu)
        );
        for (name, label) in [
            ("record", app.input.hotkey_label()),
            ("add", app.input.cam_waypoint_hotkey_label()),
            ("undo", app.input.undo_cam_waypoint_hotkey_label()),
            ("longer", app.input.cam_waypoint_leg_increase_hotkey_label()),
            (
                "shorter",
                app.input.cam_waypoint_leg_decrease_hotkey_label(),
            ),
        ] {
            let _ = writeln!(
                out,
                "{name}={}",
                crate::input_macro::key_cap(&label.unwrap_or_default())
            );
        }
        out
    }

    /// Puts the HUD's pictures and catalog in place, when they aren't yet.
    fn prepare(&mut self, app: &SharedApp, folder: &Path) -> anyhow::Result<()> {
        let text = catalog(&crate::commands::lock_app(app));
        let stamp = blake3::hash(text.as_bytes()).to_hex()[..16].to_string();
        std::fs::create_dir_all(folder)?;
        for (name, bytes) in ASSETS {
            let path = folder.join(name);
            // Checked by content, so an update replaces last version's.
            if !std::fs::read(&path).is_ok_and(|on_disk| on_disk == *bytes) {
                crate::store_util::write_atomic(&path, bytes)?;
            }
        }
        crate::store_util::write_atomic(&folder.join("catalog.txt"), text.as_bytes())?;
        self.prepared = Some((folder.to_path_buf(), stamp));
        Ok(())
    }

    /// Writes `state.txt` when there's something to say.
    fn publish(&mut self, app: &SharedApp, folder: &Path) -> anyhow::Result<()> {
        let (state, elapsed, pending) = {
            let a = crate::commands::lock_app(app);
            (
                self.state(&a),
                a.input.recording_elapsed(),
                a.pending_macro.is_some(),
            )
        };
        if !pending {
            self.orbit = false;
        }
        if let Some((last, at)) = &self.written
            && *last == state
            && (state.starts_with("hidden=1") || at.elapsed() < HEARTBEAT)
        {
            return Ok(());
        }
        self.beat += 1;
        let stamp = self.prepared.as_ref().map_or("", |(_, s)| s);
        let text = format!(
            "beat={}\ncatalog={stamp}\nrecording_ms={}\n{state}",
            self.beat,
            elapsed.as_millis()
        );
        crate::store_util::write_atomic(&folder.join("state.txt"), text.as_bytes())?;
        self.written = Some((state, Instant::now()));
        Ok(())
    }

    /// Puts what was chosen in the game onto the pending scene. Returns what
    /// the player should know about, if something had to be left out.
    fn finish(&mut self, pending: &mut Macro, can_spawn: bool) -> Option<&'static str> {
        let camera = is_camera(pending);
        // A recording starts where it was recorded, always: anywhere else and
        // its keys would play out in the wrong place.
        let spot = if camera {
            self.start_point.take().or(self.began)
        } else {
            self.began
        };
        if pending.scene_state.is_none()
            && let Some(spot) = spot
        {
            let mut state = SceneState::default();
            spot.put_on(&mut state);
            pending.scene_state = Some(state);
        }
        // Without a position there's nowhere to set anything up.
        let state = pending.scene_state.as_mut()?;
        if let Some((id, landed)) = &self.place
            && landed.near(state)
        {
            state.location_catalog_id = Some(id.clone());
        }
        if let Some(weather) = &self.setup.weather {
            state.weather = weather.clone();
            state.weather_frozen = true;
        }
        if let Some(level) = self.setup.wanted {
            state.captured_wanted_level = Some(level);
        }
        if let Some(on) = self.setup.invincible {
            state.invincible = on;
        }
        if let Some(hash) = self.setup.weapon.take() {
            state.weapon_hash = Some(hash);
        }
        let vehicle = self.setup.vehicle.take()?;
        if state.seated {
            None // it's the one they recorded the drive in
        } else if can_spawn {
            state.vehicle_model_key = Some(vehicle);
            None
        } else {
            // Runs put vehicles back through the Kerosene addon. A scene that
            // asks for one without it stops at every start.
            Some("The scene was saved without its vehicle: that needs the Kerosene addon")
        }
    }

    fn save(&mut self, app: &SharedApp) -> Result<Option<&'static str>, String> {
        let (name, category, checkpoint, requires, left_out) = {
            let mut a = crate::commands::lock_app(app);
            let can_spawn = a.config.kerosene_addon_dir.is_some();
            let Some(mut pending) = a.pending_macro.take() else {
                return Ok(None);
            };
            let left_out = self.finish(&mut pending, can_spawn);
            let prefix = match (is_camera(&pending), self.orbit, self.kind) {
                (true, true, _) => "Orbit",
                (true, false, _) => "Camera route",
                (false, _, Kind::Walk) => "Walkthrough",
                (false, _, Kind::Drive) => "Drive",
            };
            let draft = (
                free_name(&a, prefix),
                pending.category.clone(),
                pending.starting_checkpoint.clone(),
                pending.requires_mods.clone(),
                left_out,
            );
            a.pending_macro = Some(pending);
            draft
        };
        scenes::save_scene_inner(app, name, category, checkpoint, requires, None)?;
        Ok(left_out)
    }

    /// Carries out one request. `Ok(true)` when the app's own state may have
    /// changed and its window should catch up.
    fn answer(&mut self, app: &SharedApp, request: &Fields) -> Result<bool, String> {
        let at = spot(request);
        let mut also = None;
        match request.get("action").map(String::as_str) {
            Some("record") => {
                self.kind = match request.get("kind").map(String::as_str) {
                    Some("drive") => Kind::Drive,
                    _ => Kind::Walk,
                };
                self.began = at;
                scenes::start_recording_inner(app)?;
            }
            Some("stop") => {
                // The menu key stops a recording by itself, faster than this.
                if crate::commands::lock_app(app).input.is_recording() {
                    scenes::stop_recording_inner(app)?;
                }
            }
            Some("route") => {
                self.began = at;
                self.orbit = false;
                scenes::start_freecam_scene_inner(app)?;
            }
            Some("orbit") => {
                self.began = at;
                let state = scenes::generate_freecam_orbit_inner(
                    app,
                    None,
                    None,
                    None,
                    number(request, "leg_ms"),
                )?;
                self.orbit = state.pending.is_some_and(|p| p.cam_waypoint_count > 0);
            }
            Some("save") => also = self.save(app)?,
            Some("discard") => {
                scenes::discard_pending_inner(app)?;
            }
            Some("preview") => {
                scenes::preview_pending_inner(app)?;
            }
            Some("stop_preview") => {
                scenes::stop_preview_inner(app)?;
            }
            Some("start_point") => {
                let Some(spot) = at else {
                    return Err("Couldn't read where you're standing".to_string());
                };
                let mut a = crate::commands::lock_app(app);
                let on_it = match &mut a.pending_macro {
                    Some(pending) if is_camera(pending) => {
                        let state = pending.scene_state.get_or_insert_with(Default::default);
                        spot.put_on(state);
                        state.location_catalog_id = None;
                        true
                    }
                    _ => false,
                };
                drop(a);
                if !on_it {
                    self.start_point = Some(spot);
                }
                also = Some(if on_it {
                    "This camera route starts from here now"
                } else {
                    "Your next camera route will start from here"
                });
            }
            Some("try_plan") => {
                scenes::try_plan_inner(app, plan(request)?)?;
            }
            Some("plan") => {
                let mut plan = plan(request)?;
                {
                    let a = crate::commands::lock_app(app);
                    if name_taken(&a, &plan.name) {
                        // "Ocean Beach drive 2": the one without a number is the first.
                        plan.name = (2..)
                            .map(|n| format!("{} {n}", plan.name))
                            .find(|name| !name_taken(&a, name))
                            .unwrap_or_default();
                    }
                }
                let name = plan.name.clone();
                scenes::plan_scene_inner(app, plan)?;
                self.planned = (self.planned.0 + 1, name.clone());
                scenes::toast_in_game(app, format!("Saved as {}", name.replace('"', "'")));
            }
            // The route that was just saved, to be pasted into a chat.
            Some("share") => {
                let name = self.planned.1.clone();
                scenes::copy_scene_file_inner(app, &name)?;
                let needs_heights = crate::commands::lock_app(app)
                    .scenes
                    .iter()
                    .any(|(_, m)| m.name == name && m.needs_heights());
                also = Some(if needs_heights {
                    "Copied. Paste it with Ctrl+V. Fly it once first, and whoever gets it waits less"
                } else {
                    "Copied. Paste it into Discord or an email with Ctrl+V"
                });
            }
            Some("arrived") => {
                self.place = request.get("place").cloned().zip(at);
                return Ok(false);
            }
            Some("setup") => {
                let setup = &mut self.setup;
                // Nothing after the = is the game's own weather again.
                if let Some(weather) = request.get("weather") {
                    setup.weather = Some(weather.clone()).filter(|w| !w.is_empty());
                }
                setup.wanted = number::<u8>(request, "wanted")
                    .map(|w| w.min(5))
                    .or(setup.wanted);
                setup.invincible = number::<u8>(request, "invincible")
                    .map(|on| on != 0)
                    .or(setup.invincible);
                setup.vehicle = number(request, "vehicle").or(setup.vehicle);
                setup.weapon = number(request, "weapon").or(setup.weapon);
                return Ok(false);
            }
            other => return Err(format!("the HUD asked for something unknown: {other:?}")),
        }
        if let Some(text) = also {
            scenes::toast_in_game(app, text);
        }
        Ok(true)
    }

    /// One round: take a request if there is one, then say what's current.
    fn tick(&mut self, app: &SharedApp) -> anyhow::Result<bool> {
        let dir = crate::commands::lock_app(app)
            .config
            .vicehook_plugin_dir
            .clone();
        let Some(dir) = dir.filter(|d| d.is_dir()) else {
            return Ok(false);
        };
        let folder = dir.join(FOLDER);
        if self.prepared.as_ref().is_none_or(|(at, _)| *at != folder) {
            self.prepare(app, &folder)?;
        }
        let mut changed = false;
        let path = folder.join("request.txt");
        if let Ok(text) = std::fs::read_to_string(&path) {
            std::fs::remove_file(&path)?;
            let asked = Instant::now();
            let result = self.answer(app, &parse(&text));
            changed = !matches!(result, Ok(false));
            // The app's warnings show up in its own window, which is behind
            // the game right now.
            let warning = match result {
                Err(e) => Some(e),
                Ok(_) => crate::commands::lock_app(app)
                    .message
                    .as_ref()
                    .filter(|(_, kind, at)| {
                        *at >= asked && matches!(kind, MessageKind::Warn | MessageKind::Error)
                    })
                    .map(|(text, _, _)| text.clone()),
            };
            if let Some(text) = warning {
                scenes::toast_in_game(app, text.replace('"', "'"));
            }
        }
        self.publish(app, &folder)?;
        Ok(changed)
    }
}

/// Starts the bridge on its own thread: answering a request can take a plugin
/// round-trip, which telemetry must never wait for.
pub fn spawn(handle: tauri::AppHandle, app: SharedApp) {
    use tauri::Emitter as _;
    let run = move || {
        let mut bridge = Bridge::default();
        loop {
            match bridge.tick(&app) {
                Ok(changed) => {
                    bridge.failed = false;
                    if changed {
                        let _ = handle.emit("app-state-changed", ());
                    }
                }
                // Once per run of failures: a folder that can't be written
                // would otherwise fill the log.
                Err(e) if !bridge.failed => {
                    bridge.failed = true;
                    crate::error_log::record(
                        crate::error_log::LogLevel::Warn,
                        "hud_bridge",
                        format!("the in-game HUD's files couldn't be kept up to date: {e:#}"),
                    );
                }
                Err(_) => {}
            }
            std::thread::sleep(if bridge.failed { HEARTBEAT } else { POLL });
        }
    };
    if let Err(e) = std::thread::Builder::new()
        .name("vicebench-hud-bridge".into())
        .spawn(run)
    {
        crate::error_log::record(
            crate::error_log::LogLevel::Error,
            "hud_bridge",
            format!(
                "the in-game HUD's thread failed to start ({e}) — the HUD can't record or save"
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::commands::tests::hermetic_app;

    const HERE: &str = "x=10.5\ny=-20.25\nz=30\nheading=1.5\n";

    fn ask(bridge: &mut Bridge, app: &SharedApp, request: &str) {
        bridge.answer(app, &parse(request)).unwrap();
    }

    fn with_route(app: &SharedApp, legs: &[u64]) {
        let mut t_ms = 0;
        let mut stops = vec![crate::input_macro::CamWaypoint::default()];
        for leg in legs {
            t_ms += leg;
            stops.push(crate::input_macro::CamWaypoint {
                t_ms,
                ..Default::default()
            });
        }
        app.lock().unwrap().pending_macro = Some(Macro {
            category: "Freecam".to_string(),
            cam_waypoints: stops,
            ..Macro::default()
        });
    }

    #[test]
    fn a_saved_orbit_becomes_a_numbered_scene_that_starts_where_it_was_made() {
        let scenes_dir = tempfile::tempdir().unwrap();
        let app = hermetic_app();
        app.lock().unwrap().config.scenes_dir = scenes_dir.path().to_path_buf();
        let mut bridge = Bridge {
            began: spot(&parse(HERE)),
            orbit: true,
            ..Bridge::default()
        };
        ask(&mut bridge, &app, "action=setup\nweather=am_rain\n");
        ask(&mut bridge, &app, "action=setup\nwanted=3\n");
        for expected in ["Orbit 1", "Orbit 2"] {
            with_route(&app, &[3000, 3000]);
            ask(&mut bridge, &app, "action=save\n");
            let a = app.lock().unwrap();
            assert!(a.pending_macro.is_none());
            let (_, saved) = a.scenes.iter().find(|(_, m)| m.name == expected).unwrap();
            let state = saved.scene_state.as_ref().unwrap();
            assert_eq!((state.x, state.y, state.z), (10.5, -20.25, 30.0));
            assert_eq!(state.weather, "am_rain");
            assert!(state.weather_frozen);
            assert_eq!(state.captured_wanted_level, Some(3));
        }
    }

    #[test]
    fn a_vehicle_goes_on_one_scene_and_only_when_runs_can_spawn_it() {
        let mut bridge = Bridge {
            began: spot(&parse(HERE)),
            ..Bridge::default()
        };
        bridge.setup.vehicle = Some(7);
        bridge.setup.weapon = Some(9);
        let mut first = Macro::default();
        assert!(bridge.finish(&mut first, true).is_none());
        let state = first.scene_state.unwrap();
        assert_eq!(
            (state.vehicle_model_key, state.weapon_hash),
            (Some(7), Some(9))
        );

        let mut second = Macro::default();
        assert!(bridge.finish(&mut second, true).is_none());
        let state = second.scene_state.unwrap();
        assert_eq!((state.vehicle_model_key, state.weapon_hash), (None, None));

        bridge.setup.vehicle = Some(7);
        let mut third = Macro::default();
        assert!(
            bridge
                .finish(&mut third, false)
                .unwrap()
                .contains("Kerosene")
        );
        assert_eq!(third.scene_state.unwrap().vehicle_model_key, None);
    }

    /// Replayed keys only make sense from where they were pressed.
    #[test]
    fn a_start_point_moves_a_camera_route_but_never_a_recording() {
        let app = hermetic_app();
        let mut bridge = Bridge {
            began: spot(&parse("x=1\ny=2\nz=3\nheading=0\n")),
            ..Bridge::default()
        };
        ask(&mut bridge, &app, &format!("action=start_point\n{HERE}"));
        let mut recording = Macro::default();
        bridge.finish(&mut recording, true);
        assert_eq!(recording.scene_state.unwrap().x, 1.0);

        let mut route = Macro {
            category: "Freecam".to_string(),
            ..Macro::default()
        };
        bridge.finish(&mut route, true);
        assert_eq!(route.scene_state.unwrap().x, 10.5);
    }

    #[test]
    fn a_scene_begun_at_a_mapped_place_remembers_which() {
        let app = hermetic_app();
        let mut bridge = Bridge::default();
        ask(
            &mut bridge,
            &app,
            &format!("action=arrived\nplace=abc\n{HERE}"),
        );
        bridge.began = spot(&parse("x=11\ny=-20\nz=30\nheading=0\n"));
        let mut near = Macro::default();
        bridge.finish(&mut near, true);
        assert_eq!(
            near.scene_state.unwrap().location_catalog_id.as_deref(),
            Some("abc")
        );
        bridge.began = spot(&parse("x=90\ny=-20\nz=30\nheading=0\n"));
        let mut far = Macro::default();
        bridge.finish(&mut far, true);
        assert_eq!(far.scene_state.unwrap().location_catalog_id, None);
    }

    #[test]
    fn a_route_planned_in_the_game_becomes_a_scene() {
        let scenes_dir = tempfile::tempdir().unwrap();
        let app = hermetic_app();
        app.lock().unwrap().config.scenes_dir = scenes_dir.path().to_path_buf();
        let mut bridge = Bridge::default();
        let car = &crate::vehicle_catalog::all()[0];
        let drive = format!(
            "action=plan\nkind=drive\nname=Ocean Beach drive\npath=0.0,0.0 0.0,300.0 200.0,300.0\nspeed=22.2\nstyle=Fast\nvehicle={}\nweather=am_rain\n",
            car.model_key
        );
        ask(&mut bridge, &app, &drive);
        ask(&mut bridge, &app, &drive);
        ask(
            &mut bridge,
            &app,
            "action=plan\nkind=fly\nname=Port flight\npath=0,0 0,100 0,200\nspeed=15\nheight=40\nend_height=100\nlook=spot\nspot=50,50\n",
        );
        {
            let a = app.lock().unwrap();
            let named = |name: &str| {
                a.scenes
                    .iter()
                    .find(|(_, m)| m.name == name)
                    .unwrap()
                    .1
                    .clone()
            };
            named("Ocean Beach drive 2");
            let scene = named("Ocean Beach drive");
            assert_eq!(scene.drive_style, DriveStyle::Fast);
            assert_eq!(scene.waypoints.len(), 3);
            let state = scene.scene_state.unwrap();
            assert_eq!(state.vehicle_model_key, Some(car.model_key));
            assert_eq!(state.weather, "am_rain");
            let flight = named("Port flight");
            assert_eq!(flight.cam_waypoints[2].above_ground, Some(100.0));
            assert_eq!(flight.cam_waypoints[0].looks_at.unwrap().x, 50.0);
            assert!(bridge.state(&a).contains("planned=3|Port flight\n"));
        }
        // Trying one saves nothing.
        ask(&mut bridge, &app, &drive.replace("=plan", "=try_plan"));
        assert_eq!(app.lock().unwrap().scenes.len(), 3);
        for bad in ["path=1,2 x,4\n", "path=1,2 3,4\nkind=swim\n"] {
            let request = parse(&format!("action=plan\nname=No\nkind=walk\n{bad}"));
            assert!(bridge.answer(&app, &request).is_err());
        }
    }

    #[test]
    fn the_state_carries_the_routes_legs() {
        let app = hermetic_app();
        with_route(&app, &[3000, 4250]);
        let state = Bridge::default().state(&app.lock().unwrap());
        assert!(
            state.contains("pending=route\nstops=3\nlegs=3000,4250\n"),
            "{state}"
        );
        assert!(state.starts_with("hidden=0\n"), "{state}");
        assert!(state.contains("menu_key=220\nmenu_label=\\\n"), "{state}");
    }

    #[test]
    fn a_request_is_read_once_and_the_folder_is_filled() {
        let dir = tempfile::tempdir().unwrap();
        let app = hermetic_app();
        app.lock().unwrap().config.vicehook_plugin_dir = Some(dir.path().to_path_buf());
        let mut bridge = Bridge::default();
        bridge.tick(&app).unwrap();
        let folder = dir.path().join(FOLDER);
        assert!(folder.join("row.png").is_file());
        assert!(folder.join("state.txt").is_file());
        let catalog = std::fs::read_to_string(folder.join("catalog.txt")).unwrap();
        for (kind, least) in [("v|", 327), ("w|", 130), ("p|", 1860)] {
            let n = catalog.lines().filter(|l| l.starts_with(kind)).count();
            assert_eq!(n, least, "{kind}");
        }

        std::fs::write(folder.join("request.txt"), "action=setup\nwanted=4\n").unwrap();
        assert!(!bridge.tick(&app).unwrap());
        assert!(!folder.join("request.txt").exists());
        assert_eq!(bridge.setup.wanted, Some(4));

        // Given back to the game: the next scenes don't ask for one.
        ask(&mut bridge, &app, "action=setup\nweather=am_rain\n");
        assert_eq!(bridge.setup.weather.as_deref(), Some("am_rain"));
        ask(&mut bridge, &app, "action=setup\nwanted=2\n");
        assert!(bridge.setup.weather.is_some());
        ask(&mut bridge, &app, "action=setup\nweather=\n");
        assert_eq!(bridge.setup.weather, None);
    }

    #[test]
    fn every_default_key_name_has_a_virtual_key() {
        assert_eq!(virtual_key("F1"), Some(0x70));
        assert_eq!(virtual_key("F11"), Some(0x7A));
        assert_eq!(virtual_key("KeyM"), Some(0x4D));
        assert_eq!(virtual_key("Num5"), Some(0x35));
        assert_eq!(virtual_key("Insert"), Some(0x2D));
        assert_eq!(virtual_key("nonsense"), None);
        assert_eq!(crate::input_macro::key_cap("PageUp"), "PgUp");
    }
}
