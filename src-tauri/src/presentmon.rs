//! Optional high-resolution frame timing through Intel's PresentMon.
//!
//! PresentMon reads the OS's ETW present events for a chosen process, so
//! it sees every actual Present call the layer makes — independent of, and
//! far finer-grained than, the periodic summary line the layer itself logs.
//! It is not bundled here (it is a separate, fast-moving tool with its
//! own releases); point App Settings at your copy and this module drives
//! it as a plain child process and tails the CSV it writes.
//!
//! PresentMon's exact command-line flags have changed across its major
//! versions, so the command is a user-editable template rather than a
//! hard-coded invocation — the App settings tab shows the current default
//! and lets you adjust it per version.

use std::sync::mpsc::{self, Receiver};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read as _, Seek, SeekFrom},
    process::{Child, Command, Stdio},
};

use anyhow::{Context, Result, bail};

/// One parsed row of interest from the CSV: the time between this present
/// and the previous one, which is the frame time a player actually feels.
#[derive(Clone, Copy, Debug)]
pub struct PresentSample {
    pub frame_ms: f64,
}

/// Column names PresentMon has shipped `MsBetweenPresents` under across
/// versions, tried in order.
const FRAME_TIME_COLUMNS: &[&str] = &[
    "MsBetweenPresents",
    "msBetweenPresents",
    "MsBetweenDisplayChange",
];

