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

use std::{
    fs::File,
    io::{BufRead, BufReader, Seek, SeekFrom},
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

pub struct PresentMonSession {
    child: Child,
    reader: Option<BufReader<File>>,
    frame_time_col: Option<usize>,
    out_path: std::path::PathBuf,
    header: Vec<String>,
    /// Latched the first time [`Self::poll`] notices the child process has
    /// exited (crash, kill, OS cleanup). A dead child stops producing rows
    /// but the session itself stays alive, so without this the run would
    /// silently end with no frame data and no clue why. Taken once by
    /// [`Self::take_child_exited`] so the warning surfaces exactly once.
    child_exited: bool,
}

impl PresentMonSession {
    /// Starts PresentMon from a command template. `{exe}` is replaced with
    /// the PresentMon executable path, `{pid}` with the target process id
    /// and `{out}` with a fresh CSV path this session owns and deletes on
    /// drop (best-effort).
    pub fn start(exe: &std::path::Path, template: &str, pid: u32) -> Result<Self> {
        if !exe.is_file() {
            bail!("PresentMon executable not found at {}", exe.display());
        }
        let out_path = std::env::temp_dir().join(format!("vicebench-presentmon-{pid}.csv"));
        let _ = std::fs::remove_file(&out_path);

        let filled = template
            .replace("{exe}", &exe.display().to_string())
            .replace("{pid}", &pid.to_string())
            .replace("{out}", &out_path.display().to_string());
        let mut parts = shell_split(&filled);
        if parts.is_empty() {
            bail!("the PresentMon command template is empty");
        }
        let program = parts.remove(0);
        let child = Command::new(program)
            .args(parts)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("failed to launch PresentMon — check the command template in App Settings")?;

        Ok(Self {
            child,
            reader: None,
            frame_time_col: None,
            out_path,
            header: Vec::new(),
            child_exited: false,
        })
    }

    /// Reads whatever new, complete lines have been appended since the
    /// last poll. Safe to call frequently; it never blocks waiting for
    /// data (a CSV with nothing new yet just yields an empty vec).
    pub fn poll(&mut self) -> Vec<PresentSample> {
        // A child that died mid-run stops producing rows but the session
        // itself stays alive — notice the exit once (non-blocking `try_wait`)
        // so the caller can surface it instead of the run silently ending
        // with no frame data.
        if !self.child_exited && matches!(self.child.try_wait(), Ok(Some(_))) {
            self.child_exited = true;
        }
        if self.reader.is_none() {
            let Ok(file) = File::open(&self.out_path) else {
                return Vec::new(); // PresentMon hasn't created the file yet.
            };
            self.reader = Some(BufReader::new(file));
        }
        let reader = self.reader.as_mut().expect("just set");

        let mut out = Vec::new();
        let mut line = String::new();
        loop {
            line.clear();
            let pos_before = reader.stream_position().unwrap_or(0);
            match reader.read_line(&mut line) {
                Ok(0) => break, // No complete line yet; stay at pos_before for next poll.
                Ok(_) if !line.ends_with('\n') => {
                    // A partial line PresentMon hasn't finished flushing: rewind and retry next poll.
                    let _ = reader.seek(SeekFrom::Start(pos_before));
                    break;
                }
                Ok(_) => {
                    let trimmed = line.trim_end();
                    if self.header.is_empty() {
                        self.header = trimmed.split(',').map(str::to_owned).collect();
                        self.frame_time_col = FRAME_TIME_COLUMNS.iter().find_map(|wanted| {
                            self.header
                                .iter()
                                .position(|h| h.eq_ignore_ascii_case(wanted))
                        });
                        continue;
                    }
                    let Some(col) = self.frame_time_col else {
                        continue;
                    };
                    if let Some(value) = trimmed.split(',').nth(col)
                        && let Ok(frame_ms) = value.parse::<f64>()
                        && frame_ms > 0.0
                    {
                        out.push(PresentSample { frame_ms });
                    }
                }
                Err(_) => break,
            }
        }
        out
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
}

impl Drop for PresentMonSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.out_path);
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
