//! Drives the standalone `vicehook-plugin` companion (`ViceBenchNatives.asi`,
//! `vicehook-plugin/`) over its file-based command protocol:
//! write `vicebench-command.json`, wait for `vicebench-result.json`,
//! read and clean up both. vicebench never touches the game's memory or
//! process directly -- every effect goes through the plugin's own native
//! calls, and this module's only job is passing along a small JSON command
//! and waiting for a small JSON answer.
//!
//! The plugin isn't always running (it may not be built yet, not loaded, or
//! the game may not be up), so every call here times out and returns a
//! clear error instead of hanging indefinitely. The plugin also stamps
//! `vicebench-ack.json` the moment it consumes a command, so a timeout can
//! say which failure it is: no ack means the plugin never saw the command
//! (not built/loaded, or the game isn't running), while an ack means it was
//! loaded and saw this command but never answered (paused game, or a
//! stuck/crashed script fiber).

use std::{
    path::Path,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::input_macro::{SceneState, Standing};

const COMMAND_FILE: &str = "vicebench-command.json";
const RESULT_FILE: &str = "vicebench-result.json";
// Stamped by the plugin the instant it consumes a command ({"consumed_at":
// unix seconds}), before the command runs. Purely diagnostic: on a timeout
// it tells "loaded but stuck" (ack present) from "never loaded" (no ack).
const ACK_FILE: &str = "vicebench-ack.json";
const POLL_INTERVAL: Duration = Duration::from_millis(50);
// The plugin only checks for a command every ~15 frames (see its own
// uiMain), so at a stuttery 5 fps that's up to 3s already -- padded here
// so a heavy scene's low frame rate doesn't read as "plugin not running".
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);
// A teleport holds the player still until the ground at the far end has
// loaded: up to 3 s for a captured spot, and up to about 15 s when the plugin
// also has to find the height, or bring the player back (see landing.h).
const TELEPORT_TIMEOUT: Duration = Duration::from_secs(10);
const GROUND_TELEPORT_TIMEOUT: Duration = Duration::from_secs(25);
// Up to 5 s for the model to load, on top of two landings.
const SEAT_TIMEOUT: Duration = Duration::from_secs(20);

/// The plugin says it has a command as soon as it sees it, however long that then
/// takes. Without a word for this long, it isn't loaded.
const HEARD_TIMEOUT: Duration = Duration::from_secs(10);

/// Serializes command round-trips. The plugin protocol uses fixed filenames
/// (`vicebench-command.json` / `vicebench-result.json`), so two concurrent
/// calls (e.g. a weapon capture racing a checkpoint teleport) would interleave
/// their command/result files and produce wrong results or spurious timeouts.
/// This lock makes them run one at a time.
static COMMAND_LOCK: Mutex<()> = Mutex::new(());

/// Nothing came back from the game.
#[derive(Debug)]
struct NoAnswer {
    /// The plugin took the command, so it's there.
    heard: bool,
    says: String,
}
impl std::fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.says)
    }
}
impl std::error::Error for NoAnswer {}

/// Whether the plugin in the game answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answers {
    Yes,
    /// It's there, but the game isn't running its plugins now, as in a menu.
    Later,
    No,
}

/// Asks the plugin something harmless.
pub fn answers(plugin_dir: &Path) -> Answers {
    let ask = json!({"action": "get_position"});
    match send_command(plugin_dir, &ask, DEFAULT_TIMEOUT) {
        Ok(_) => Answers::Yes,
        Err(e) => match e.downcast_ref::<NoAnswer>() {
            // Saying it can't is an answer. So is one that can't be read.
            None => Answers::Yes,
            Some(NoAnswer { heard: true, .. }) => Answers::Later,
            Some(_) => Answers::No,
        },
    }
}

/// Writes `command` as `vicebench-command.json` in `plugin_dir`, polls for
/// `vicebench-result.json` to appear, parses and returns it, then deletes
/// both files. An error here means the plugin reported `"ok": false` itself
/// (its own `message` field is included), returned a malformed result (no
/// boolean `"ok"` flag), or nothing came back within `timeout` -- in which
/// case the plugin's `vicebench-ack.json` stamp says whether it never saw
/// the command (not loaded / game not running) or saw it but never returned
/// a result (loaded but stuck).
fn send_command(plugin_dir: &Path, command: &Value, timeout: Duration) -> Result<Value> {
    // Serialize round-trips (see COMMAND_LOCK). Recover from poisoning so a
    // panic in one call doesn't brick every later call.
    let _guard = COMMAND_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !plugin_dir.is_dir() {
        bail!(NoAnswer {
            heard: false,
            says: format!(
                "the ViceBenchNatives plugin folder doesn't exist: {}",
                plugin_dir.display()
            ),
        });
    }
    let command_path = plugin_dir.join(COMMAND_FILE);
    let result_path = plugin_dir.join(RESULT_FILE);
    let ack_path = plugin_dir.join(ACK_FILE);
    let post = || -> Result<()> {
        // A stale result/ack from an earlier, unrelated call would otherwise
        // masquerade as this command's own answer -- confirm removal actually
        // took rather than ignoring a transient failure (e.g. antivirus briefly
        // holding the file open).
        crate::store_util::clear_stale_file(&result_path, Duration::from_millis(200))
            .context("clearing a stale result from an earlier call")?;
        crate::store_util::clear_stale_file(&ack_path, Duration::from_millis(200))
            .context("clearing a stale ack from an earlier call")?;

        // Atomic (tmp + rename), same as the result/ack side: the plugin polls
        // this exact path on its own timer, so a plain write leaves a window
        // where it could read a partially-written command.
        crate::store_util::write_atomic(&command_path, &serde_json::to_vec(command)?)
            .with_context(|| format!("writing {}", command_path.display()))?;
        Ok(())
    };
    post().map_err(|e| NoAnswer {
        heard: false,
        says: format!("{e:#}"),
    })?;

    let started = Instant::now();
    loop {
        if result_path.is_file() {
            // Give the plugin's own atomic rename a brief moment to settle before reading.
            thread::sleep(Duration::from_millis(20));
            let text = std::fs::read_to_string(&result_path)
                .with_context(|| format!("reading {}", result_path.display()))?;
            let _ = std::fs::remove_file(&result_path);
            let value: Value = serde_json::from_str(&text)
                .with_context(|| format!("parsing {}", result_path.display()))?;
            // Require an explicit `"ok": true` — the plugin always stamps the
            // flag (its writeResult writes `ok: true|false` plus a message),
            // so a result missing it, or carrying a non-boolean, is malformed;
            // treating that as success would hide a truncated or broken answer.
            match value.get("ok").and_then(Value::as_bool) {
                Some(true) => return Ok(value),
                Some(false) => {
                    let message = value
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("the plugin reported failure");
                    if message.starts_with("unknown action") {
                        bail!(
                            "the plugin in the game is older than this version of VIceBench. Update it in App settings and restart the game"
                        );
                    }
                    bail!("{message}");
                }
                _ => bail!("the plugin returned a result without a boolean \"ok\" flag"),
            }
        }
        let heard = ack_path.is_file();
        if started.elapsed()
            > if heard {
                timeout
            } else {
                timeout.min(HEARD_TIMEOUT)
            }
        {
            let _ = std::fs::remove_file(&command_path);
            // An ack means the plugin was loaded and consumed this command
            // but never got around to writing a result -- a paused game or a
            // stuck/crashed script fiber, not a missing plugin. Read the ack
            // before deleting it so the error can quote when it was consumed.
            if ack_path.is_file() {
                let consumed_at = std::fs::read_to_string(&ack_path)
                    .ok()
                    .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                    .and_then(|value| value.get("consumed_at").and_then(Value::as_i64))
                    .map(|secs| {
                        chrono::DateTime::<chrono::Utc>::from_timestamp(secs, 0)
                            .map(|dt| {
                                dt.with_timezone(&chrono::Local)
                                    .format("%Y-%m-%d %H:%M:%S")
                                    .to_string()
                            })
                            .unwrap_or_else(|| format!("{secs} unix seconds"))
                    });
                let _ = std::fs::remove_file(&ack_path);
                bail!(NoAnswer {
                    heard: true,
                    says: format!(
                        "ViceBenchNatives consumed the command{} but never returned a result within {:.1}s — is the game paused, or is the plugin stuck or crashed?",
                        consumed_at
                            .map(|t| format!(" (ack at {t})"))
                            .unwrap_or_default(),
                        timeout.as_secs_f32()
                    ),
                });
            }
            bail!(NoAnswer {
                heard: false,
                says: format!(
                    "the game didn't answer in {:.0} seconds. It needs the VIceBench plugin. Install it in App settings. If it's installed, restart the game",
                    started.elapsed().as_secs_f32()
                ),
            });
        }
        thread::sleep(POLL_INTERVAL);
    }
}

