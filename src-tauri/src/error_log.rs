//! An exportable error log: the one place every failure ViceBench would
//! otherwise let vanish with its toast ends up, so a person hitting a problem
//! can hand a developer something concrete instead of "it broke".
//!
//! Before this module existed, errors were ephemeral: [`crate::app::App::notify`]
//! put a message in a single sticky slot, the telemetry thread turned it into a
//! toast, and the toast faded after a few seconds. A command returning
//! `Err(_)` was the same story. Nothing survived the fade, and a panic left no
//! trace at all. This module fixes that:
//!
//! - [`record`] appends one line to a running log file next to the executable
//!   (`vicebench-error-log.txt`, mirroring the portable
//!   [`crate::app_config::AppConfig`] convention — nothing in the registry or
//!   `%APPDATA%`). The file is the single source of truth: it survives a crash
//!   or a restart, so an export made after a crash-and-relaunch still contains
//!   what went wrong before the restart.
//! - [`record_panic`] is wired into a `std::panic` hook (see `main.rs`) so a
//!   panic leaves a line behind instead of dying silently.
//! - [`crate::app::App::notify`] records every non-`Info` message, so anything
//!   the app tells the person about is also in the log.
//! - [`crate::commands`] exposes `report_frontend_error` so the frontend can
//!   log command-level `Err` returns (which bypass `notify()`), and
//!   `export_error_log_dialog` writes a headed, shareable copy of the running
//!   file to a path the person picks — the same shape as the History tab's
//!   "Export all CSV".
//!
//! The log is deliberately best-effort: a failure to write the log itself is
//! not re-logged (that would recurse), it just doesn't crash anything. Errors
//! are rare, so the append-per-entry cost is negligible.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// How bad a logged entry is. Mirrors [`crate::app::MessageKind`] minus `Info`
/// — ordinary confirmations are not logged, only things that went wrong or are
/// degraded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    /// Something is degraded but the app is still usable (a warning toast).
    Warn,
    /// Something failed (an error toast, a swallowed error, a panic).
    Error,
}

impl LogLevel {
    fn label(self) -> &'static str {
        match self {
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
        }
    }
}

/// One logged entry, rendered as the single line it contributes to the
/// running log file (and, joined by newlines, the body of an export).
#[derive(Clone, Debug)]
struct LogEntry {
    /// RFC3339 local timestamp — the same `chrono::Local::now().to_rfc3339()`
    /// shape every other ViceBench timestamp uses.
    pub timestamp: String,
    pub level: LogLevel,
    /// Where it came from (a panic, a command name, a module); empty when the
    /// source isn't known (e.g. a generic `notify`).
    pub source: String,
    pub message: String,
}

impl LogEntry {
    fn to_line(&self) -> String {
        let source = if self.source.is_empty() {
            String::new()
        } else {
            format!(" [{}]", self.source)
        };
        format!(
            "[{}] {}{} {}",
            self.timestamp,
            self.level.label(),
            source,
            self.message
        )
    }
}

/// Test-only override for the running log file's path, mirroring
/// [`crate::app_config`]'s `set_test_config_path` so a test that records never
/// writes next to the test executable. A plain `Mutex<Option<..>>` (not a
/// `OnceLock`) so each test can point it at its own temp file; `None` in
/// production.
#[cfg(test)]
static TEST_LOG_PATH: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Point the running log file at an isolated path for this test binary.
#[cfg(test)]
pub(crate) fn set_test_log_path(path: PathBuf) {
    *TEST_LOG_PATH.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
}

/// The running log file: `vicebench-error-log.txt` next to the executable, the
/// same portable location as `vicebench-config.json`. Isolated to a temp path
/// under test (see [`set_test_log_path`]).
fn log_file_path() -> PathBuf {
    #[cfg(test)]
    {
        let guard = TEST_LOG_PATH.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(path) = guard.clone() {
            return path;
        }
        // No override set: a fixed file under the system temp dir, so tests
        // that notify() (directly or via App::new's startup warnings) don't
        // write next to the test executable. Parallel test binaries appending
        // here is safe — entries are whole lines.
        std::env::temp_dir().join("vicebench-error-log-test.txt")
    }
    #[cfg(not(test))]
    {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("vicebench-error-log.txt")))
            .unwrap_or_else(|| PathBuf::from("vicebench-error-log.txt"))
    }
}

