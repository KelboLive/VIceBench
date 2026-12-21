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
    // A stale result/ack from an earlier, unrelated call would otherwise
    // masquerade as this command's own answer -- confirm removal actually
    // took rather than ignoring a transient failure (e.g. antivirus briefly
    // holding the file open).
    crate::store_util::clear_stale_file(&result_path, Duration::from_millis(200))
        .context("clearing a stale result from an earlier call")?;
    crate::store_util::clear_stale_file(&ack_path, Duration::from_millis(200))
        .context("clearing a stale ack from an earlier call")?;

    let command = json!({"model_key": model_key, "x": x, "y": y, "z": z, "heading": heading});
    // Atomic (tmp + rename), same as the result/ack side: the addon polls
    // this exact path on its own timer, so a plain write leaves a window
    // where it could read a partially-written command.
    crate::store_util::write_atomic(&command_path, &serde_json::to_vec(&command)?)
        .with_context(|| format!("writing {}", command_path.display()))?;

    poll_for_spawn_result(&command_path, &result_path, &ack_path, SPAWN_TIMEOUT)
}

/// Polls for the addon's result until `timeout` elapses, then cleans up the
/// command (and, on an ack, the ack). Split out of [`spawn_vehicle`] so the
/// timeout test can drive it with a short timeout instead of genuinely
/// waiting out the production 8 seconds — same code path, fast.
fn poll_for_spawn_result(
    command_path: &Path,
    result_path: &Path,
    ack_path: &Path,
    timeout: Duration,
) -> Result<()> {
    let started = Instant::now();
    loop {
        if result_path.is_file() {
            thread::sleep(Duration::from_millis(20));
            let text = std::fs::read_to_string(result_path)
                .with_context(|| format!("reading {}", result_path.display()))?;
            let _ = std::fs::remove_file(result_path);
            let value: Value = serde_json::from_str(&text)
                .with_context(|| format!("parsing {}", result_path.display()))?;
            // Require an explicit `"ok": true` — the addon always stamps the
            // flag (its writeSpawnResult writes `ok: true` or `ok: false` plus
            // a message), so a result missing it, or carrying a non-boolean,
            // is malformed; treating that as success would hide a truncated
            // or broken answer.
            match value.get("ok").and_then(Value::as_bool) {
                Some(true) => return Ok(()),
                Some(false) => {
                    let message = value
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("the addon reported failure");
                    bail!("{message}");
                }
                _ => bail!("the addon returned a result without a boolean \"ok\" flag"),
            }
        }
        if started.elapsed() > timeout {
            let _ = std::fs::remove_file(command_path);
            // An ack means the addon was loaded and consumed this command
            // but never got around to writing a result -- a paused game or a
            // stuck Kerosene worker fiber, not a missing addon. Read the ack
            // before deleting it so the error can quote when it was consumed.
            if ack_path.is_file() {
                let consumed_at = std::fs::read_to_string(ack_path)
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
                let _ = std::fs::remove_file(ack_path);
                bail!(
                    "ViceBenchControl consumed the command{} but never returned a result within {:.1}s — is 'coming soon' paused, or is the addon stuck (Kerosene's worker fiber)?",
                    consumed_at
                        .map(|t| format!(" (ack at {t})"))
                        .unwrap_or_default(),
                    timeout.as_secs_f32()
                );
            }
            bail!(
                "no response from ViceBenchControl within {:.1}s — the addon never received the command: is it built and loaded next to Kerosene.asi, and is 'coming soon' running?",
                timeout.as_secs_f32()
            );
        }
        thread::sleep(POLL_INTERVAL);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::path::PathBuf;

    use super::*;

    /// Stands in for the addon: waits for each new command file (contents
    /// change between rounds, since `spawn_vehicle` leaves the command file
    /// behind on success), records the raw command text, writes the given
    /// result, then waits for `spawn_vehicle` to consume it before the next
    /// round. Returns the recorded command texts via the join handle.
    fn fake_addon(
        dir: PathBuf,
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
                        panic!("fake addon timed out waiting for a command");
                    }
                    thread::sleep(Duration::from_millis(2));
                }
                recorded.push(last_command.clone());
                std::fs::write(&result_path, result.as_bytes()).unwrap();
                // Wait for spawn_vehicle to read and delete the result before
                // the next round starts.
                let mut waited = 0;
                loop {
                    if !result_path.exists() {
                        break;
                    }
                    waited += 1;
                    if waited > 10_000 {
                        panic!("fake addon timed out waiting for result consumption");
                    }
                    thread::sleep(Duration::from_millis(2));
                }
            }
            recorded
        })
    }

    /// Stands in for the addon's ack stamp: writes `vicebench-ack.json` the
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

    /// The command file write goes through `store_util::write_atomic`
    /// (temp+rename): a blocked temp write fails without touching the
    /// previous command file, and a successful write leaves no `.tmp`
    /// sibling. Before the fix the direct write ignored the blocked `.tmp`
    /// path, overwrote the old command and returned `Ok`.
    #[test]
    fn command_write_is_atomic_and_preserves_the_previous_command_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let command_path = dir.path().join(COMMAND_FILE);
        std::fs::write(&command_path, r#"{"model_key":1}"#).unwrap();

        let blocker = dir.path().join(format!("{COMMAND_FILE}.tmp"));
        std::fs::create_dir_all(&blocker).unwrap();
        let err = crate::store_util::write_atomic(
            &command_path,
            &serde_json::to_vec(&json!({"model_key": 5_000_000_000u64, "x": 1.0})).unwrap(),
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("writing") || err.contains("moving"),
            "unexpected error: {err}"
        );
        assert_eq!(
            std::fs::read_to_string(&command_path).unwrap(),
            r#"{"model_key":1}"#,
            "failed write must keep the previous command file untouched"
        );

        std::fs::remove_dir_all(&blocker).unwrap();
        let command = json!({"model_key": 5_000_000_000u64, "x": 1.0});
        crate::store_util::write_atomic(&command_path, &serde_json::to_vec(&command).unwrap())
            .unwrap();
        let on_disk: Value =
            serde_json::from_str(&std::fs::read_to_string(&command_path).unwrap()).unwrap();
        assert_eq!(on_disk, command);
        assert!(!blocker.exists(), "rename must consume the temp file");
    }

    #[test]
    fn capture_vehicle_errors_when_file_missing() {
        let dir = tempfile::tempdir().unwrap();
        let err = capture_vehicle(dir.path()).unwrap_err().to_string();
        assert!(
            err.contains("no last_spawn.json yet"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn capture_vehicle_reads_64bit_model_key() {
        let dir = tempfile::tempdir().unwrap();
        // Larger than u32::MAX: the key must survive as a full 64-bit value.
        let key: u64 = 5_000_000_000;
        std::fs::write(
            dir.path().join(LAST_SPAWN_FILE),
            format!(r#"{{"vehicle_model_key":{key}}}"#),
        )
        .unwrap();
        assert_eq!(capture_vehicle(dir.path()).unwrap(), key);
    }

    #[test]
    fn capture_vehicle_zero_key_reports_nothing_spawned() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(LAST_SPAWN_FILE),
            r#"{"vehicle_model_key":0}"#,
        )
        .unwrap();
        let err = capture_vehicle(dir.path()).unwrap_err().to_string();
        assert!(
            err.contains("no vehicle has been spawned"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn capture_vehicle_errors_when_key_field_missing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(LAST_SPAWN_FILE), r#"{"other":1}"#).unwrap();
        let err = capture_vehicle(dir.path()).unwrap_err().to_string();
        assert!(err.contains("vehicle_model_key"), "unexpected error: {err}");
    }

    #[test]
    fn capture_vehicle_errors_on_malformed_json() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(LAST_SPAWN_FILE), "not json at all").unwrap();
        let err = capture_vehicle(dir.path()).unwrap_err().to_string();
        assert!(err.contains("parsing"), "unexpected error: {err}");
    }

    #[test]
    fn spawn_errors_when_addon_dir_missing() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("no-such-addon-folder");
        let err = spawn_vehicle(&missing, 1, 2.0, 3.0, 4.0, 5.0)
            .unwrap_err()
            .to_string();
        assert!(err.contains("doesn't exist"), "unexpected error: {err}");
    }

    #[test]
    fn spawn_round_trip_writes_command_and_cleans_result() {
        let dir = tempfile::tempdir().unwrap();
        let addon = fake_addon(dir.path().to_path_buf(), 1, r#"{"ok":true}"#);
        spawn_vehicle(dir.path(), 5_000_000_000, 1.0, 2.0, 3.0, 4.0).unwrap();
        let recorded = addon.join().unwrap();
        assert_eq!(recorded.len(), 1);
        let command: Value = serde_json::from_str(&recorded[0]).unwrap();
        assert_eq!(
            command.get("model_key").and_then(Value::as_u64),
            Some(5_000_000_000),
        );
        assert_eq!(command.get("x").and_then(Value::as_f64), Some(1.0));
        assert_eq!(command.get("y").and_then(Value::as_f64), Some(2.0));
        assert_eq!(command.get("z").and_then(Value::as_f64), Some(3.0));
        assert_eq!(command.get("heading").and_then(Value::as_f64), Some(4.0));
        // The result file is consumed; a stale one must not survive the call.
        assert!(!dir.path().join(RESULT_FILE).exists());
    }

    /// The command file write goes through `store_util::write_atomic`
    /// (tmp + rename), same as the result/ack side -- a successful call
    /// must not leave the `.tmp` sibling behind.
    #[test]
    fn spawn_writes_the_command_file_with_no_leftover_tmp() {
        let dir = tempfile::tempdir().unwrap();
        let addon = fake_addon(dir.path().to_path_buf(), 1, r#"{"ok":true}"#);
        spawn_vehicle(dir.path(), 5_000_000_000, 1.0, 2.0, 3.0, 4.0).unwrap();
        addon.join().unwrap();
        assert!(dir.path().join(COMMAND_FILE).is_file());
        let mut tmp_name = COMMAND_FILE.to_string();
        tmp_name.push_str(".tmp");
        assert!(!dir.path().join(tmp_name).exists());
    }

    #[test]
    fn spawn_propagates_failure_message() {
        let dir = tempfile::tempdir().unwrap();
        let addon = fake_addon(
            dir.path().to_path_buf(),
            1,
            r#"{"ok":false,"message":"nope"}"#,
        );
        let err = spawn_vehicle(dir.path(), 1, 0.0, 0.0, 0.0, 0.0)
            .unwrap_err()
            .to_string();
        assert_eq!(err, "nope");
        addon.join().unwrap();
    }

    #[test]
    fn spawn_failure_without_message_uses_default() {
        let dir = tempfile::tempdir().unwrap();
        let addon = fake_addon(dir.path().to_path_buf(), 1, r#"{"ok":false}"#);
        let err = spawn_vehicle(dir.path(), 1, 0.0, 0.0, 0.0, 0.0)
            .unwrap_err()
            .to_string();
        assert_eq!(err, "the addon reported failure");
        addon.join().unwrap();
    }

    /// A result with no boolean `"ok"` flag is malformed, not a success: the
    /// addon always stamps the flag, so a missing one means a truncated or
    /// broken answer that must not read as "the spawn worked".
    #[test]
    fn spawn_rejects_result_without_ok_flag() {
        let dir = tempfile::tempdir().unwrap();
        let addon = fake_addon(dir.path().to_path_buf(), 1, r#"{}"#);
        let err = spawn_vehicle(dir.path(), 1, 0.0, 0.0, 0.0, 0.0)
            .unwrap_err()
            .to_string();
        assert!(err.contains("without a boolean"), "unexpected error: {err}");
        addon.join().unwrap();
    }

    #[test]
    fn spawn_clears_stale_result_before_calling() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(RESULT_FILE),
            r#"{"ok":false,"message":"stale"}"#,
        )
        .unwrap();
        // If the stale result weren't cleared, spawn_vehicle would fail with
        // "stale" instead of succeeding against the addon's real answer.
        let addon = fake_addon(dir.path().to_path_buf(), 1, r#"{"ok":true}"#);
        spawn_vehicle(dir.path(), 1, 0.0, 0.0, 0.0, 0.0).unwrap();
        addon.join().unwrap();
    }

    /// A stale result that can't be removed for a real reason (not "missing")
    /// must fail the call instead of proceeding — the protocol has no sequence
    /// number, so a leftover result from an earlier call could be read as this
    /// command's answer. A directory at the result path makes removal fail
    /// deterministically (deleting a directory is not NotFound). Pre-fix the
    /// removal was best-effort (`let _ =`), so the call proceeded and timed
    /// out instead.
    #[test]
    fn spawn_bails_when_a_stale_file_cannot_be_cleared() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(RESULT_FILE)).unwrap();
        let err = spawn_vehicle(dir.path(), 1, 0.0, 0.0, 0.0, 0.0)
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
    fn spawn_timeout_with_ack_quotes_consumed_at() {
        let dir = tempfile::tempdir().unwrap();
        // The addon stamps an ack but never answers. The production timeout is
        // 8s, so this test drives the poll loop directly with a short timeout
        // instead of genuinely waiting it out -- same code path, fast. The ack
        // must be consumed (deleted) so it can't masquerade as a later
        // command's.
        std::fs::write(dir.path().join(COMMAND_FILE), r#"{"model_key":1}"#).unwrap();
        let acker = stamp_ack_when_command_appears(dir.path().to_path_buf(), 1_700_000_000);
        let err = poll_for_spawn_result(
            &dir.path().join(COMMAND_FILE),
            &dir.path().join(RESULT_FILE),
            &dir.path().join(ACK_FILE),
            Duration::from_millis(300),
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("consumed the command"),
            "unexpected error: {err}"
        );
        assert!(err.contains("ack at"), "unexpected error: {err}");
        acker.join().unwrap();
        assert!(!dir.path().join(ACK_FILE).exists());
        // The command file is cleaned up on timeout.
        assert!(!dir.path().join(COMMAND_FILE).exists());
    }
}