pub fn teleport(plugin_dir: &Path, x: f32, y: f32, z: f32, heading: Option<f32>) -> Result<()> {
    let mut command = json!({"action": "teleport", "x": x, "y": y, "z": z});
    if let Some(h) = heading {
        command["heading"] = json!(h);
    }
    send_command(plugin_dir, &command, TELEPORT_TIMEOUT)?;
    Ok(())
}

/// Teleports to a map position with no known height: the plugin finds the
/// ground and lands the player (and the vehicle they're in) on it. Returns
/// where they ended up as `(x, y, z, heading)`. An error when the ground never
/// loaded, in which case the plugin has already put them back.
pub fn teleport_to_ground(plugin_dir: &Path, x: f32, y: f32) -> Result<(f32, f32, f32, f32)> {
    let value = send_command(
        plugin_dir,
        &json!({"action": "teleport", "x": x, "y": y, "ground": true}),
        GROUND_TELEPORT_TIMEOUT,
    )?;
    position_from(&value)
}

/// [`teleport_to_ground`] on foot, whatever the player is sitting in, facing
/// `heading`: the start of a walk or a flight planned on the map.
fn stand_on_ground(plugin_dir: &Path, x: f32, y: f32, heading: f32) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({
            "action": "teleport", "x": x, "y": y, "ground": true,
            "on_foot": true, "heading": heading,
        }),
        GROUND_TELEPORT_TIMEOUT,
    )?;
    Ok(())
}

/// What stands at a spot on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    /// The ground, or the water on it.
    pub z: f32,
    /// The highest thing along the line that was asked about.
    pub top: f32,
}

/// Takes the player to a spot and looks along the line through it, `reach`
/// metres both ways.
pub fn survey_ground(
    plugin_dir: &Path,
    at: (f32, f32),
    way: (f32, f32),
    reach: f32,
    (step, steps): (usize, usize),
) -> Result<Surface> {
    let value = send_command(
        plugin_dir,
        &json!({
            "action": "survey_ground", "x": at.0, "y": at.1,
            "dx": way.0, "dy": way.1, "reach": reach,
            "step": step, "steps": steps,
        }),
        GROUND_TELEPORT_TIMEOUT,
    )?;
    let number = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_f64)
            .map(|v| v as f32)
            .with_context(|| format!("result had no numeric \"{name}\""))
    };
    Ok(Surface {
        z: number("z")?,
        top: number("top")?,
    })
}

fn set_weather(plugin_dir: &Path, weather_id: &str, frozen: bool) -> Result<()> {
    let answer = send_command(
        plugin_dir,
        &json!({"action": "set_weather", "name": weather_id, "frozen": frozen}),
        DEFAULT_TIMEOUT,
    )?;
    // Not worth calling a run off for, but not to be a mystery either.
    if answer["message"] == "the game kept its own weather" {
        crate::error_log::record(
            crate::error_log::LogLevel::Warn,
            "vicehook_plugin",
            format!("the game didn't take the weather {weather_id} and kept its own"),
        );
    }
    Ok(())
}

pub fn clear_wanted_level(plugin_dir: &Path) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({"action": "clear_wanted_level"}),
        DEFAULT_TIMEOUT,
    )?;
    Ok(())
}

/// Sets the player's wanted level to a specific captured value, mirroring
/// position/weapon/vehicle — called by `apply_scene_state` for a scene whose
/// `SceneState::captured_wanted_level` is `Some`, in place of the older
/// `clear_wanted_level` on/off toggle.
pub fn set_wanted_level(plugin_dir: &Path, level: u32) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({"action": "set_wanted_level", "level": level}),
        DEFAULT_TIMEOUT,
    )?;
    Ok(())
}

/// Returns the player's current wanted level (0-5 stars). Used by the
/// Scenes tab's "Capture Wanted Level" button — mirrors `get_position`/
/// `get_weapon`'s read-back-from-the-game shape instead of inventing
/// client-side state the game never actually reported.
pub fn get_wanted_level(plugin_dir: &Path) -> Result<u8> {
    let value = send_command(
        plugin_dir,
        &json!({"action": "get_wanted_level"}),
        DEFAULT_TIMEOUT,
    )?;
    value
        .get("wanted_level")
        .and_then(Value::as_u64)
        .map(|v| v as u8)
        .context("result had no numeric \"wanted_level\"")
}

