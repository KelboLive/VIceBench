//! One text with everything somebody needs to find out what's wrong on another
//! PC: the check's results, versions, settings and the last of the logs.
//!
//! It's meant to be put on the internet, so names go: the account's, the PC's,
//! and any other in a path under `Users`. It's shown before it goes anywhere.

use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

use crate::{
    commands::{SharedApp, lock_app},
    setup_check,
};

/// GitHub takes 65,536 letters at most, with what's written beside it. So much
/// of each log, from its end.
const VICEBENCHS_LETTERS: usize = 22_000;
const VICEHOOKS_LETTERS: usize = 14_000;
const SETTINGS_LETTERS: usize = 16_000;
/// A line of either can be a whole file somebody else wrote.
const LONGEST_LINE: usize = 600;
const MOST_FILES: usize = 60;

/// Writes the report. Takes as long as the check does, off the lock.
pub fn write(app: &SharedApp) -> String {
    let check = setup_check::check(app);
    let (config, hardware, driver, mods) = {
        let app = lock_app(app);
        (
            app.config.clone(),
            app.hardware.clone(),
            app.driver_label.clone(),
            crate::plugin_install::native_mods_dir(&app).map(|(dir, _)| dir),
        )
    };
    let mut out = String::new();
    let _ = writeln!(
        out,
        "VIceBench {} problem report",
        env!("CARGO_PKG_VERSION")
    );
    let _ = writeln!(out, "{}", chrono::Local::now().format("%Y-%m-%d %H:%M %:z"));
    let _ = writeln!(out, "Windows:  {}", hardware.os);
    let _ = writeln!(
        out,
        "CPU:      {} ({} cores)",
        hardware.cpu_name, hardware.physical_cores
    );
    let _ = writeln!(out, "Memory:   {:.0} GB", hardware.ram_total_mb / 1024.0);
    let _ = writeln!(
        out,
        "Graphics: {} ({:.0} GB), driver {driver}",
        hardware.gpu_name,
        hardware.gpu_vram_total_mb / 1024.0
    );

    part(
        &mut out,
        "Setup check",
        &check.map_or_else(|busy| busy, |check| setup_check::as_text(&check)),
    );
    if let Some(mods) = &mods {
        part(
            &mut out,
            &format!("Plugins in {}", mods.display()),
            &files_in(mods),
        );
    }
    part(
        &mut out,
        "VIceBench's log",
        &last_lines(&crate::error_log::text(), VICEBENCHS_LETTERS),
    );
    if let Some(log) = mods.as_deref().and_then(vicehooks_log) {
        part(
            &mut out,
            "ViceHook's log",
            &last_lines(&log, VICEHOOKS_LETTERS),
        );
    }
    part(
        &mut out,
        "VIceBench's settings",
        &serde_json::to_string_pretty(&config)
            .unwrap_or_else(|e| e.to_string())
            .chars()
            .take(SETTINGS_LETTERS)
            .collect::<String>(),
    );
    Names::of_this_pc().hide(&out)
}

fn part(out: &mut String, title: &str, body: &str) {
    let body = body.trim_end();
    let body = if body.is_empty() { "(empty)" } else { body };
    let _ = write!(out, "\n== {title} ==\n{body}\n");
}

fn files_in(dir: &Path) -> String {
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let about = entry.metadata().ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let changed = about.modified().ok().map(|at| {
                chrono::DateTime::<chrono::Local>::from(at)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            });
            Some(if about.is_dir() {
                format!("{name}\\")
            } else {
                format!(
                    "{name}  {} bytes  {}",
                    about.len(),
                    changed.unwrap_or_default()
                )
            })
        })
        .collect();
    files.sort_by_key(|file| file.to_lowercase());
    if files.len() > MOST_FILES {
        let more = files.len() - MOST_FILES;
        files.truncate(MOST_FILES);
        files.push(format!("and {more} more"));
    }
    files.join("\n")
}

/// It's beside `ViceHook.dll`, which can be in the folder above the mods.
fn vicehooks_log(mods: &Path) -> Option<String> {
    let places = [Some(mods), mods.parent()];
    let newest: PathBuf = places
        .into_iter()
        .flatten()
        .map(|dir| dir.join("ViceHook.log"))
        .max_by_key(|file| {
            std::fs::metadata(file)
                .and_then(|file| file.modified())
                .ok()
        })?;
    Some(String::from_utf8_lossy(&std::fs::read(newest).ok()?).into_owned())
}