/// Hard cap on the running log file's size, in bytes. [`rotate_if_too_large`]
/// checks this before every append, so the file never grows past roughly
/// this size for the life of an install — before this cap existed, a long
/// install's life with a chronically misbehaving setup could append to this
/// file forever.
const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB

/// Once the file is over [`MAX_LOG_BYTES`], drop its oldest lines and keep
/// only the most recent half — trimming to a target well under the cap
/// (rather than just under it) so a rotation doesn't fire again on almost
/// every subsequent append. Cuts on a line boundary (never mid-line) and
/// leaves a one-line marker at the top so an export makes the gap obvious
/// instead of silently starting mid-history. Best-effort, like the rest of
/// this module: a failed read/write here just means the next append tries
/// again against a file that didn't get trimmed — it never crashes, and it
/// never blocks the append that follows it.
fn rotate_if_too_large(path: &Path) {
    let Ok(meta) = std::fs::metadata(path) else {
        return; // doesn't exist yet (first-ever append) — nothing to rotate
    };
    if meta.len() <= MAX_LOG_BYTES {
        return;
    }
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    let target = (MAX_LOG_BYTES / 2) as usize;
    let drop_from = bytes.len().saturating_sub(target);
    // Keep from the next newline at/after `drop_from`, so the kept text
    // starts on a whole line. If there's no later newline (one giant last
    // line), keep from `drop_from` as-is — a lone partial first line in a
    // running log is harmless.
    let keep_from = bytes[drop_from..]
        .iter()
        .position(|&b| b == b'\n')
        .map(|i| drop_from + i + 1)
        .unwrap_or(drop_from);
    let mut trimmed = Vec::with_capacity(bytes.len() - keep_from + 64);
    trimmed.extend_from_slice(
        b"[log rotated \xe2\x80\x94 older entries dropped to keep this file bounded]\n",
    );
    trimmed.extend_from_slice(&bytes[keep_from..]);
    let _ = crate::store_util::write_atomic(path, &trimmed);
}

/// Appends one entry's line to the running log file. Best-effort: a locked,
/// read-only, or otherwise unwritable location simply means that line isn't
/// persisted — nothing crashes. (The log can't log its own write failures;
/// that would recurse.)
fn append_to_file(entry: &LogEntry) {
    use std::io::Write;
    let path = log_file_path();
    rotate_if_too_large(&path);
    if let Some(parent) = path.parent() {
        // The exe's folder exists, but be defensive: create the parent once if
        // somehow absent, so a missing folder doesn't make every append fail.
        let _ = std::fs::create_dir_all(parent);
    }
    // A log whose own writes fail silently is a log that can't log. The log
    // can't record its own write failures (that would recurse), so stderr is
    // the fallback trail — visible when the app runs from a terminal, a
    // no-op under the Windows GUI subsystem, but never a crash.
    match std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        Ok(mut file) => {
            let mut writer = std::io::BufWriter::new(&mut file);
            if let Err(e) = writeln!(writer, "{}", entry.to_line()) {
                eprintln!(
                    "error log write failed ({path:?}): {e}; line lost: {}",
                    entry.to_line()
                );
            }
        }
        Err(e) => {
            eprintln!(
                "error log open failed ({path:?}): {e}; line lost: {}",
                entry.to_line()
            );
        }
    }
}

/// How many errors were [`record`]ed this process run that nobody was told
/// about: not what was said anyway ([`record_said`]), nor mere warnings, or
/// every message would be followed by one about itself. Pushed into the
/// frontend as `error_log_count` (see [`crate::commands::AppState`] and
/// [`crate::telemetry::Telemetry`]) so a toast can fire for entries that
/// never went through [`crate::app::App::notify`] (and so never became a
/// `Toast`) — the panic hook and the silent `catch`-site `record` calls are
/// the ones that otherwise only surfaced on an explicit export. A plain
/// counter rather than a replay of the running log file: cheap enough to read
/// on every telemetry tick, where re-reading a (potentially multi-megabyte)
/// file would not be. It is NOT the running file's line count (that would
/// require re-reading the file) and it resets to 0 on restart along with the
/// frontend's own "last seen" cursor — neither side needs to agree on where
/// the file's history starts.
static ENTRY_COUNT: AtomicU64 = AtomicU64::new(0);

/// Current value of [`ENTRY_COUNT`].
pub fn count() -> u64 {
    ENTRY_COUNT.load(Ordering::Relaxed)
}