/// Returns (x, y, z, heading) for the player right now. Used by the Scenes
/// tab's "Capture position" button.
pub fn get_position(plugin_dir: &Path) -> Result<(f32, f32, f32, f32)> {
    let value = send_command(
        plugin_dir,
        &json!({"action": "get_position"}),
        DEFAULT_TIMEOUT,
    )?;
    position_from(&value)
}

/// What a camera stop put down now shows: a place, and the pitch and yaw of the
/// camera there, in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub pitch: f32,
    pub yaw: f32,
}

/// The camera's view while one is being flown. Otherwise the player's: level,
/// and the way they face.
pub fn get_view(plugin_dir: &Path) -> Result<View> {
    let value = send_command(
        plugin_dir,
        &json!({"action": "get_position"}),
        DEFAULT_TIMEOUT,
    )?;
    let (x, y, z, heading) = position_from(&value)?;
    let cam = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_f64)
            .map(|v| v as f32)
            .filter(|v| v.is_finite())
    };
    let flown = || {
        Some(View {
            x: cam("cam_x")?,
            y: cam("cam_y")?,
            z: cam("cam_z")?,
            pitch: cam("cam_pitch")?,
            yaw: cam("cam_yaw")?,
        })
    };
    Ok(flown().unwrap_or(View {
        x,
        y,
        z,
        pitch: 0.0,
        yaw: heading.to_degrees(),
    }))
}

/// [`get_position`], and the model being driven when the player is at the
/// wheel. A plugin older than that answer reads as nobody driving.
pub fn get_standing(plugin_dir: &Path) -> Result<Standing> {
    let value = send_command(
        plugin_dir,
        &json!({"action": "get_position"}),
        DEFAULT_TIMEOUT,
    )?;
    Ok(Standing {
        at: position_from(&value)?,
        vehicle: value
            .get("vehicle")
            .and_then(Value::as_str)
            .and_then(|key| key.parse().ok()),
    })
}

/// Puts the player at the wheel of a `model` at an exact spot: the start a
/// recorded drive needs.
fn seat_in_vehicle(plugin_dir: &Path, model: u64, state: &SceneState) -> Result<()> {
    let mut command = json!({
        "action": "seat_in_vehicle",
        "model": model.to_string(),
        "x": state.x, "y": state.y, "z": state.z, "heading": state.heading,
    });
    let mut timeout = SEAT_TIMEOUT;
    if state.from_map {
        command["road"] = json!(true);
        timeout += GROUND_TELEPORT_TIMEOUT;
    }
    send_command(plugin_dir, &command, timeout)?;
    Ok(())
}

/// Sends the car the player is driving to a point, by road, with the game's
/// own driver at the wheel. Returns once it's on its way.
pub fn drive_to(
    plugin_dir: &Path,
    to: (f32, f32, f32),
    speed: f32,
    style: crate::input_macro::DriveStyle,
) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({"action": "drive_to_coord", "x": to.0, "y": to.1, "z": to.2, "speed": speed, "driving_style": style.flags()}),
        DEFAULT_TIMEOUT,
    )?;
    Ok(())
}

/// Hands the player's vehicle to the game's driver for a whole route: through
/// every point without stopping, round and round when `looped`. `false` when
/// the plugin in the game is too old to know how.
pub fn drive_route(
    plugin_dir: &Path,
    path: &[(f32, f32, f32)],
    speed: f32,
    style: crate::input_macro::DriveStyle,
    looped: bool,
) -> Result<bool> {
    let path: Vec<String> = path
        .iter()
        .map(|(x, y, z)| format!("{x:.2},{y:.2},{z:.2}"))
        .collect();
    let command = json!({
        "action": "drive_route",
        "path": path.join(" "),
        "speed": speed,
        "driving_style": style.flags(),
        "loop": looped,
    });
    match send_command(plugin_dir, &command, DEFAULT_TIMEOUT) {
        Ok(_) => Ok(true),
        Err(e) if format!("{e:#}").contains("is older than this version") => Ok(false),
        Err(e) => Err(e),
    }
}

/// How a [`drive_to`] or [`drive_route`] is getting on.
#[derive(Clone, Debug, PartialEq)]
pub struct DriveProgress {
    pub active: bool,
    /// Metres left.
    pub remaining: f32,
    /// How it's going, or how the last one ended ("arrived").
    pub status: String,
}

pub fn drive_progress(plugin_dir: &Path) -> Result<DriveProgress> {
    progress(plugin_dir, "get_drive")
}

/// [`drive_to`] on foot. The plugin finds the height itself.
pub fn walk_to(plugin_dir: &Path, to: (f32, f32), speed: f32) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({"action": "walk_to_coord", "x": to.0, "y": to.1, "speed": speed}),
        DEFAULT_TIMEOUT,
    )?;
    Ok(())
}

pub fn walk_progress(plugin_dir: &Path) -> Result<DriveProgress> {
    progress(plugin_dir, "get_walk")
}

pub fn walk_stop(plugin_dir: &Path) -> Result<()> {
    send_command(plugin_dir, &json!({"action": "walk_stop"}), DEFAULT_TIMEOUT)?;
    Ok(())
}

fn progress(plugin_dir: &Path, action: &str) -> Result<DriveProgress> {
    let value = send_command(plugin_dir, &json!({"action": action}), DEFAULT_TIMEOUT)?;
    Ok(DriveProgress {
        active: value
            .get("active")
            .and_then(Value::as_bool)
            .context("result had no \"active\"")?,
        remaining: value
            .get("remaining")
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as f32,
        status: value
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    })
}

pub fn drive_stop(plugin_dir: &Path) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({"action": "drive_stop"}),
        DEFAULT_TIMEOUT,
    )?;
    Ok(())
}

/// The `(x, y, z, heading)` a plugin answer carries, for every action that
/// reports where the player is.
fn position_from(value: &Value) -> Result<(f32, f32, f32, f32)> {
    let field = |name: &str| -> Result<f32> {
        value
            .get(name)
            .and_then(Value::as_f64)
            .map(|v| v as f32)
            .with_context(|| format!("result had no numeric \"{name}\""))
    };
    Ok((field("x")?, field("y")?, field("z")?, field("heading")?))
}

/// Returns the hash of whichever weapon is currently equipped (only the
/// one weapon, not a full loadout or ammo count). Used by the Scenes tab's
/// "Capture weapon" button; fails if the player is unarmed.
pub fn get_weapon(plugin_dir: &Path) -> Result<u32> {
    let value = send_command(
        plugin_dir,
        &json!({"action": "get_weapon"}),
        DEFAULT_TIMEOUT,
    )?;
    value
        .get("weapon_hash")
        .and_then(Value::as_u64)
        .map(|v| v as u32)
        .context("result had no numeric \"weapon_hash\"")
}