fn last_lines(text: &str, most: usize) -> String {
    let cut = |line: &str| -> String {
        if line.chars().count() > LONGEST_LINE {
            line.chars().take(LONGEST_LINE).chain(['…']).collect()
        } else {
            line.to_string()
        }
    };
    let mut letters = 0;
    let mut lines: Vec<String> = text
        .lines()
        .rev()
        .map(cut)
        .take_while(|line| {
            letters += line.chars().count() + 1;
            letters <= most
        })
        .collect();
    lines.reverse();
    lines.join("\n")
}

/// What says who somebody is.
struct Names {
    /// With what's written instead.
    words: Vec<(String, &'static str)>,
}

impl Names {
    fn of_this_pc() -> Self {
        let var = |name| std::env::var(name).unwrap_or_default();
        // The folder keeps the name an account was made with.
        let folder = Path::new(&var("USERPROFILE"))
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self::new(&[&var("USERNAME"), &folder], &var("COMPUTERNAME"))
    }

    fn new(accounts: &[&str], pc: &str) -> Self {
        let words = accounts
            .iter()
            .map(|name| (*name, "[user]"))
            .chain([(pc, "[pc]")])
            // These say nothing about anybody, and are ordinary words elsewhere.
            .filter(|(name, _)| {
                name.chars().count() > 2
                    && ![
                        "administrator",
                        "admin",
                        "user",
                        "owner",
                        "public",
                        "default",
                        "gamer",
                    ]
                    .contains(&name.to_lowercase().as_str())
            })
            .map(|(name, instead)| (name.to_string(), instead))
            .collect();
        Self { words }
    }

    fn hide(&self, text: &str) -> String {
        let mut text = without_user_folders(text);
        for (word, instead) in &self.words {
            text = replace_word(&text, word, instead);
        }
        text
    }
}

/// Replaces the folder after every `Users`, however the path is written:
/// `C:\Users\Ann`, `C:\\Users\\Ann` as in JSON, `/users/ANNSMI~1`.
fn without_user_folders(text: &str) -> String {
    const USERS: &str = "users";
    let is_slash = |c: char| c == '\\' || c == '/';
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(slash) = rest.find(is_slash) {
        let (before, from) = rest.split_at(slash);
        out.push_str(before);
        let after = from.trim_start_matches(is_slash);
        out.push_str(&from[..from.len() - after.len()]);
        rest = after;
        if !after
            .get(..USERS.len())
            .is_some_and(|name| name.eq_ignore_ascii_case(USERS))
        {
            continue;
        }
        let (users, tail) = after.split_at(USERS.len());
        let name = tail.trim_start_matches(is_slash);
        if name.len() == tail.len() {
            continue;
        }
        out.push_str(users);
        out.push_str(&tail[..tail.len() - name.len()]);
        // A name can have spaces, so without a slash after it there's no telling
        // where it ends. The account's own is found as a word then.
        let end = name
            .find(|c: char| is_slash(c) || "\"<>|:*?\r\n".contains(c))
            .unwrap_or(name.len());
        let ends_in_a_slash = name[end..].starts_with(is_slash);
        let whole = ends_in_a_slash || name[end..].starts_with('"');
        let end = if whole {
            end
        } else {
            name.find(char::is_whitespace).unwrap_or(end).min(end)
        };
        out.push_str("[user]");
        rest = &name[end..];
    }
    out.push_str(rest);
    out
}

/// Replaces a word wherever it isn't part of a longer one, in any case.
fn replace_word(text: &str, word: &str, instead: &str) -> String {
    let word: Vec<char> = word.chars().flat_map(char::to_lowercase).collect();
    let mut out = String::with_capacity(text.len());
    let mut inside_a_word = false;
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let end = if inside_a_word {
            None
        } else {
            end_of(rest, &word).filter(|end| {
                !rest[*end..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric)
            })
        };
        if let Some(end) = end {
            out.push_str(instead);
            rest = &rest[end..];
        } else {
            inside_a_word = first.is_alphanumeric();
            out.push(first);
            rest = &rest[first.len_utf8()..];
        }
    }
    out
}

