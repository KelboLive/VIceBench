//! Stub-layer logic — everything the rehearsal stand-in decides, minus the
//! Win32 window and the file polling itself (see `main.rs`). Kept in a lib
//! so the frame curve, the caption format, and the plugin-protocol answers
//! are unit-tested without opening a window or touching the filesystem.
//!
//! The contracts this mirrors live in the app's `src-tauri/src/runner.rs`
//! contracts module and the two plugin modules; when those change, the
//! stub's tests here are the first place the mismatch shows.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

/// The weapon hash the stub reports for `get_weapon`, and the model key it
/// stamps for `last_spawn.json` / a spawn command. Arbitrary but stable, so
/// a scene captured in rehearsal round-trips identically.
pub const STUB_WEAPON_HASH: u64 = 2_725_123_939;
pub const STUB_VEHICLE_MODEL_KEY: u64 = 3_054_228_899;

/// The deterministic frame curve behind the stub's caption numbers.
///
/// A real game's frame rate wanders with the scene; the stub's wanders with
/// a fixed recipe instead — a slow wave, small pseudo-noise, and a hitch
/// spike every 90th tick — so two rehearsal runs produce *comparable*
/// curves. That's deliberate: it makes the harness useful for exercising
/// the pipeline (stats, verdicts, history) repeatably, while still being
/// noisy enough that a flat-line fake would hide bugs the wave doesn't.
#[derive(Debug)]
pub struct FrameCurve {
    base_fps: f64,
    /// LCG state — seeded with a constant so the sequence is reproducible.
    state: u64,
    tick: u64,
}

impl FrameCurve {
    pub fn new(base_fps: f64) -> Self {
        Self {
            // A base of 0 or less would make every sample nonsense; clamp.
            base_fps: base_fps.max(1.0),
            state: 0x9E37_79B9_7F4A_7C15,
            tick: 0,
        }
    }

    /// The next `(fps, frame_ms)` sample. Deterministic: the same base and
    /// the same call sequence always yield the same numbers.
    pub fn sample(&mut self) -> (f64, f64) {
        self.tick += 1;
        // LCG step, mapped to noise in [-1, 1].
        self.state = self
            .state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let noise = ((self.state >> 33) as f64 / (u32::MAX as f64)) * 2.0 - 1.0;
        // A hitch every 90th tick (9 s at the 10 Hz caption cadence): one
        // long frame, like a streaming spike — the hitch detector should
        // flag it in rehearsal.
        if self.tick.is_multiple_of(90) {
            const HITCH_MS: f64 = 180.0;
            return (1000.0 / HITCH_MS, HITCH_MS);
        }
        // Slow wave (±8%, ~126-tick period) plus small jitter (±3%).
        let wave = (self.tick as f64 * 0.05).sin();
        let fps = (self.base_fps * (1.0 + 0.08 * wave + 0.03 * noise)).max(1.0);
        (fps, 1000.0 / fps)
    }
}

/// The caption the stub window carries, matching the contract
/// `window_util::parse_caption_stats` checks: the stats marker `"| larp "`
/// (trailing space included) followed directly by
/// `<fps> fps <frame_ms> ms/frame <draws> draws/frame`.
pub fn caption_title(prefix: &str, fps: f64, frame_ms: f64) -> String {
    let draws = 300 + (fps as usize) * 2;
    format!(
        "{prefix} | larp {fps:.1} fps {frame_ms:.1} ms/frame {draws} draws/frame"
    )
}

/// The stub's answer to one plugin command. Mirrors both plugins' protocol:
/// every result carries an explicit boolean `"ok"` (the app refuses a result
/// without one), and an action the stub doesn't know reports `ok: false`
/// with a message — so a contract gap surfaces in the rehearsal instead of
/// being papered over. The Kerosene addon's spawn command has no `action`
/// field; it's recognized by carrying `model_key`.
pub fn plugin_response(command: &Value) -> Value {
    let action = command.get("action").and_then(Value::as_str).unwrap_or("");
    match action {
        // Fire-and-forget commands: the app only checks `ok`.
        "teleport" | "set_weather" | "clear_wanted_level" | "set_overlay" | "set_invincible"
        | "give_weapon" => json!({"ok": true}),
        // Capture commands: the app reads these fields back out of the result.
        "get_position" => json!({
            "ok": true,
            "x": -1735.0, "y": -638.0, "z": 43.0, "heading": 1.57,
        }),
        "get_weapon" => json!({"ok": true, "weapon_hash": STUB_WEAPON_HASH}),
        // Kerosene addon spawn (no `action`; carries `model_key`).
        "" if command.get("model_key").is_some() => json!({"ok": true}),
        other => json!({
            "ok": false,
            "message": format!("stub-layer: unknown action \"{other}\""),
        }),
    }
}

/// The ack stamp the stub writes the instant it consumes a command —
/// `{"consumed_at": <unix seconds>}`, same shape the real plugins stamp, so
/// the app's timeout diagnostics ("loaded but stuck" vs "never loaded")
/// behave identically in rehearsal.
pub fn ack_payload() -> Value {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    json!({"consumed_at": secs})
}