/// Re-equips a weapon by its captured hash (from `get_weapon`, saved in a
/// scene's `weapon_hash`). `pub(crate)` so the picker's "give now" action
/// (`commands::scenes::give_weapon_by_name`) can fire it on demand, the same
/// instant native call `apply_scene_state` below uses at checkpoint time.
pub(crate) fn give_weapon(plugin_dir: &Path, weapon_hash: u32) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({"action": "give_weapon", "weapon_hash": weapon_hash}),
        DEFAULT_TIMEOUT,
    )?;
    Ok(())
}

/// Turns the player's god mode on or off. There's no native or addon call
/// that reads this back, so unlike position/weather/weapon this can only
/// ever be *set*, never *captured* -- callers get the desired value from a
/// plain checkbox the user ticks themselves.
fn set_invincible(plugin_dir: &Path, on: bool) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({"action": "set_invincible", "on": on}),
        DEFAULT_TIMEOUT,
    )?;
    Ok(())
}

/// Detaches the rendered camera into a scripted one, leaving the rest of the
/// game simulating untouched (see the plugin's own doc comment on
/// `freecam.h` for how). `start` is the camera's first
/// pose; `None` tells the plugin to start from wherever the player currently
/// is, which is the common case — a freecam recording usually starts "right
/// here", not at an authored coordinate. `ease` is how closely the camera
/// follows its path (see the plugin's `freecam.h`); `None` leaves that to the
/// plugin. Authoring (no scripted movement happens until
/// `freecam_set` is actually called) always passes `None` here — ease only
/// matters once the camera is actually being driven between waypoints.
pub fn freecam_start(plugin_dir: &Path, start: Option<CamPose>, ease: Option<f32>) -> Result<()> {
    let mut command = json!({"action": "freecam_start"});
    if let Some(pose) = start {
        pose.put(&mut command, "");
    }
    if let Some(ease) = ease {
        command["ease"] = json!(ease);
    }
    send_command(plugin_dir, &command, DEFAULT_TIMEOUT)?;
    Ok(())
}

/// How the camera gets to its next pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CamMove {
    /// Even speed all the way, arriving after this long.
    Glide(Duration),
    /// There at once.
    Cut,
    /// Like a drone: arriving after this long, on to the next pose and how
    /// long that takes without a corner in between, or to a gentle stop.
    Drone(Duration, Option<(CamPose, Duration)>),
}

/// Sends the freecam on to a new pose. Returns as soon as the plugin has it,
/// not when the camera gets there.
pub fn freecam_set(plugin_dir: &Path, pose: CamPose, how: CamMove) -> Result<()> {
    let mut command = json!({"action": "freecam_set"});
    pose.put(&mut command, "");
    match how {
        CamMove::Glide(over) => command["ms"] = json!(over.as_millis() as u64),
        CamMove::Cut => command["cut"] = json!(true),
        CamMove::Drone(over, next) => {
            command["ms"] = json!(over.as_millis() as u64);
            command["smooth"] = json!(true);
            if let Some((next, over)) = next {
                next.put(&mut command, "next_");
                command["next_ms"] = json!(over.as_millis() as u64);
            }
        }
    }
    send_command(plugin_dir, &command, DEFAULT_TIMEOUT)?;
    Ok(())
}

/// Hands the camera back and restores the player ped. Safe to call even if
/// freecam isn't active (the plugin no-ops). Also recoverable in-game with
/// F10 if vicebench itself hangs or crashes mid-session — see the plugin's
/// own doc comment.
pub fn freecam_stop(plugin_dir: &Path) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({"action": "freecam_stop"}),
        DEFAULT_TIMEOUT,
    )?;
    Ok(())
}

/// Shows a short-lived status line in-game (top-left, a few seconds, stacked
/// below the position overlay) so the player can tell a hotkey action landed
/// without alt-tabbing to check vicebench's own toast. Fire-and-forget by
/// design, like `freecam_set`: a failure here (plugin dir unset, plugin not
/// loaded) is cosmetic — the action it's confirming has already happened —
/// so callers should treat this as best-effort and not fail the whole
/// command over a dropped toast. `text` must not contain a literal `"`: the
/// plugin's command parser does no escaping (see its own doc comment).
pub fn show_toast(plugin_dir: &Path, text: &str) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({"action": "show_toast", "text": text}),
        DEFAULT_TIMEOUT,
    )?;
    Ok(())
}

/// A camera pose: world position plus pitch/yaw in degrees. No roll — freecam
/// never tilts the horizon by itself; a planned flight can lean into its turns.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CamPose {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub pitch: f32,
    pub yaw: f32,
    /// Degrees it leans to the right.
    pub roll: f32,
    /// What it keeps in the middle, whatever `pitch` and `yaw` say.
    pub looks_at: Option<(f32, f32, f32)>,
}

impl CamPose {
    /// Its fields in a command, each with `prefix` in front.
    fn put(&self, command: &mut Value, prefix: &str) {
        let mut set = |key: &str, value: f32| command[format!("{prefix}{key}")] = json!(value);
        set("x", self.x);
        set("y", self.y);
        set("z", self.z);
        set("pitch", self.pitch);
        set("yaw", self.yaw);
        if self.roll != 0.0 {
            set("roll", self.roll);
        }
        if let Some((x, y, z)) = self.looks_at {
            set("look_x", x);
            set("look_y", y);
            set("look_z", z);
        }
    }
}

/// Replays a scene's captured starting state: teleport, weather, wanted
/// level, weapon, god mode, in that order, stopping at the first failure.
/// Vehicle spawning isn't here -- it goes through the Kerosene addon (see
/// `kerosene_addon_plugin`), since this bare plugin has no way to turn a
/// vehicle name or model key into a spawnable entity on its own. A scene
/// with no `scene_state` (recorded the old way) should never reach this
/// function -- callers check `Option::is_some` first and fall back to the
/// manual "in position?" confirmation otherwise.
pub fn apply_scene_state(plugin_dir: &Path, state: &SceneState) -> Result<()> {
    if let (true, Some(model)) = (state.seated, state.vehicle_model_key) {
        seat_in_vehicle(plugin_dir, model, state).context("getting in the vehicle")?;
    } else if state.from_map {
        stand_on_ground(plugin_dir, state.x, state.y, state.heading).context("teleport")?;
    } else if state.height_unknown() {
        // Picked from the catalog and never stood on: there's no height to
        // go to, only a point on the map.
        teleport_to_ground(plugin_dir, state.x, state.y).context("teleport")?;
    } else {
        teleport(plugin_dir, state.x, state.y, state.z, Some(state.heading)).context("teleport")?;
    }
    if !state.weather.is_empty() {
        set_weather(plugin_dir, &state.weather, state.weather_frozen).context("set weather")?;
    }
    // A captured specific level wins when present; a scene saved before
    // `captured_wanted_level` existed (or that never captured one) falls
    // back to the older on/off toggle, applying exactly as it always has.
    match state.captured_wanted_level {
        Some(level) => {
            set_wanted_level(plugin_dir, level.into()).context("set wanted level")?;
        }
        None if state.clear_wanted_level => {
            clear_wanted_level(plugin_dir).context("clear wanted level")?;
        }
        None => {}
    }
    if let Some(hash) = state.weapon_hash {
        give_weapon(plugin_dir, hash).context("give weapon")?;
    }
    set_invincible(plugin_dir, state.invincible).context("set invincible")?;
    Ok(())
}

