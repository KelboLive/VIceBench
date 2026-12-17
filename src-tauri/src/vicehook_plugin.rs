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

use crate::input_macro::SceneState;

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

/// Serializes command round-trips. The plugin protocol uses fixed filenames
/// (`vicebench-command.json` / `vicebench-result.json`), so two concurrent
/// calls (e.g. a weapon capture racing a checkpoint teleport) would interleave
/// their command/result files and produce wrong results or spurious timeouts.
/// This lock makes them run one at a time.
static COMMAND_LOCK: Mutex<()> = Mutex::new(());

/// Writes `command` as `vicebench-command.json` in `plugin_dir`, polls for
/// `vicebench-result.json` to appear, parses and returns it, then deletes
/// both files. An error here means the plugin reported `"ok": false` itself
/// (its own `message` field is included), or nothing came back within
/// `timeout` -- in which case the plugin's `vicebench-ack.json` stamp says
/// whether it never saw the command (not loaded / game not running) or saw
/// it but never returned a result (loaded but stuck).
fn send_command(plugin_dir: &Path, command: &Value, timeout: Duration) -> Result<Value> {
    // Serialize round-trips (see COMMAND_LOCK). Recover from poisoning so a
    // panic in one call doesn't brick every later call.
    let _guard = COMMAND_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !plugin_dir.is_dir() {
        bail!(
            "the ViceBenchNatives plugin folder doesn't exist: {}",
            plugin_dir.display()
        );
    }
    let command_path = plugin_dir.join(COMMAND_FILE);
    let result_path = plugin_dir.join(RESULT_FILE);
    let ack_path = plugin_dir.join(ACK_FILE);
    let _ = std::fs::remove_file(&result_path); // a stale result from an earlier, unrelated call
    let _ = std::fs::remove_file(&ack_path); // a stale ack would masquerade as this command's

    std::fs::write(&command_path, serde_json::to_vec(command)?)
        .with_context(|| format!("writing {}", command_path.display()))?;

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
            if value.get("ok").and_then(Value::as_bool) == Some(false) {
                let message = value
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("the plugin reported failure");
                bail!("{message}");
            }
            return Ok(value);
        }
        if started.elapsed() > timeout {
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
                bail!(
                    "ViceBenchNatives consumed the command{} but never returned a result within {:.1}s — is 'coming soon' paused, or is the plugin stuck or crashed?",
                    consumed_at
                        .map(|t| format!(" (ack at {t})"))
                        .unwrap_or_default(),
                    timeout.as_secs_f32()
                );
            }
            bail!(
                "no response from ViceBenchNatives within {:.1}s — the plugin never received the command: is it built and loaded in 'coming soon's mods folder, and is it running?",
                timeout.as_secs_f32()
            );
        }
        thread::sleep(POLL_INTERVAL);
    }
}

pub fn teleport(plugin_dir: &Path, x: f32, y: f32, z: f32, heading: Option<f32>) -> Result<()> {
    let mut command = json!({"action": "teleport", "x": x, "y": y, "z": z});
    if let Some(h) = heading {
        command["heading"] = json!(h);
    }
    send_command(plugin_dir, &command, DEFAULT_TIMEOUT)?;
    Ok(())
}

pub fn set_weather(plugin_dir: &Path, weather_id: &str, frozen: bool) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({"action": "set_weather", "name": weather_id, "frozen": frozen}),
        DEFAULT_TIMEOUT,
    )?;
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

/// Not called anywhere yet — `SceneState` only captures a boolean "clear
/// wanted level" (see `clear_wanted_level` above), not a specific captured
/// level. Kept because the plugin already supports it and a future
/// "capture wanted level" button, mirroring position/weapon/vehicle,
/// would call exactly this.
#[allow(dead_code)]
pub fn set_wanted_level(plugin_dir: &Path, level: u32) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({"action": "set_wanted_level", "level": level}),
        DEFAULT_TIMEOUT,
    )?;
    Ok(())
}

pub fn set_overlay(plugin_dir: &Path, on: bool) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({"action": "set_overlay", "on": on}),
        DEFAULT_TIMEOUT,
    )?;
    Ok(())
}

/// Returns (x, y, z, heading) for the player right now. Used by the Scenes
/// tab's "Capture position" button.
pub fn get_position(plugin_dir: &Path) -> Result<(f32, f32, f32, f32)> {
    let value = send_command(
        plugin_dir,
        &json!({"action": "get_position"}),
        DEFAULT_TIMEOUT,
    )?;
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
/// scene's `weapon_hash`).
pub fn give_weapon(plugin_dir: &Path, weapon_hash: u32) -> Result<()> {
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
pub fn set_invincible(plugin_dir: &Path, on: bool) -> Result<()> {
    send_command(
        plugin_dir,
        &json!({"action": "set_invincible", "on": on}),
        DEFAULT_TIMEOUT,
    )?;
    Ok(())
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
    teleport(plugin_dir, state.x, state.y, state.z, Some(state.heading)).context("teleport")?;
    if !state.weather.is_empty() {
        set_weather(plugin_dir, &state.weather, state.weather_frozen).context("set weather")?;
    }
    if state.clear_wanted_level {
        clear_wanted_level(plugin_dir).context("clear wanted level")?;
    }
    if let Some(hash) = state.weapon_hash {
        give_weapon(plugin_dir, hash).context("give weapon")?;
    }
    set_invincible(plugin_dir, state.invincible).context("set invincible")?;
    Ok(())
}