/// Writes `value` as JSON to `path` atomically: payload to a sibling `.tmp`
/// first, then one rename into place. The app reads these files with a brief
/// settle after they appear, and the real plugins rename into place too —
/// the stub must never leave a half-written file the app could parse.
pub fn write_json_atomic(path: &Path, value: &Value) -> std::io::Result<()> {
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(".tmp");
    std::fs::write(Path::new(&tmp_os), serde_json::to_vec_pretty(value)?)?;
    std::fs::rename(Path::new(&tmp_os), path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// The curve is reproducible: two stubs with the same base produce the
    /// same sequence, which is what makes rehearsal runs comparable.
    #[test]
    fn the_curve_is_deterministic() {
        let mut a = FrameCurve::new(60.0);
        let mut b = FrameCurve::new(60.0);
        for _ in 0..200 {
            assert_eq!(a.sample(), b.sample());
        }
    }

    /// Non-hitch samples stay near the base (wave ±8%, jitter ±3% — allow
    /// 15% slack), and frame_ms is always 1000/fps. Hitch ticks are skipped:
    /// they're the deliberate spike, checked by the hitch test.
    #[test]
    fn non_hitch_samples_stay_near_the_base() {
        let mut curve = FrameCurve::new(60.0);
        for tick in 1..=200u64 {
            let (fps, frame_ms) = curve.sample();
            if tick.is_multiple_of(90) {
                continue;
            }
            assert!(fps > 1.0);
            assert!((fps - 60.0).abs() / 60.0 < 0.15, "tick {tick}: fps {fps}");
            assert!((frame_ms - 1000.0 / fps).abs() < 1e-9);
        }
    }

    /// Every 90th tick is a hitch spike; the rest are not.
    #[test]
    fn every_ninetieth_tick_is_a_hitch() {
        let mut curve = FrameCurve::new(60.0);
        for tick in 1..=200u64 {
            let (fps, frame_ms) = curve.sample();
            if tick.is_multiple_of(90) {
                assert_eq!(frame_ms, 180.0, "tick {tick} should hitch");
                assert!(fps < 10.0);
            } else {
                assert!(frame_ms < 30.0, "tick {tick} should not hitch");
            }
        }
    }

    /// A zero/negative base clamps to a sane fps instead of dividing by it.
    #[test]
    fn a_zero_base_is_clamped() {
        let mut curve = FrameCurve::new(0.0);
        let (fps, _) = curve.sample();
        assert!(fps >= 1.0);
    }

    /// The caption round-trips through the app's own parsing contract:
    /// marker `"| larp "` (trailing space), then fps, the literal "fps",
    /// then frame_ms. This mirrors `window_util::parse_caption_stats` —
    /// if the app's format check changes, this test is the first to notice.
    #[test]
    fn the_caption_matches_the_apps_parse_contract() {
        let title = caption_title("VODKA", 87.2, 11.4);
        let marker = "| larp ";
        let idx = title.rfind(marker).expect("caption carries the stats marker");
        let mut parts = title[idx + marker.len()..].split_whitespace();
        let fps: f64 = parts.next().unwrap().parse().unwrap();
        assert_eq!(parts.next(), Some("fps"));
        let ms: f64 = parts.next().unwrap().parse().unwrap();
        assert!((fps - 87.2).abs() < 1e-9);
        assert!((ms - 11.4).abs() < 1e-9);
    }

    /// Every action the app sends (see `vicehook_plugin.rs`) gets an
    /// explicit `ok: true`, and the capture actions carry the fields the
    /// app reads back out.
    #[test]
    fn every_known_action_answers_ok_with_its_fields() {
        for action in [
            "teleport",
            "set_weather",
            "clear_wanted_level",
            "set_overlay",
            "set_invincible",
            "give_weapon",
        ] {
            let result = plugin_response(&json!({"action": action}));
            assert_eq!(result["ok"], json!(true), "{action}");
        }
        let pos = plugin_response(&json!({"action": "get_position"}));
        assert_eq!(pos["ok"], json!(true));
        for field in ["x", "y", "z", "heading"] {
            assert!(pos[field].as_f64().is_some(), "get_position needs {field}");
        }
        let weapon = plugin_response(&json!({"action": "get_weapon"}));
        assert_eq!(weapon["ok"], json!(true));
        assert!(weapon["weapon_hash"].as_u64().is_some());
    }

    /// The Kerosene addon's spawn command carries no `action` — it's
    /// recognized by `model_key`, and answers `ok: true`.
    #[test]
    fn the_spawn_command_is_recognized_without_an_action() {
        let result = plugin_response(&json!({
            "model_key": STUB_VEHICLE_MODEL_KEY, "x": 1.0, "y": 2.0, "z": 3.0, "heading": 0.0,
        }));
        assert_eq!(result["ok"], json!(true));
    }

    /// An unknown action reports `ok: false` with a message — a contract
    /// gap surfaces in the rehearsal instead of being silently answered.
    #[test]
    fn an_unknown_action_reports_failure_with_a_message() {
        let result = plugin_response(&json!({"action": "frobnicate"}));
        assert_eq!(result["ok"], json!(false));
        assert!(result["message"].as_str().unwrap().contains("frobnicate"));
        // No action AND no model_key is still unknown, not a silent success.
        let bare = plugin_response(&json!({"something": "else"}));
        assert_eq!(bare["ok"], json!(false));
    }

    /// The ack carries a numeric `consumed_at`, the shape the app's timeout
    /// diagnostic reads.
    #[test]
    fn the_ack_carries_a_numeric_consumed_at() {
        let ack = ack_payload();
        assert!(ack["consumed_at"].as_i64().unwrap() > 0);
    }

    /// The atomic write leaves a parseable file and no `.tmp` behind.
    #[test]
    fn the_atomic_write_leaves_no_temp_file() {
        let dir = std::env::temp_dir().join(format!(
            "stub-layer-atomic-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("vicebench-result.json");
        write_json_atomic(&path, &json!({"ok": true})).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["ok"], json!(true));
        assert!(!path.with_extension("json.tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}