/// Where `word` ends when the text starts with it.
fn end_of(text: &str, word: &[char]) -> Option<usize> {
    let mut left = word.iter();
    let mut wanted = left.next()?;
    for (at, letter) in text.char_indices() {
        for lower in letter.to_lowercase() {
            if lower != *wanted {
                return None;
            }
            match left.next() {
                Some(next) => wanted = next,
                None => return Some(at + letter.len_utf8()),
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn nobodys_name_is_in_it() {
        let names = Names::new(&["Zoë Müller", "zoemu"], "ZOES-PC");
        let hidden = |text: &str| names.hide(text);
        for (text, expected) in [
            (r"C:\Users\zoemu\AppData", r"C:\Users\[user]\AppData"),
            (r#""C:\\Users\\zoemu\\a b""#, r#""C:\\Users\\[user]\\a b""#),
            ("c:/users/ZOEMU~1/x", "c:/users/[user]/x"),
            // Somebody else's, on the same PC.
            (r"D:\Users\Bob Ross\x and", r"D:\Users\[user]\x and"),
            (
                r#"{"a":"C:\\Users\\Bob Ross"}"#,
                r#"{"a":"C:\\Users\\[user]"}"#,
            ),
            (r"C:\Users\Bob is where", r"C:\Users\[user] is where"),
            ("hello ZOË MÜLLER, on zoes-pc.", "hello [user], on [pc]."),
            ("zoemu_2 zoemus", "[user]_2 zoemus"),
            ("C:\\Users\\zoemu", "C:\\Users\\[user]"),
            ("no\\names\\here/", "no\\names\\here/"),
            ("a\\Users", "a\\Users"),
            ("a\\usersé\\b", "a\\usersé\\b"),
            ("", ""),
        ] {
            assert_eq!(hidden(text), expected);
        }
        // Words anybody uses stay where they are.
        let names = Names::new(&["Administrator", "Al"], "PC");
        assert_eq!(
            names.hide(r"C:\Users\Administrator\x runs as administrator. Al's PC"),
            r"C:\Users\[user]\x runs as administrator. Al's PC"
        );
        assert_eq!(names.hide(r"C:\Users\Al\x"), r"C:\Users\[user]\x");
    }

    #[test]
    fn a_long_log_is_cut_to_its_end() {
        let log: String = (1..=500).map(|n| format!("line {n}\n")).collect();
        let last = last_lines(&log, 30);
        assert_eq!(last, "line 498\nline 499\nline 500");
        let long = last_lines(&"é".repeat(5000), 1000);
        assert_eq!(long.chars().count(), LONGEST_LINE + 1);
    }

    #[test]
    fn it_has_the_check_and_the_logs() {
        let dir = tempfile::tempdir().unwrap();
        let _guard = crate::error_log::isolate_for_test(&dir);
        crate::error_log::record(
            crate::error_log::LogLevel::Warn,
            "test",
            r"couldn't open C:\Users\Somebody\a.txt",
        );
        let app = SharedApp::new(std::sync::Mutex::new(crate::app::epoch_app()));
        let report = write(&app);
        for title in ["Setup check", "VIceBench's log", "VIceBench's settings"] {
            assert!(report.contains(&format!("== {title} ==")), "{report}");
        }
        assert!(report.contains(r"C:\Users\[user]\a.txt"), "{report}");
        assert!(!report.contains("Somebody"));
        assert!(report.contains("FrameTimes: "));
    }

    #[test]
    fn finds_vicehooks_log_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let mods = dir.path().join("mods");
        std::fs::create_dir(&mods).unwrap();
        assert_eq!(vicehooks_log(&mods), None);
        std::fs::write(dir.path().join("ViceHook.log"), "above").unwrap();
        assert_eq!(vicehooks_log(&mods).as_deref(), Some("above"));
        std::fs::write(mods.join("ViceBenchNatives.asi"), "12").unwrap();
        assert!(files_in(&mods).starts_with("ViceBenchNatives.asi  2 bytes"));
    }
}