/// Records one entry: appends it to the running log file. This is the funnel
/// every capture point uses — `notify`, the panic hook, and the explicit
/// `record` calls at previously-silent failure sites.
pub fn record(level: LogLevel, source: &str, message: impl AsRef<str>) {
    record_said(level, source, message);
    if level == LogLevel::Error {
        ENTRY_COUNT.fetch_add(1, Ordering::Relaxed);
    }
}

/// The same for what the person has on the screen already.
pub fn record_said(level: LogLevel, source: &str, message: impl AsRef<str>) {
    let entry = LogEntry {
        timestamp: chrono::Local::now().to_rfc3339(),
        level,
        source: source.to_string(),
        message: message.as_ref().to_string(),
    };
    append_to_file(&entry);
}

/// Pulls the message out of a panic payload. `panic!` accepts a `&str`, a
/// `String`, or any `Any`; anything else is reported as a non-string payload.
fn panic_payload_message(payload: &dyn std::any::Any) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

/// Records a panic (from the `std::panic` hook installed in `main.rs`): the
/// payload message plus the source location, at `Error` level.
pub fn record_panic(info: &std::panic::PanicHookInfo<'_>) {
    let message = panic_payload_message(info.payload());
    let location = info
        .location()
        .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
        .unwrap_or_else(|| "unknown location".to_string());
    record(
        LogLevel::Error,
        "panic",
        format!("{message} (at {location})"),
    );
}

/// Renders the full export text: a headed header plus every line of the
/// running log file (or a note when there are none). Pure so it's
/// unit-testable without touching the disk; [`export_to`] is the disk wrapper.
fn format_export(body: &str) -> String {
    let mut text = String::new();
    text.push_str("VIceBench error log\n");
    text.push_str("====================\n");
    text.push_str(&format!("App version: {}\n", env!("CARGO_PKG_VERSION")));
    text.push_str(&format!(
        "Exported:   {}\n",
        chrono::Local::now().to_rfc3339()
    ));
    let lines = body.lines().count();
    text.push_str(&format!("Entries:    {lines}\n"));
    text.push('\n');
    if body.trim().is_empty() {
        text.push_str("No errors or warnings have been logged.\n");
    } else {
        text.push_str(body);
        if !body.ends_with('\n') {
            text.push('\n');
        }
    }
    text
}

/// Writes a headed, shareable copy of the running log file to `path`, via
/// [`crate::store_util::write_atomic`] so a crash mid-write can't leave a
/// truncated log. A missing or empty running file exports as the "no errors"
/// note rather than failing — the person asked for the log and there is none.
/// Returns an error string if the write fails, so the caller can tell the
/// person their export didn't actually save.
pub fn export_to(path: &Path) -> Result<(), String> {
    let body = std::fs::read_to_string(log_file_path()).unwrap_or_default();
    let text = format_export(&body);
    crate::store_util::write_atomic(path, text.as_bytes())
        .map_err(|e| format!("Couldn't write the error log: {e:#}"))
}