/// Stands in for the plugin: waits for each new command file (contents
/// change between rounds, since `send_command` leaves the command file
/// behind on success), records the raw command text, writes the given
/// result, then waits for `send_command` to consume it before the next
/// round. Returns the recorded command texts via the join handle.
///
/// `pub(crate)` (not nested in `mod tests` below) so `commands::tests` can
/// reuse it for the give-weapon-by-name command's happy-path test instead of
/// forking its own copy of this file-poll protocol.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) fn fake_plugin(
    dir: std::path::PathBuf,
    rounds: usize,
    result: &'static str,
) -> thread::JoinHandle<Vec<String>> {
    thread::spawn(move || {
        let command_path = dir.join(COMMAND_FILE);
        let result_path = dir.join(RESULT_FILE);
        let mut recorded = Vec::new();
        let mut last_command = String::new();
        for _ in 0..rounds {
            // Bounded so a rounds/call mismatch fails the test instead of
            // hanging the join forever.
            let mut waited = 0;
            loop {
                if let Ok(text) = std::fs::read_to_string(&command_path) {
                    // Only accept a complete (parseable) command; a partial
                    // write would fail to parse and be retried.
                    if text != last_command && serde_json::from_str::<Value>(&text).is_ok() {
                        last_command = text;
                        break;
                    }
                }
                waited += 1;
                if waited > 10_000 {
                    panic!("fake plugin timed out waiting for a command");
                }
                thread::sleep(Duration::from_millis(2));
            }
            recorded.push(last_command.clone());
            std::fs::write(&result_path, result.as_bytes()).unwrap();
            // Wait for send_command to read and delete the result before
            // the next round starts.
            let mut waited = 0;
            loop {
                if !result_path.exists() {
                    break;
                }
                waited += 1;
                if waited > 10_000 {
                    panic!("fake plugin timed out waiting for result consumption");
                }
                thread::sleep(Duration::from_millis(2));
            }
        }
        recorded
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::path::PathBuf;

    use super::*;
    use crate::input_macro::SceneState;

    /// Stands in for the plugin's ack stamp: writes `vicebench-ack.json` the
    /// moment the command file appears. Bounded so a failing call can't spin
    /// forever.
    fn stamp_ack_when_command_appears(dir: PathBuf, consumed_at: i64) -> thread::JoinHandle<()> {
        thread::spawn(move || {
            let command_path = dir.join(COMMAND_FILE);
            let ack_path = dir.join(ACK_FILE);
            for _ in 0..5_000 {
                if command_path.is_file() {
                    std::fs::write(&ack_path, format!(r#"{{"consumed_at":{consumed_at}}}"#))
                        .unwrap();
                    return;
                }
                thread::sleep(Duration::from_millis(2));
            }
        })
    }

    /// The command write goes through `store_util::write_atomic` (temp+rename):
    /// a blocked temp write fails without touching the previous command file,
    /// and a successful write leaves no `.tmp` sibling. Before the fix the
    /// direct write ignored the blocked `.tmp` path, overwrote the old command
    /// and returned `Ok`.
    #[test]
    fn command_write_is_atomic_and_preserves_the_previous_command_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let command_path = dir.path().join(COMMAND_FILE);
        std::fs::write(&command_path, r#"{"action":"old"}"#).unwrap();

        let blocker = dir.path().join(format!("{COMMAND_FILE}.tmp"));
        std::fs::create_dir_all(&blocker).unwrap();
        let err = crate::store_util::write_atomic(
            &command_path,
            &serde_json::to_vec(&json!({"action": "teleport"})).unwrap(),
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("writing") || err.contains("moving"),
            "unexpected error: {err}"
        );
        assert_eq!(
            std::fs::read_to_string(&command_path).unwrap(),
            r#"{"action":"old"}"#,
            "failed write must keep the previous command file untouched"
        );

        std::fs::remove_dir_all(&blocker).unwrap();
        let new_command = json!({"action": "teleport", "x": 1.0});
        crate::store_util::write_atomic(&command_path, &serde_json::to_vec(&new_command).unwrap())
            .unwrap();
        let on_disk: Value =
            serde_json::from_str(&std::fs::read_to_string(&command_path).unwrap()).unwrap();
        assert_eq!(on_disk, new_command);
        assert!(!blocker.exists(), "rename must consume the temp file");
    }

    #[test]
    fn send_command_errors_when_plugin_dir_missing() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("no-such-plugin-folder");
        let err = send_command(
            &missing,
            &json!({"action": "get_position"}),
            DEFAULT_TIMEOUT,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("doesn't exist"), "unexpected error: {err}");
    }

    #[test]
    fn send_command_round_trip_returns_result_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 1, r#"{"ok":true,"x":1.5}"#);
        let value = send_command(
            dir.path(),
            &json!({"action": "get_position"}),
            DEFAULT_TIMEOUT,
        )
        .unwrap();
        assert_eq!(value.get("x").and_then(Value::as_f64), Some(1.5));
        let recorded = plugin.join().unwrap();
        assert_eq!(recorded.len(), 1);
        assert_eq!(
            recorded[0],
            serde_json::to_string(&json!({"action": "get_position"})).unwrap()
        );
        // The result file is consumed; a stale one must not survive the call.
        assert!(!dir.path().join(RESULT_FILE).exists());
    }

    /// A result file left over from an earlier, unrelated call must never be
    /// returned as this call's answer: `send_command` has to actually clear
    /// it (not just attempt to and move on) before it starts polling.
    /// The command file write goes through `store_util::write_atomic`
    /// (tmp + rename), same as the result/ack side -- a plain write would
    /// leave a window where the plugin's own poll could read a truncated
    /// command. A successful call must not leave the `.tmp` sibling behind.
    #[test]
    fn send_command_writes_the_command_file_with_no_leftover_tmp() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 1, r#"{"ok":true}"#);
        send_command(
            dir.path(),
            &json!({"action": "get_position"}),
            DEFAULT_TIMEOUT,
        )
        .unwrap();
        plugin.join().unwrap();
        assert!(dir.path().join(COMMAND_FILE).is_file());
        let mut tmp_name = COMMAND_FILE.to_string();
        tmp_name.push_str(".tmp");
        assert!(!dir.path().join(tmp_name).exists());
    }

    #[test]
    fn send_command_ignores_a_stale_result_left_from_an_earlier_call() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(RESULT_FILE), r#"{"ok":true,"x":999.0}"#).unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 1, r#"{"ok":true,"x":1.5}"#);
        let value = send_command(
            dir.path(),
            &json!({"action": "get_position"}),
            DEFAULT_TIMEOUT,
        )
        .unwrap();
        assert_eq!(
            value.get("x").and_then(Value::as_f64),
            Some(1.5),
            "must return the fresh result, not the stale leftover"
        );
        plugin.join().unwrap();
    }

    #[test]
    fn send_command_propagates_plugin_failure_message() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(
            dir.path().to_path_buf(),
            1,
            r#"{"ok":false,"message":"boom"}"#,
        );
        let err = send_command(dir.path(), &json!({"action": "teleport"}), DEFAULT_TIMEOUT)
            .unwrap_err()
            .to_string();
        assert_eq!(err, "boom");
        plugin.join().unwrap();
    }

    #[test]
    fn send_command_failure_without_message_uses_default() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 1, r#"{"ok":false}"#);
        let err = send_command(dir.path(), &json!({"action": "teleport"}), DEFAULT_TIMEOUT)
            .unwrap_err()
            .to_string();
        assert_eq!(err, "the plugin reported failure");
        plugin.join().unwrap();
    }

    /// A result with no boolean `"ok"` flag is malformed, not a success: the
    /// plugin always stamps the flag, so a missing one means a truncated or
    /// broken answer that must not read as "the command worked".
    #[test]
    fn send_command_rejects_result_without_ok_flag() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 1, r#"{"x":1.5}"#);
        let err = send_command(
            dir.path(),
            &json!({"action": "get_position"}),
            DEFAULT_TIMEOUT,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("without a boolean"), "unexpected error: {err}");
        plugin.join().unwrap();
    }

    #[test]
    fn send_command_rejects_malformed_result() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 1, "not json at all");
        let err = send_command(dir.path(), &json!({"action": "teleport"}), DEFAULT_TIMEOUT)
            .unwrap_err()
            .to_string();
        assert!(err.contains("parsing"), "unexpected error: {err}");
        plugin.join().unwrap();
    }

    #[test]
    fn a_stop_shows_what_the_flown_camera_does() {
        let view = |answer| {
            let dir = tempfile::tempdir().unwrap();
            let plugin = fake_plugin(dir.path().to_path_buf(), 1, answer);
            let view = get_view(dir.path()).unwrap();
            plugin.join().unwrap();
            view
        };
        let flown = view(
            r#"{"ok":true,"x":1,"y":2,"z":3,"heading":0,"cam_x":10,"cam_y":20,"cam_z":30,"cam_pitch":-15,"cam_yaw":90}"#,
        );
        assert_eq!(
            flown,
            View {
                x: 10.0,
                y: 20.0,
                z: 30.0,
                pitch: -15.0,
                yaw: 90.0
            }
        );
        // On foot, or with a plugin that doesn't know about flying.
        let stood = view(r#"{"ok":true,"x":1,"y":2,"z":3,"heading":0}"#);
        assert_eq!((stood.x, stood.pitch, stood.yaw), (1.0, 0.0, 0.0));
    }

    #[test]
    fn send_command_times_out_with_no_ack_says_plugin_never_saw_command() {
        let dir = tempfile::tempdir().unwrap();
        let err = send_command(
            dir.path(),
            &json!({"action": "teleport"}),
            Duration::from_millis(150),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("didn't answer"), "unexpected error: {err}");
        // The command file is cleaned up on timeout so a later plugin load
        // can't act on a stale command.
        assert!(!dir.path().join(COMMAND_FILE).exists());
    }

    #[test]
    fn send_command_timeout_with_ack_quotes_consumed_at() {
        let dir = tempfile::tempdir().unwrap();
        let acker = stamp_ack_when_command_appears(dir.path().to_path_buf(), 1_700_000_000);
        let err = send_command(
            dir.path(),
            &json!({"action": "teleport"}),
            Duration::from_millis(500),
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("consumed the command"),
            "unexpected error: {err}"
        );
        assert!(err.contains("ack at"), "unexpected error: {err}");
        acker.join().unwrap();
        // The ack is consumed (deleted) so it can't masquerade as a later
        // command's.
        assert!(!dir.path().join(ACK_FILE).exists());
    }

    #[test]
    fn send_command_clears_stale_result_and_ack_before_calling() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(RESULT_FILE),
            r#"{"ok":false,"message":"stale"}"#,
        )
        .unwrap();
        std::fs::write(dir.path().join(ACK_FILE), r#"{"consumed_at":1}"#).unwrap();
        // No plugin answers, so this must time out with the "didn't answer"
        // error -- not read the stale result ("boom"-style failure) or the
        // stale ack ("consumed the command").
        let err = send_command(
            dir.path(),
            &json!({"action": "teleport"}),
            Duration::from_millis(150),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("didn't answer"), "unexpected error: {err}");
        assert!(!dir.path().join(RESULT_FILE).exists());
        assert!(!dir.path().join(ACK_FILE).exists());
    }

    /// A stale result/ack that can't be removed for a real reason (not
    /// "missing") must fail the call instead of proceeding — the protocol has
    /// no sequence number, so a leftover result from an earlier call could be
    /// read as this command's answer. A directory at the result path makes
    /// removal fail deterministically (deleting a directory is not NotFound).
    /// Pre-fix the removal was best-effort (`let _ =`), so the call proceeded,
    /// wrote the command, and timed out with "didn't answer" instead.
    #[test]
    fn send_command_bails_when_a_stale_file_cannot_be_cleared() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(RESULT_FILE)).unwrap();
        let err = send_command(
            dir.path(),
            &json!({"action": "teleport"}),
            Duration::from_millis(150),
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("clearing a stale result from an earlier call"),
            "unexpected error: {err}"
        );
        // The call bailed before landing the command — nothing was written.
        assert!(!dir.path().join(COMMAND_FILE).exists());
    }

    #[test]
    fn teleport_to_ground_sends_no_height_and_returns_where_the_player_landed() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(
            dir.path().to_path_buf(),
            1,
            r#"{"ok":true,"x":10.0,"y":20.0,"z":87.5,"heading":1.5,"water":false,"message":"teleported"}"#,
        );
        let landed = teleport_to_ground(dir.path(), 10.0, 20.0).unwrap();
        assert_eq!(landed, (10.0, 20.0, 87.5, 1.5));
        let sent: Value = serde_json::from_str(&plugin.join().unwrap()[0]).unwrap();
        assert_eq!(sent["ground"], json!(true));
        assert!(
            sent.get("z").is_none(),
            "an unknown height is not sent: {sent}"
        );
    }

    /// A start picked from the catalog without a landing has no height. It
    /// must look for the ground, never go to z 0.
    #[test]
    fn a_catalog_start_with_no_height_looks_for_the_ground() {
        for (catalog_id, z, wants_ground) in [
            (Some("place-1".to_string()), 0.0, true),
            (Some("place-1".to_string()), 42.0, false),
            (None, 0.0, false),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let plugin = fake_plugin(
                dir.path().to_path_buf(),
                2,
                r#"{"ok":true,"x":1.0,"y":2.0,"z":3.0,"heading":0.0}"#,
            );
            let state = SceneState {
                x: 1.0,
                y: 2.0,
                z,
                location_catalog_id: catalog_id,
                ..SceneState::default()
            };
            apply_scene_state(dir.path(), &state).unwrap();
            let sent: Value = serde_json::from_str(&plugin.join().unwrap()[0]).unwrap();
            assert_eq!(sent["action"], json!("teleport"));
            assert_eq!(sent.get("ground").is_some(), wants_ground, "{sent}");
        }
    }

    #[test]
    fn teleport_sends_position_and_optional_heading() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 2, r#"{"ok":true}"#);
        teleport(dir.path(), 1.0, 2.0, 3.0, Some(4.5)).unwrap();
        teleport(dir.path(), 1.0, 2.0, 3.0, None).unwrap();
        let recorded = plugin.join().unwrap();
        assert_eq!(recorded.len(), 2);
        let with_heading: Value = serde_json::from_str(&recorded[0]).unwrap();
        assert_eq!(
            with_heading.get("action").and_then(Value::as_str),
            Some("teleport"),
        );
        assert_eq!(with_heading.get("x").and_then(Value::as_f64), Some(1.0));
        assert_eq!(with_heading.get("z").and_then(Value::as_f64), Some(3.0));
        assert_eq!(
            with_heading.get("heading").and_then(Value::as_f64),
            Some(4.5),
        );
        let without_heading: Value = serde_json::from_str(&recorded[1]).unwrap();
        assert!(without_heading.get("heading").is_none());
    }

    #[test]
    fn freecam_start_sends_pose_only_when_given_one() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 2, r#"{"ok":true}"#);
        freecam_start(
            dir.path(),
            Some(CamPose {
                x: 1.0,
                y: 2.0,
                z: 3.0,
                pitch: -10.0,
                yaw: 90.0,
                ..CamPose::default()
            }),
            Some(0.3),
        )
        .unwrap();
        freecam_start(dir.path(), None, None).unwrap();
        let recorded = plugin.join().unwrap();
        assert_eq!(recorded.len(), 2);
        let with_pose: Value = serde_json::from_str(&recorded[0]).unwrap();
        assert_eq!(
            with_pose.get("action").and_then(Value::as_str),
            Some("freecam_start"),
        );
        assert_eq!(with_pose.get("x").and_then(Value::as_f64), Some(1.0));
        assert_eq!(with_pose.get("yaw").and_then(Value::as_f64), Some(90.0));
        // `ease` is an f32: serde_json widens it when rendering (0.3f32 →
        // 0.30000001192092896), so compare back through f32 instead of
        // hardcoding the widened literal.
        assert_eq!(
            with_pose
                .get("ease")
                .and_then(Value::as_f64)
                .map(|v| v as f32),
            Some(0.3)
        );
        let without_pose: Value = serde_json::from_str(&recorded[1]).unwrap();
        assert_eq!(
            without_pose.get("action").and_then(Value::as_str),
            Some("freecam_start"),
        );
        assert!(without_pose.get("x").is_none());
        assert!(without_pose.get("pitch").is_none());
        assert!(without_pose.get("ease").is_none());
    }

    #[test]
    fn a_drone_is_told_what_comes_next() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 1, r#"{"ok":true}"#);
        let next = CamPose {
            x: 100.0,
            looks_at: Some((5.0, 6.0, 7.0)),
            ..CamPose::default()
        };
        let pose = CamPose {
            roll: 4.0,
            ..CamPose::default()
        };
        let second = Duration::from_secs(1);
        freecam_set(
            dir.path(),
            pose,
            CamMove::Drone(second, Some((next, 2 * second))),
        )
        .unwrap();
        let sent: Value = serde_json::from_str(&plugin.join().unwrap()[0]).unwrap();
        for (key, value) in [("ms", 1000.0), ("next_ms", 2000.0), ("next_x", 100.0)] {
            assert_eq!(sent[key].as_f64(), Some(value), "{key}");
        }
        assert_eq!(sent["smooth"], true);
        assert_eq!(sent["roll"].as_f64(), Some(4.0));
        assert_eq!(sent["next_look_z"].as_f64(), Some(7.0));
        assert!(sent.get("look_x").is_none() && sent.get("next_roll").is_none());
    }

    #[test]
    fn freecam_set_and_stop_send_expected_commands() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 2, r#"{"ok":true}"#);
        freecam_set(
            dir.path(),
            CamPose {
                x: 4.0,
                y: 5.0,
                z: 6.0,
                pitch: 15.0,
                yaw: -45.0,
                ..CamPose::default()
            },
            CamMove::Glide(Duration::from_millis(1500)),
        )
        .unwrap();
        freecam_stop(dir.path()).unwrap();
        let recorded = plugin.join().unwrap();
        assert_eq!(recorded.len(), 2);
        let set: Value = serde_json::from_str(&recorded[0]).unwrap();
        assert_eq!(
            set.get("action").and_then(Value::as_str),
            Some("freecam_set")
        );
        assert_eq!(set.get("z").and_then(Value::as_f64), Some(6.0));
        assert_eq!(set.get("pitch").and_then(Value::as_f64), Some(15.0));
        assert_eq!(set.get("ms").and_then(Value::as_u64), Some(1500));
        let stop: Value = serde_json::from_str(&recorded[1]).unwrap();
        assert_eq!(
            stop.get("action").and_then(Value::as_str),
            Some("freecam_stop"),
        );
    }

    #[test]
    fn show_toast_sends_action_and_text() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 1, r#"{"ok":true}"#);
        show_toast(dir.path(), "Waypoint 3 added").unwrap();
        let recorded = plugin.join().unwrap();
        assert_eq!(recorded.len(), 1);
        let sent: Value = serde_json::from_str(&recorded[0]).unwrap();
        assert_eq!(
            sent.get("action").and_then(Value::as_str),
            Some("show_toast")
        );
        assert_eq!(
            sent.get("text").and_then(Value::as_str),
            Some("Waypoint 3 added")
        );
    }

    #[test]
    fn set_weather_clear_wanted_and_level_send_expected_commands() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 3, r#"{"ok":true}"#);
        set_weather(dir.path(), "am_clear", true).unwrap();
        clear_wanted_level(dir.path()).unwrap();
        set_wanted_level(dir.path(), 3).unwrap();
        let recorded = plugin.join().unwrap();
        assert_eq!(recorded.len(), 3);
        let weather: Value = serde_json::from_str(&recorded[0]).unwrap();
        assert_eq!(
            weather.get("action").and_then(Value::as_str),
            Some("set_weather"),
        );
        assert_eq!(
            weather.get("name").and_then(Value::as_str),
            Some("am_clear"),
        );
        assert_eq!(weather.get("frozen").and_then(Value::as_bool), Some(true));
        let wanted: Value = serde_json::from_str(&recorded[1]).unwrap();
        assert_eq!(
            wanted.get("action").and_then(Value::as_str),
            Some("clear_wanted_level"),
        );
        let level: Value = serde_json::from_str(&recorded[2]).unwrap();
        assert_eq!(
            level.get("action").and_then(Value::as_str),
            Some("set_wanted_level"),
        );
        assert_eq!(level.get("level").and_then(Value::as_u64), Some(3));
    }

    #[test]
    fn get_position_parses_result_fields() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(
            dir.path().to_path_buf(),
            1,
            r#"{"ok":true,"x":1.5,"y":2.5,"z":3.5,"heading":4.5}"#,
        );
        let (x, y, z, heading) = get_position(dir.path()).unwrap();
        assert_eq!((x, y, z, heading), (1.5, 2.5, 3.5, 4.5));
        plugin.join().unwrap();
    }

    #[test]
    fn get_position_errors_when_a_field_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 1, r#"{"ok":true,"x":1.5}"#);
        let err = get_position(dir.path()).unwrap_err().to_string();
        assert!(
            err.contains("result had no numeric"),
            "unexpected error: {err}"
        );
        plugin.join().unwrap();
    }

    #[test]
    fn get_weapon_parses_hash_and_errors_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(
            dir.path().to_path_buf(),
            1,
            r#"{"ok":true,"weapon_hash":1234567}"#,
        );
        assert_eq!(get_weapon(dir.path()).unwrap(), 1234567);
        plugin.join().unwrap();

        // send_command leaves the command file behind on success; remove it so
        // the next fake plugin can't consume the stale command and answer
        // before the new call even starts.
        std::fs::remove_file(dir.path().join(COMMAND_FILE)).unwrap();
        let plugin2 = fake_plugin(dir.path().to_path_buf(), 1, r#"{"ok":true}"#);
        let err = get_weapon(dir.path()).unwrap_err().to_string();
        assert!(err.contains("weapon_hash"), "unexpected error: {err}");
        plugin2.join().unwrap();
    }

    #[test]
    fn get_wanted_level_parses_stars_and_errors_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(
            dir.path().to_path_buf(),
            1,
            r#"{"ok":true,"wanted_level":3}"#,
        );
        assert_eq!(get_wanted_level(dir.path()).unwrap(), 3);
        plugin.join().unwrap();

        std::fs::remove_file(dir.path().join(COMMAND_FILE)).unwrap();
        let plugin2 = fake_plugin(dir.path().to_path_buf(), 1, r#"{"ok":true}"#);
        let err = get_wanted_level(dir.path()).unwrap_err().to_string();
        assert!(err.contains("wanted_level"), "unexpected error: {err}");
        plugin2.join().unwrap();
    }

    /// A captured specific level (`Some`) wins over the older on/off toggle
    /// — `apply_scene_state` sends `set_wanted_level`, never `clear_wanted_level`,
    /// even when the toggle is also set. The trailing `set_invincible` rides
    /// along because god mode is applied unconditionally.
    #[test]
    fn apply_scene_state_prefers_a_captured_wanted_level_over_the_toggle() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 4, r#"{"ok":true}"#);
        let state = SceneState {
            weather: "am_clear".into(),
            clear_wanted_level: true,
            captured_wanted_level: Some(4),
            ..Default::default()
        };
        apply_scene_state(dir.path(), &state).unwrap();
        let recorded = plugin.join().unwrap();
        let commands: Vec<Value> = recorded
            .iter()
            .map(|text| serde_json::from_str::<Value>(text).unwrap())
            .collect();
        let actions: Vec<Option<&str>> = commands
            .iter()
            .map(|v| v.get("action").and_then(Value::as_str))
            .collect();
        assert_eq!(
            actions,
            vec![
                Some("teleport"),
                Some("set_weather"),
                Some("set_wanted_level"),
                Some("set_invincible"),
            ],
            "a captured level must send set_wanted_level, never clear_wanted_level"
        );
        assert_eq!(commands[2].get("level").and_then(Value::as_u64), Some(4));
    }

    #[test]
    fn apply_scene_state_sends_commands_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(dir.path().to_path_buf(), 5, r#"{"ok":true}"#);
        let state = SceneState {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            heading: 4.0,
            weather: "am_clear".into(),
            weather_frozen: true,
            clear_wanted_level: true,
            weapon_hash: Some(777),
            invincible: true,
            ..Default::default()
        };
        apply_scene_state(dir.path(), &state).unwrap();
        let recorded = plugin.join().unwrap();
        let actions: Vec<Option<String>> = recorded
            .iter()
            .map(|text| {
                serde_json::from_str::<Value>(text)
                    .ok()
                    .and_then(|v| v.get("action").and_then(Value::as_str).map(String::from))
            })
            .collect();
        assert_eq!(
            actions,
            vec![
                Some("teleport".to_string()),
                Some("set_weather".to_string()),
                Some("clear_wanted_level".to_string()),
                Some("give_weapon".to_string()),
                Some("set_invincible".to_string()),
            ]
        );
    }

    #[test]
    fn apply_scene_state_stops_at_first_failure() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = fake_plugin(
            dir.path().to_path_buf(),
            1,
            r#"{"ok":false,"message":"nope"}"#,
        );
        let state = SceneState {
            weather: "am_clear".into(),
            ..Default::default()
        };
        // `{:#}` renders the whole anyhow chain, so both the wrapping context
        // ("teleport") and the plugin's own message ("nope") show up.
        let err = format!("{:#}", apply_scene_state(dir.path(), &state).unwrap_err());
        assert!(err.contains("teleport"), "unexpected error: {err}");
        assert!(err.contains("nope"), "unexpected error: {err}");
        plugin.join().unwrap();
    }
}