/// Searches for a PresentMon installation: every PATH entry first (a user
/// who put it on PATH meant it to be found), then the common install dirs.
/// Best-effort — `None` when nothing is found, so the caller leaves frame
/// timing on the layer's summary line. This is the most fragile of the
/// startup auto-detections: PresentMon is a separate tool with its own
/// releases and no registry footprint to query.
pub fn find_presentmon() -> Option<std::path::PathBuf> {
    const EXE: &str = "PresentMon.exe";
    if let Ok(path) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join(EXE);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    for dir in [
        r"C:\Program Files\PresentMon",
        r"C:\Program Files (x86)\PresentMon",
    ] {
        let candidate = std::path::Path::new(dir).join(EXE);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Where the rows come from.
enum Source {
    /// PresentMon's standard output, read by a thread of its own as it comes.
    /// Nothing is kept: a session lasts as long as the game is open, and a file
    /// of every frame of an evening is hundreds of megabytes.
    Output(Receiver<String>),
    /// A file PresentMon writes itself, with a template that has `{out}`.
    File(Option<BufReader<File>>),
}

pub struct PresentMonSession {
    child: Child,
    source: Source,
    frame_time_col: Option<usize>,
    out_path: std::path::PathBuf,
    header: Vec<String>,
    /// Latched the first time [`Self::poll`] notices the child process has
    /// exited (crash, kill, OS cleanup). A dead child stops producing rows
    /// but the session itself stays alive, so without this the run would
    /// silently end with no frame data and no clue why. Taken once by
    /// [`Self::take_child_exited`] so the warning surfaces exactly once.
    child_exited: bool,
    /// `true` once [`Self::poll`] has observed and reaped the child's exit.
    /// A reaped child's `try_wait` keeps reporting its exit status on Windows
    /// (the process handle stays signaled until the `Child` is dropped), so
    /// gating only on `child_exited` would re-latch on every poll after
    /// [`Self::take_child_exited`] cleared it. This flag is never reset — a
    /// session's child dies at most once — so the death is noticed exactly once.
    child_death_noted: bool,
}

impl PresentMonSession {
    /// Starts PresentMon from a command template. `{exe}` is replaced with
    /// the PresentMon executable path and `{pid}` with the target process id.
    ///
    /// What it writes to its standard output comes in through a pipe. PresentMon can also write a file itself (`{out}`), but 2.x opens that so
    /// nobody else can read it, and doesn't flush it: nothing would arrive until
    /// the game closed. To its standard output it flushes every row.
    pub fn start(exe: &std::path::Path, template: &str, pid: u32) -> Result<Self> {
        if !exe.is_file() {
            bail!("PresentMon executable not found at {}", exe.display());
        }
        // The CSV path carries a nonce alongside the pid: the pid alone is
        // public (tasklist), so a predictable name in the shared temp dir
        // could be pre-created by another local process and PresentMon's
        // output (or ours) would land on attacker-chosen bytes. The nonce
        // makes the name effectively unguessable; the remove_file stays as
        // a best-effort safety net for a (practically impossible) nonce
        // collision.
        let nonce = temp_csv_nonce(pid);
        let out_path = std::env::temp_dir().join(format!("vicebench-presentmon-{pid}-{nonce}.csv"));
        let _ = std::fs::remove_file(&out_path);

        let filled = fill_template(
            template,
            &exe.display().to_string(),
            &pid.to_string(),
            &out_path.display().to_string(),
        );
        let writes_file = template.contains("{out}");
        let mut parts = shell_split(&filled);
        if parts.is_empty() {
            bail!("the PresentMon command template is empty");
        }
        let program = parts.remove(0);
        let mut command = Command::new(program);
        command
            .args(parts)
            .stdin(Stdio::null())
            .stdout(if writes_file {
                Stdio::null()
            } else {
                Stdio::piped()
            })
            .stderr(
                File::create(errors_path(&out_path)).map_or_else(|_| Stdio::null(), Into::into),
            );
        // A console program started by a windowed one gets a console window of
        // its own, empty and on top of everything, for the whole run.
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .context("failed to launch PresentMon — check the command template in App Settings")?;
        let source = match child.stdout.take() {
            None => Source::File(None),
            Some(output) => {
                let (send, rows) = mpsc::channel();
                // Ends with the output, when PresentMon does.
                let reading = std::thread::Builder::new()
                    .name("vicebench-presentmon".into())
                    .spawn(move || {
                        for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
                            if send
                                .send(String::from_utf8_lossy(&line).into_owned())
                                .is_err()
                            {
                                break;
                            }
                        }
                    });
                if let Err(e) = reading {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(e).context("couldn't read what PresentMon reports");
                }
                Source::Output(rows)
            }
        };

        Ok(Self {
            child,
            source,
            frame_time_col: None,
            out_path,
            header: Vec::new(),
            child_exited: false,
            child_death_noted: false,
        })
    }

    /// Reads whatever new, complete lines have been appended since the
    /// last poll. Safe to call frequently; it never blocks waiting for
    /// data (a CSV with nothing new yet just yields an empty vec).
    pub fn poll(&mut self) -> Vec<PresentSample> {
        // A child that died mid-run stops producing rows but the session
        // itself stays alive — notice the exit once (non-blocking `try_wait`)
        // so the caller can surface it instead of the run silently ending
        // with no frame data. `child_death_noted` (never reset) keeps this from
        // re-latching after `take_child_exited` clears `child_exited`, since a
        // reaped child's `try_wait` keeps reporting its status on Windows.
        if !self.child_death_noted && matches!(self.child.try_wait(), Ok(Some(_))) {
            self.child_death_noted = true;
            self.child_exited = true;
        }
        let mut out = Vec::new();
        for line in self.new_lines() {
            let Some(record) = parse_csv_record(line.trim_end()) else {
                continue;
            };
            if self.header.is_empty() {
                // Header is read once; the one-time Vec<String> alloc is
                // fine (it's the column-name lookup table).
                self.header = record.iter().map(|f| f.to_owned()).collect();
                self.frame_time_col = FRAME_TIME_COLUMNS.iter().find_map(|wanted| {
                    self.header
                        .iter()
                        .position(|h| h.eq_ignore_ascii_case(wanted))
                });
                continue;
            }
            // Only the one field is read, straight off the record: this is the
            // frame-timing hot loop.
            if let Some(col) = self.frame_time_col
                && let Some(value) = record.get(col)
                && let Ok(frame_ms) = value.parse::<f64>()
                && frame_ms > 0.0
            {
                out.push(PresentSample { frame_ms });
            }
        }
        out
    }

    /// The complete lines that came in since the last call.
    fn new_lines(&mut self) -> Vec<String> {
        let reader = match &mut self.source {
            Source::Output(rows) => return rows.try_iter().collect(),
            Source::File(reader) => reader,
        };
        if reader.is_none() {
            // PresentMon may not have created the file yet.
            *reader = File::open(&self.out_path).ok().map(BufReader::new);
        }
        let Some(reader) = reader else {
            return Vec::new();
        };
        let mut lines = Vec::new();
        loop {
            let mut line = String::new();
            let before = reader.stream_position().unwrap_or(0);
            match reader.read_line(&mut line) {
                Ok(n) if n > 0 && line.ends_with('\n') => lines.push(line),
                // Not all of a line yet: read it again next time.
                Ok(n) => {
                    if n > 0 {
                        let _ = reader.seek(SeekFrom::Start(before));
                    }
                    break;
                }
                Err(_) => break,
            }
        }
        lines
    }

    /// Whether a usable `MsBetweenPresents`-style column was ever found.
    /// `None` until the first header line has been read.
    pub fn frame_time_column_found(&self) -> Option<bool> {
        if self.header.is_empty() {
            None
        } else {
            Some(self.frame_time_col.is_some())
        }
    }

    /// Takes the one-shot "the PresentMon process exited" flag — `true`
    /// exactly once after the child dies, so the caller can warn about it a
    /// single time instead of every poll.
    pub fn take_child_exited(&mut self) -> bool {
        std::mem::take(&mut self.child_exited)
    }

    /// The last thing PresentMon had to say for itself, such as "access denied".
    pub fn last_words(&self) -> Option<String> {
        let text = std::fs::read(errors_path(&self.out_path)).ok()?;
        text_of(&text)
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .map(str::to_string)
    }
}

/// What PresentMon wrote. Into a file it's UTF-16, and into a pipe it isn't.
fn text_of(bytes: &[u8]) -> String {
    match bytes.strip_prefix(&[0xff, 0xfe]) {
        Some(wide) => {
            let (letters, _) = wide.as_chunks::<2>();
            let letters: Vec<u16> = letters.iter().copied().map(u16::from_le_bytes).collect();
            String::from_utf16_lossy(&letters)
        }
        None => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// How PresentMon got on when it was tried for a moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trial {
    Works,
    /// Windows doesn't let it see any frames.
    Refused,
    /// It didn't work for another reason, in its own words.
    Failed(String),
}

/// Starts PresentMon for a second, for a program that shows no frames, to see
/// whether Windows lets it. Its session has a name of its own, so one that's
/// watching the game goes on.
pub fn try_out(exe: &std::path::Path) -> Trial {
    const PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);
    let mut command = Command::new(exe);
    command
        .args(["--process_id", &std::process::id().to_string()])
        .args(["--session_name", "VIceBench check"])
        .args(["--timed", "1", "--terminate_after_timed"])
        .args(["--output_stdout", "--stop_existing_session"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => return Trial::Failed(e.to_string()),
    };
    let said = child.stderr.take().map(|mut said| {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = said.read_to_end(&mut text);
            text_of(&text)
        })
    });
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < PATIENCE => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let said = said.and_then(|said| said.join().ok()).unwrap_or_default();
    match status {
        // Windows' own programs end it when it's done, and so does it itself.
        Some(status) if status.success() => Trial::Works,
        Some(status) => why_it_failed(&said, &status.to_string()),
        None => Trial::Failed("it didn't stop".to_string()),
    }
}