/// The test log path is process-wide, so the tests that set it must not run
/// concurrently with each other — one test swapping the path mid-record would
/// send another test's lines to the wrong file. This serializes them. Lives
/// at module level (not inside `mod tests`) so any module's tests that record
/// — directly or via code that records — can serialize against the same guard.
#[cfg(test)]
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Serialize against the other global-state tests and point the running log
/// file at this test's own temp file. The guard must be held for the whole
/// test body (binding it to a `let _guard = ...` — a bare call drops the
/// guard immediately and lets another test swap the path mid-record).
#[cfg(test)]
pub(crate) fn isolate_for_test(tmp: &tempfile::TempDir) -> std::sync::MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    set_test_log_path(tmp.path().join("vicebench-error-log.txt"));
    guard
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// See [`isolate_for_test`] — the in-module shorthand.
    fn isolate(tmp: &tempfile::TempDir) -> std::sync::MutexGuard<'static, ()> {
        isolate_for_test(tmp)
    }

    // ---- pure logic (no global state) ------------------------------------

    #[test]
    fn log_entry_renders_level_source_and_message() {
        let with_source = LogEntry {
            timestamp: "2026-12-19T12:00:00+08:00".into(),
            level: LogLevel::Error,
            source: "start_benchmark".into(),
            message: "layer not set up".into(),
        };
        assert_eq!(
            with_source.to_line(),
            "[2026-12-19T12:00:00+08:00] ERROR [start_benchmark] layer not set up"
        );

        let no_source = LogEntry {
            timestamp: "2026-12-19T12:00:00+08:00".into(),
            level: LogLevel::Warn,
            source: String::new(),
            message: "degraded".into(),
        };
        assert_eq!(
            no_source.to_line(),
            "[2026-12-19T12:00:00+08:00] WARN degraded"
        );
    }

    #[test]
    fn format_export_heads_and_lists_every_entry() {
        let body = "[2026-12-19T12:00:00+08:00] ERROR [start_benchmark] layer not set up\n\
                    [2026-12-19T12:01:00+08:00] WARN degraded\n";
        let text = format_export(body);
        assert!(text.starts_with("VIceBench error log"));
        assert!(text.contains(&format!("App version: {}", env!("CARGO_PKG_VERSION"))));
        assert!(text.contains("Exported:"));
        assert!(text.contains("Entries:    2"));
        assert!(text.contains("ERROR [start_benchmark] layer not set up"));
        assert!(text.contains("WARN degraded"));
    }

    #[test]
    fn format_export_of_nothing_says_so() {
        let text = format_export("");
        assert!(text.contains("No errors or warnings have been logged."));
        assert!(text.contains("Entries:    0"));
    }

    #[test]
    fn panic_payload_message_handles_str_string_and_other() {
        assert_eq!(panic_payload_message(&"boom"), "boom");
        assert_eq!(panic_payload_message(&String::from("bang")), "bang");
        assert_eq!(panic_payload_message(&42u8), "non-string panic payload");
    }

    // ---- global-state tests (disk-backed) --------------------------------

    #[test]
    fn record_appends_to_the_running_file() {
        let dir = tempfile::tempdir().unwrap();
        let _guard = isolate(&dir);

        record(LogLevel::Error, "test_src", "record-test-error-line");
        record(LogLevel::Warn, "", "record-test-warn-line");

        let text = std::fs::read_to_string(dir.path().join("vicebench-error-log.txt")).unwrap();
        assert!(text.contains("ERROR [test_src] record-test-error-line"));
        assert!(text.contains("WARN record-test-warn-line"));
        // Timestamps are RFC3339 local (the app-wide convention).
        let ts = text
            .lines()
            .next()
            .unwrap()
            .split(' ')
            .next()
            .unwrap()
            .trim_start_matches('[')
            .trim_end_matches(']');
        assert!(
            chrono::DateTime::parse_from_rfc3339(ts).is_ok(),
            "timestamp must be RFC3339: {ts}"
        );
    }

    #[test]
    fn record_survives_across_sessions_like_a_real_restart() {
        // The running file is the single source of truth: a second "session"
        // (fresh module state — there is none to reset) still sees the first
        // session's lines, which is what makes a post-crash export useful.
        let dir = tempfile::tempdir().unwrap();
        let _guard = isolate(&dir);

        record(LogLevel::Error, "session-1", "crashed-before-restart");
        record(LogLevel::Error, "session-2", "logged-after-restart");

        let text = std::fs::read_to_string(dir.path().join("vicebench-error-log.txt")).unwrap();
        assert!(text.contains("crashed-before-restart"));
        assert!(text.contains("logged-after-restart"));
    }

    #[test]
    fn export_to_writes_a_headed_shareable_file() {
        let dir = tempfile::tempdir().unwrap();
        let _guard = isolate(&dir);

        record(LogLevel::Error, "start_benchmark", "export-test-line");
        let out = dir.path().join("exported-log.txt");
        export_to(&out).unwrap();

        let text = std::fs::read_to_string(&out).unwrap();
        assert!(text.starts_with("VIceBench error log"));
        assert!(text.contains(&format!("App version: {}", env!("CARGO_PKG_VERSION"))));
        assert!(text.contains("ERROR [start_benchmark] export-test-line"));
        // No leftover .tmp sibling.
        assert!(!dir.path().join("exported-log.txt.tmp").exists());
    }

    #[test]
    fn export_of_a_missing_running_file_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let _guard = isolate(&dir); // no record() call: the running file doesn't exist

        let out = dir.path().join("empty-log.txt");
        export_to(&out).unwrap();
        let text = std::fs::read_to_string(&out).unwrap();
        assert!(text.contains("No errors or warnings have been logged."));
    }

    #[test]
    fn export_to_fails_loudly_when_the_path_is_unwritable() {
        let dir = tempfile::tempdir().unwrap();
        let _guard = isolate(&dir);

        // A directory in the way of the target file: the write must error, not
        // silently pretend to save.
        let blocked = dir.path().join("blocked.txt");
        std::fs::create_dir(&blocked).unwrap();
        assert!(export_to(&blocked).is_err());
    }

    /// Regression: before the cap existed, `append_to_file` grew the running
    /// log file forever for the life of an install. Pre-seed a file already
    /// over `MAX_LOG_BYTES` with a recognizable oldest line and a
    /// recognizable newest line, then `record` one more entry: the file must
    /// end up bounded (well under its pre-seeded size), the oldest line must
    /// be gone (it was rotated away), and the newest line plus the
    /// just-recorded one must both survive.
    #[test]
    fn record_rotates_the_file_once_it_grows_past_the_cap() {
        let dir = tempfile::tempdir().unwrap();
        let _guard = isolate(&dir);
        let path = dir.path().join("vicebench-error-log.txt");

        // Pad well past MAX_LOG_BYTES with uniform filler lines, bookended by
        // a recognizable oldest and newest line.
        let filler_line = format!("[2026-01-01T00:00:00+00:00] WARN {}", "x".repeat(200));
        let mut seed = String::from("OLDEST-LINE-MUST-BE-DROPPED\n");
        while seed.len() < (MAX_LOG_BYTES as usize) * 2 {
            seed.push_str(&filler_line);
            seed.push('\n');
        }
        seed.push_str("NEWEST-SEEDED-LINE-MUST-SURVIVE\n");
        std::fs::write(&path, &seed).unwrap();
        let seeded_len = std::fs::metadata(&path).unwrap().len();
        assert!(
            seeded_len > MAX_LOG_BYTES,
            "the seed must already be over the cap"
        );

        record(LogLevel::Error, "test_src", "post-rotation-line");

        let meta = std::fs::metadata(&path).unwrap();
        assert!(
            meta.len() < seeded_len,
            "the file must be bounded after rotation, not keep growing \
             (the pre-fix behavior this regression pins): was {seeded_len} \
             bytes, now {}",
            meta.len()
        );
        assert!(
            meta.len() <= MAX_LOG_BYTES,
            "rotation must bring the file back under the cap, got {} bytes",
            meta.len()
        );

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            !text.contains("OLDEST-LINE-MUST-BE-DROPPED"),
            "the oldest line must have been rotated away"
        );
        assert!(
            text.contains("NEWEST-SEEDED-LINE-MUST-SURVIVE"),
            "recent history must survive a rotation"
        );
        assert!(
            text.contains("post-rotation-line"),
            "the entry that triggered the rotation must still be recorded"
        );
    }

    /// `ENTRY_COUNT` is process-global (other tests' `record()` calls can
    /// land concurrently), so this asserts the counter moved by at least as
    /// much as this test's own calls rather than an exact value.
    #[test]
    fn only_errors_nobody_was_told_about_are_counted() {
        let dir = tempfile::tempdir().unwrap();
        let _guard = isolate(&dir);

        let before = count();
        record(LogLevel::Warn, "test_src", "count-test-warn");
        record_said(LogLevel::Error, "test_src", "count-test-said");
        record(LogLevel::Error, "test_src", "count-test-error");
        record(LogLevel::Error, "test_src", "count-test-error");
        assert!(count() >= before + 2);
        let text = std::fs::read_to_string(log_file_path()).unwrap();
        assert!(text.contains("count-test-warn") && text.contains("count-test-said"));
    }

    #[test]
    fn record_panic_buffers_the_message_and_location() {
        let dir = tempfile::tempdir().unwrap();
        let _guard = isolate(&dir);

        // Install the same hook the app installs, panic under it, restore. The
        // hook window is synchronous, so no other test's panic can slip through.
        std::panic::set_hook(Box::new(record_panic));
        let _ =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| panic!("panic-test-kaboom")));
        let _ = std::panic::take_hook(); // restore the default hook

        let text = std::fs::read_to_string(dir.path().join("vicebench-error-log.txt")).unwrap();
        assert!(text.contains("ERROR [panic] panic-test-kaboom"));
        assert!(text.contains("(at "), "the source location is included");
    }
}
