//! Drives the `kerosene-addon` companion (`ViceBenchControl.asi`, built
//! from `kerosene-addon/`) for the one thing only a
//! Kerosene addon can do here: turning a vehicle you picked with Kerosene's
//! own Vehicle Spawner into something vicebench can capture and later
//! respawn. The standalone `vicehook-plugin` (see `vicehook_plugin.rs`) has
//! no way to do either half of that -- it has no visibility into Kerosene's
//! menu, and no way to turn a vehicle name into the 64-bit model key
//! spawning needs.
//!
//! Protocol mirrors `vicehook_plugin`'s: `vicebench-command.json` /
//! `vicebench-result.json`, polled and cleaned up the same way, just
//! rooted at the addon's own data folder (`mods\Kerosene\addons\<id>\`,
//! a different path than the bare plugin's own folder) instead. The addon
//! also stamps `vicebench-ack.json` the moment it consumes a command, so a
//! timeout can say which failure it is: no ack means the addon never saw
//! the command (not built/loaded, or the game isn't running), while an ack
//! means it was loaded and saw this command but never answered (paused
//! game, or Kerosene's worker fiber stuck). Capturing what was last spawned
//! is simpler still -- the addon writes `last_spawn.json` on its own the
//! moment it sees a spawn, so capture is just a read, no command round-trip
//! needed.

use std::{
    path::Path,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

const LAST_SPAWN_FILE: &str = "last_spawn.json";
const COMMAND_FILE: &str = "vicebench-command.json";
const RESULT_FILE: &str = "vicebench-result.json";
// Stamped by the addon the instant it consumes a command ({"consumed_at":
// unix seconds}), before the spawn job is even queued. Purely diagnostic:
// on a timeout it tells "loaded but stuck" (ack present) from "never
// loaded" (no ack).
const ACK_FILE: &str = "vicebench-ack.json";
const POLL_INTERVAL: Duration = Duration::from_millis(50);
// Spawning a vehicle can retry once and waits frames on Kerosene's worker
// fiber (its own doc comment on spawn_vehicle says so), so this gets more
// headroom than the bare plugin's simpler, instant native calls.
const SPAWN_TIMEOUT: Duration = Duration::from_secs(8);

/// Serializes spawn round-trips. The addon protocol uses fixed filenames
/// (`vicebench-command.json` / `vicebench-result.json` / `vicebench-ack.json`),
/// so two concurrent spawns would interleave their command/result files and
/// produce wrong results or spurious timeouts. This lock makes them run one at
/// a time, mirroring `vicehook_plugin`'s `COMMAND_LOCK`. `capture_vehicle` is a
/// plain read of the addon's own `last_spawn.json` and shares no files with the
/// round-trip, so it needs no lock.
static COMMAND_LOCK: Mutex<()> = Mutex::new(());

/// Reads back the 64-bit model key of the last vehicle Kerosene spawned
/// (from its own Vehicle Spawner, or anything else that spawns through it)
/// since the game was launched. Used by the Scenes tab's "Capture vehicle"
/// button. Errors if nothing has been spawned yet this session, or the
/// addon folder/file doesn't exist (addon not built/loaded).
pub fn capture_vehicle(addon_dir: &Path) -> Result<u64> {
    let path = addon_dir.join(LAST_SPAWN_FILE);
    if !path.is_file() {
        bail!(
            "no {} yet at {} — is ViceBenchControl built, loaded, and has a vehicle been spawned through Kerosene's Vehicle Spawner this session?",
            LAST_SPAWN_FILE,
            addon_dir.display()
        );
    }
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let value: Value =
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
    let key = value
        .get("vehicle_model_key")
        .and_then(Value::as_u64)
        .context("result had no numeric \"vehicle_model_key\"")?;
    if key == 0 {
        bail!("no vehicle has been spawned through Kerosene's Vehicle Spawner yet this session");
    }
    Ok(key)
}

/// Spawns a vehicle by its captured model key at (x, y, z, heading) --
/// used to recreate a scene's staged vehicle automatically before a later
/// run, the same way `vicehook_plugin::apply_scene_state` recreates
/// position/weather/weapon/god mode.
pub fn spawn_vehicle(
    addon_dir: &Path,
    model_key: u64,
    x: f32,
    y: f32,
    z: f32,
    heading: f32,
) -> Result<()> {
    // Serialize spawn round-trips (see COMMAND_LOCK). Recover from poisoning so
    // a panic in one call doesn't brick every later call.
    let _guard = COMMAND_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !addon_dir.is_dir() {
        bail!(
            "the ViceBenchControl addon folder doesn't exist: {}",
            addon_dir.display()
        );
    }
    let command_path = addon_dir.join(COMMAND_FILE);
    let result_path = addon_dir.join(RESULT_FILE);
    let ack_path = addon_dir.join(ACK_FILE);
    let _ = std::fs::remove_file(&result_path);
    let _ = std::fs::remove_file(&ack_path); // a stale ack would masquerade as this command's

    let command = json!({"model_key": model_key, "x": x, "y": y, "z": z, "heading": heading});
    std::fs::write(&command_path, serde_json::to_vec(&command)?)
        .with_context(|| format!("writing {}", command_path.display()))?;

    let started = Instant::now();
    loop {
        if result_path.is_file() {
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
                    .unwrap_or("the addon reported failure");
                bail!("{message}");
            }
            return Ok(());
        }
        if started.elapsed() > SPAWN_TIMEOUT {
            let _ = std::fs::remove_file(&command_path);
            // An ack means the addon was loaded and consumed this command
            // but never got around to writing a result -- a paused game or a
            // stuck Kerosene worker fiber, not a missing addon. Read the ack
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
                    "ViceBenchControl consumed the command{} but never returned a result within {:.1}s — is 'coming soon' paused, or is the addon stuck (Kerosene's worker fiber)?",
                    consumed_at
                        .map(|t| format!(" (ack at {t})"))
                        .unwrap_or_default(),
                    SPAWN_TIMEOUT.as_secs_f32()
                );
            }
            bail!(
                "no response from ViceBenchControl within {:.1}s — the addon never received the command: is it built and loaded next to Kerosene.asi, and is 'coming soon' running?",
                SPAWN_TIMEOUT.as_secs_f32()
            );
        }
        thread::sleep(POLL_INTERVAL);
    }
}