fn why_it_failed(said: &str, status: &str) -> Trial {
    let lower = said.to_lowercase();
    if lower.contains("access denied") || lower.contains("performance log users") {
        return Trial::Refused;
    }
    // It can warn about something else first.
    let mut lines = said.lines().map(str::trim).filter(|line| !line.is_empty());
    let why = lines
        .clone()
        .find(|line| line.starts_with("error"))
        .or_else(|| lines.next());
    Trial::Failed(why.unwrap_or(status).to_string())
}

/// Deletes what sessions of a VIceBench that was killed left behind. One still
/// in use by another VIceBench can't be deleted, and stays.
pub fn clear_leftovers() {
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let ours = name.to_str().is_some_and(|name| {
            name.starts_with("vicebench-presentmon-")
                && (name.ends_with(".csv") || name.ends_with(".err"))
        });
        if ours {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn errors_path(out_path: &std::path::Path) -> std::path::PathBuf {
    out_path.with_extension("err")
}

impl Drop for PresentMonSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.out_path);
        let _ = std::fs::remove_file(errors_path(&self.out_path));
    }
}

/// Parses one CSV line into its fields, honoring RFC-4180 quoting so a field
/// that contains a comma (e.g. an app name like `"GTA, The"`) stays ONE field
/// instead of splitting and shifting every later column out from under the
/// frame-time lookup. Returns the parsed record — the csv parser's own
/// allocation, with no extra per-field copies — so the frame-timing hot loop
/// can read a single field straight off it via [`csv::StringRecord::get`].
/// `None` when the line can't be read as a single record.
fn parse_csv_record(line: &str) -> Option<csv::StringRecord> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_reader(line.as_bytes());
    match reader.records().next() {
        Some(Ok(record)) => Some(record),
        _ => None,
    }
}

/// A tiny, dependency-free `cmd`-style splitter: whitespace separated,
/// `"..."` groups one argument. Good enough for the simple paths and
/// flags a PresentMon command template needs.
fn shell_split(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for c in s.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Substitutes `{exe}`, `{pid}` and `{out}` in ONE pass over the template:
/// substituted text is never re-scanned, so a value that happens to contain
/// one of the placeholder strings (a path with a literal `{out}` in it)
/// can't cascade into the next replacement the way chained `.replace` calls
/// would. Unknown `{...}` groups and stray braces pass through untouched.
fn fill_template(template: &str, exe: &str, pid: &str, out: &str) -> String {
    let mut filled = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        filled.push_str(&rest[..open]);
        rest = &rest[open + 1..];
        let Some(close) = rest.find('}') else {
            // No closing brace — the rest is literal.
            filled.push('{');
            filled.push_str(rest);
            return filled;
        };
        match &rest[..close] {
            "exe" => filled.push_str(exe),
            "pid" => filled.push_str(pid),
            "out" => filled.push_str(out),
            other => {
                filled.push('{');
                filled.push_str(other);
                filled.push('}');
            }
        }
        rest = &rest[close + 1..];
    }
    filled.push_str(rest);
    filled
}

/// A short, effectively unguessable suffix for the session's temp CSV path
/// (see [`PresentMonSession::start`]): a blake3 tag over the pid and the
/// current nanosecond clock — unpredictable to anything that can't see the
/// exact launch instant, and stable enough that a collision needs two
/// launches within the same nanosecond on the same pid.
fn temp_csv_nonce(pid: u32) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut hasher = blake3::Hasher::new();
    hasher.update(&pid.to_le_bytes());
    hasher.update(&nanos.to_le_bytes());
    hasher.finalize().to_hex()[..12].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real, short-lived executable to stand in for a PresentMon process
    /// that exits almost immediately — `PresentMonSession` only cares that
    /// its child process is a real OS process, not that it is PresentMon
    /// itself, so the Windows command shell (always present on the Windows
    /// machines these tests run on) makes a perfectly good stand-in for
    /// "a process that dies". `None` when no shell can be found (e.g. a
    /// non-Windows dev machine), so the test can skip instead of failing for
    /// an unrelated reason.
    fn test_shell_exe() -> Option<std::path::PathBuf> {
        let path = std::path::PathBuf::from(std::env::var("COMSPEC").ok()?);
        path.is_file().then_some(path)
    }

    /// The whole point of [`PresentMonSession::poll`]'s `try_wait` check: a
    /// process that exits (crash, kill, or — here — just running to
    /// completion) must be detected as dead exactly once, not missed and not
    /// reported on every subsequent poll.
    #[test]
    fn a_dead_child_is_detected_via_take_child_exited() {
        let Some(exe) = test_shell_exe() else {
            return; // No shell found on this machine — nothing to test against.
        };
        let mut session =
            PresentMonSession::start(&exe, r#""{exe}" /C exit 0"#, std::process::id())
                .expect("the shell executable must start");

        let mut exited = false;
        for _ in 0..500 {
            session.poll();
            if session.take_child_exited() {
                exited = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(
            exited,
            "a process that exits almost immediately must be detected as dead"
        );
        // One-shot: without a new death, the flag must not report again.
        assert!(!session.take_child_exited());
        session.poll();
        assert!(
            !session.take_child_exited(),
            "polling a session whose child already exited must not re-latch the flag"
        );
    }

    /// Frames arrive while the program writing them is still running. That was
    /// the bug: PresentMon keeps the file it opens itself to itself.
    #[test]
    fn frames_arrive_while_it_is_still_running() {
        let Some(exe) = test_shell_exe() else {
            return;
        };
        let template = r#""{exe}" /C echo Application,MsBetweenPresents&echo a,16.5&echo a,8.25&ping -n 6 127.0.0.1>nul"#;
        let mut session = PresentMonSession::start(&exe, template, std::process::id())
            .expect("the shell executable must start");
        let mut frames = Vec::new();
        for _ in 0..300 {
            frames.extend(session.poll().into_iter().map(|s| s.frame_ms));
            if frames.len() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(frames, [16.5, 8.25]);
        assert!(!session.take_child_exited(), "it should still be running");
    }

    #[test]
    fn splits_quoted_paths() {
        let parts = shell_split(
            r#""C:\Program Files\PresentMon.exe" --process_id 123 --output_file "C:\temp\out.csv""#,
        );
        assert_eq!(
            parts,
            vec![
                r"C:\Program Files\PresentMon.exe",
                "--process_id",
                "123",
                "--output_file",
                r"C:\temp\out.csv"
            ]
        );
    }

    #[test]
    fn template_substitution_is_single_pass() {
        // A value containing a placeholder string must NOT be re-substituted
        // (chained .replace calls would cascade here): the exe path's literal
        // {out} survives untouched.
        let filled = fill_template(
            "{exe} --out {out}",
            r"C:\tools\{out}\PresentMon.exe",
            "4242",
            r"C:\temp\out.csv",
        );
        assert_eq!(
            filled,
            r"C:\tools\{out}\PresentMon.exe --out C:\temp\out.csv"
        );
        // Same for {pid} inside the exe value.
        let filled2 = fill_template("{exe} {pid} {out}", r"C:\a\{pid}.exe", "7", r"C:\b.csv");
        assert_eq!(filled2, r"C:\a\{pid}.exe 7 C:\b.csv");
    }

    #[test]
    fn template_unknown_groups_and_stray_braces_pass_through() {
        // An unknown {group} passes through literally (known ones still fill).
        assert_eq!(fill_template("{exe}{unknown}", "E", "1", "O"), "E{unknown}");
        // An empty {} group is unknown and passes through.
        assert_eq!(fill_template("{exe}{}", "E", "1", "O"), "E{}");
        // A stray unclosed brace: everything from the '{' on is literal.
        assert_eq!(fill_template("a{b", "E", "1", "O"), "a{b");
        // No braces at all: unchanged.
        assert_eq!(fill_template("100%", "E", "1", "O"), "100%");
    }

    #[test]
    fn temp_csv_nonce_is_short_hex_and_varies() {
        let a = temp_csv_nonce(1234);
        let b = temp_csv_nonce(1234);
        assert_eq!(a.len(), 12);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        // Two calls in the same nanosecond are practically impossible; the
        // nanosecond clock differs, so the tags differ.
        assert_ne!(a, b);
    }

    #[test]
    fn csv_fields_parse_a_plain_row() {
        // The common case — no quoting — must match the old comma-split exactly.
        let record = parse_csv_record("16.5,33.1,60.0").expect("line should parse");
        let fields: Vec<&str> = record.iter().collect();
        assert_eq!(fields, vec!["16.5", "33.1", "60.0"]);
    }

    #[test]
    fn csv_fields_keep_a_quoted_comma_as_one_field() {
        // A field containing a comma stays ONE field, so the frame-time column
        // isn't shifted out from under the lookup. A naive split(',') would have
        // produced four fields ("\"GTA", " The\"", "16.5", "foo") and read the
        // wrong column.
        let record = parse_csv_record(r#""GTA, The",16.5,foo"#).expect("line should parse");
        let fields: Vec<&str> = record.iter().collect();
        assert_eq!(fields, vec!["GTA, The", "16.5", "foo"]);
    }

    /// Rows come straight from PresentMon's output, and nothing is written
    /// anywhere on the way.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn rows_come_from_the_output_without_a_file() {
        let cmd = std::path::PathBuf::from(std::env::var("ComSpec").unwrap());
        let template =
            r#""{exe}" /c "echo Application,MsBetweenPresents&echo game,16.5&echo game,17""#;
        let mut session = super::PresentMonSession::start(&cmd, template, 424_242).unwrap();
        let mut got = Vec::new();
        for _ in 0..500 {
            got.extend(session.poll().into_iter().map(|row| row.frame_ms));
            if got.len() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(got, [16.5, 17.0]);
        assert!(!session.out_path.exists());
    }

    #[test]
    fn tells_no_permission_from_not_working() {
        for said in [
            "error: failed to start trace session: access denied.\r\n",
            "error: PresentMon requires either administrative privileges or to be run by a user in the \"Performance Log Users\" user group.",
        ] {
            assert_eq!(why_it_failed(said, "exit code: 6"), Trial::Refused);
        }
        assert_eq!(
            why_it_failed(
                "warning: something\r\nerror: unrecognized option '--timed'\r\nusage:\r\n",
                "x"
            ),
            Trial::Failed("error: unrecognized option '--timed'".to_string())
        );
        assert_eq!(
            why_it_failed("", "exit code: 5"),
            Trial::Failed("exit code: 5".to_string())
        );
        let wide = [0xff, 0xfe, b'n', 0, b'o', 0, 0x1f, 0x04];
        assert_eq!(text_of(&wide), "noП");
        assert_eq!(text_of("noП".as_bytes()), "noП");
        assert_eq!(text_of(&[0xff, 0xfe, b'n']), "");
        let gone = std::path::Path::new("no-such-folder").join("PresentMon.exe");
        assert!(matches!(try_out(&gone), Trial::Failed(_)));
    }

    /// The real one, as an administrator and as a normal account has it. Fetches
    /// it, so it isn't one of the tests that always run.
    #[test]
    #[ignore = "downloads PresentMon and needs an administrator"]
    #[cfg(windows)]
    fn the_real_one_works_and_is_refused_without_rights() {
        let exe = crate::presentmon_install::install()
            .unwrap_or_else(|e| panic!("{e}"))
            .exe_path;
        assert_eq!(try_out(&exe), Trial::Works);

        // A token without the administrator's rights, as every program has that
        // isn't started as one.
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (script, said) = (dir.path().join("try.cmd"), dir.path().join("said.txt"));
        let text = format!(
            "@\"{}\" --process_id 4 --session_name \"VIceBench test\" --timed 1 --terminate_after_timed --output_stdout > nul 2> \"{}.part\"\r\n@move \"{1}.part\" \"{1}\"\r\n",
            exe.display(),
            said.display()
        );
        std::fs::write(&script, text).unwrap_or_else(|e| panic!("{e}"));
        let started = Command::new("runas")
            .arg("/trustlevel:0x20000")
            .arg(&script)
            .status();
        assert!(started.is_ok_and(|status| status.success()));
        let began = std::time::Instant::now();
        while !said.is_file() && began.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let said = text_of(&std::fs::read(&said).unwrap_or_default());
        assert_eq!(why_it_failed(&said, "nothing"), Trial::Refused, "{said}");
    }
}
