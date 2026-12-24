//! larp-more-better's `lmb.toml`, which replaced its `settings.ini` in 0.7.
//!
//! The launcher and the game's own menu share this one file, and most of it is
//! none of VIceBench's business: paths, key bindings, add-ons. So only the
//! lines for the game's settings are read, and only the ones that change are
//! rewritten. The game knows a setting by its key and one of its choices, the
//! file sometimes by another section, name or spelling; [`place`],
//! [`from_file`] and [`to_file`] are the difference.

use std::collections::BTreeMap;
use std::path::Path;

/// The file's name, in the install's own folder.
pub const FILE: &str = "lmb.toml";

/// The section for every setting without a place of its own.
const GAME: &str = "graphics.game";

pub fn is(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(FILE))
}

/// The section and the name a setting goes by in the file.
fn place(key: &str) -> (&'static str, &str) {
    match key {
        "resolution" | "frame_rate" | "hdr_peak_nits" => ("display", key),
        "hdr_game_nits" => ("display", "hdr_paper_white"),
        "first_person" | "first_person_fov" => ("controls", key),
        "upscaler"
        | "upscaler_mode"
        | "rr_mode"
        | "frame_generator"
        | "frame_generation"
        | "reflex"
        | "vram_limit"
        | "tree_tessellation_enabled" => ("graphics", key),
        _ => (GAME, key),
    }
}

/// The setting a line of the file is about, if it's one of the game's.
fn setting_at(section: &str, name: &str) -> Option<String> {
    let key = if section == "display" && name == "hdr_paper_white" {
        "hdr_game_nits"
    } else {
        name
    };
    (section == GAME || place(key) == (section, name)).then(|| key.to_string())
}

/// What a value in the file is called among the setting's choices. `None`
/// leaves the setting at its default.
fn from_file(key: &str, value: &str) -> Option<String> {
    let value = value.trim().to_ascii_lowercase();
    let unset = value.is_empty() || value == "default";
    let text = match key {
        "resolution" if unset || value == "match_monitor" => return None,
        "frame_rate" if value.is_empty() || value == "0" => "unlimited",
        "hdr_peak_nits" if value.is_empty() || value == "0" => "display",
        "vram_limit" if unset || value == "0" || value == "off" => "off",
        "vram_limit" if !value.ends_with('%') => return Some(format!("{value}%")),
        "rr_mode" if value == "auto" => return None,
        "frame_generator" if value == "off" => return None,
        "first_person_fov" | "sync_interval" if value == "0" => return None,
        "upscaler_mode" | "rr_mode" => match value.as_str() {
            "ultra-perf" | "ultra_perf" => "ultra performance",
            "perf" => "performance",
            "ultra-quality" | "ultra_quality" => "ultra quality",
            _ if unset => return None,
            other => other,
        },
        _ if unset => return None,
        _ => match value.as_str() {
            "true" => "on",
            "false" => "off",
            other => other,
        },
    };
    Some(text.to_string())
}

/// A choice as the file writes it.
fn to_file(key: &str, choice: &str) -> String {
    let choice = choice.trim();
    let number = |zero: &str| {
        if choice.eq_ignore_ascii_case(zero) {
            "0".to_string()
        } else if choice.parse::<i64>().is_ok() {
            choice.to_string()
        } else {
            quoted(choice)
        }
    };
    match key {
        "frame_rate" => number("unlimited"),
        "hdr_peak_nits" => number("display"),
        "hdr_game_nits" | "first_person_fov" => number(""),
        "tree_tessellation_enabled" | "first_person" => {
            choice.eq_ignore_ascii_case("on").to_string()
        }
        "vram_limit" => quoted(choice.trim_end_matches('%').trim()),
        "upscaler_mode" | "rr_mode" => quoted(match choice {
            "ultra performance" => "ultra-perf",
            "performance" => "perf",
            "ultra quality" => "ultra-quality",
            other => other,
        }),
        _ => quoted(choice),
    }
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

enum Line<'a> {
    Section(&'a str),
    /// The name, the value without its quotes, and what follows it.
    Entry(&'a str, &'a str, &'a str),
    Other,
}

fn line(text: &str) -> Line<'_> {
    let text = text.trim();
    if text.starts_with(['#', ';']) {
        return Line::Other;
    }
    if let Some(rest) = text.strip_prefix('[') {
        return match rest.split_once(']') {
            Some((name, _)) if !rest.starts_with('[') => Line::Section(name.trim()),
            _ => Line::Other,
        };
    }
    let Some((name, rest)) = text.split_once('=') else {
        return Line::Other;
    };
    let name = name.trim().trim_matches(['"', '\'']);
    let rest = rest.trim();
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''));
    let (value, after) = match quote {
        Some(quote) => match rest[1..].find(quote) {
            Some(end) => (&rest[1..1 + end], &rest[end + 2..]),
            None => return Line::Other,
        },
        None => rest.split_at(rest.find(['#', ';']).unwrap_or(rest.len())),
    };
    Line::Entry(name, value.trim(), after.trim())
}

/// Every game setting the file has, by its key, as one of its choices.
pub fn read(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut section = "";
    // A setting with a place of its own is only looked for elsewhere when it
    // isn't there.
    let mut placed = std::collections::BTreeSet::new();
    for text in text.trim_start_matches('\u{feff}').lines() {
        match line(text) {
            Line::Section(name) => section = name,
            Line::Entry(name, value, _) => {
                let Some(key) = setting_at(section, name) else {
                    continue;
                };
                let own = place(&key).0 == section;
                if own {
                    placed.insert(key.clone());
                } else if placed.contains(&key) {
                    continue;
                }
                match from_file(&key, value) {
                    Some(choice) => out.insert(key, choice),
                    None => out.remove(&key),
                };
            }
            Line::Other => {}
        }
    }
    out
}

/// The file with these settings changed, `None` meaning back to its default.
/// Every other line stays exactly as it is.
pub fn change(text: &str, changes: &BTreeMap<String, Option<String>>) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut left = changes.clone();
    let mut out: Vec<String> = Vec::new();
    let mut section = String::new();
    // After the last line with something on it, of the section it's for.
    let mut ends: BTreeMap<String, usize> = BTreeMap::new();
    for text in text.lines() {
        match line(text.trim_start_matches('\u{feff}')) {
            Line::Section(name) => section = name.to_string(),
            Line::Entry(name, _, after) => {
                if let Some(key) = setting_at(&section, name)
                    && changes.contains_key(&key)
                {
                    // Once, in its own place. Any other copy goes.
                    if place(&key).0 == section
                        && let Some(Some(choice)) = left.remove(&key)
                    {
                        let after = if after.is_empty() {
                            String::new()
                        } else {
                            format!(" {after}")
                        };
                        out.push(format!("{name} = {}{after}", to_file(&key, &choice)));
                        ends.insert(section.clone(), out.len());
                    }
                    continue;
                }
            }
            Line::Other => {}
        }
        out.push(text.to_string());
        if !text.trim().is_empty() {
            ends.insert(section.clone(), out.len());
        }
    }
    for (key, choice) in left {
        let Some(choice) = choice else { continue };
        let (section, name) = place(&key);
        let entry = format!("{name} = {}", to_file(&key, &choice));
        if let Some(at) = ends.get(section).copied() {
            out.insert(at, entry);
            for end in ends.values_mut().filter(|end| **end >= at) {
                *end += 1;
            }
        } else {
            if out.last().is_some_and(|last| !last.trim().is_empty()) {
                out.push(String::new());
            }
            out.push(format!("[{section}]"));
            out.push(entry);
            ends.insert(section.to_string(), out.len());
        }
    }
    out.join(newline) + newline
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const LMB: &str = "\
# made by the launcher
[meta]
version = 1

[display]
resolution = \"match_monitor\"
frame_rate = 0 # no cap
hdr_paper_white = 203

[graphics]
upscaler = \"dlss\"
upscaler_mode = \"ultra-perf\"
vram_limit = '80'
tree_tessellation_enabled = true

[graphics.game]
shadow_quality = \"high\"

[controls.bindings]
frame_rate = \"F7\"
";

    fn changes(list: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
        list.iter()
            .map(|(k, v)| (k.to_string(), v.map(str::to_string)))
            .collect()
    }

    #[test]
    fn reads_the_game_settings_under_the_names_the_game_has_for_them() {
        let read = read(LMB);
        let want = [
            ("frame_rate", "unlimited"),
            ("hdr_game_nits", "203"),
            ("shadow_quality", "high"),
            ("tree_tessellation_enabled", "on"),
            ("upscaler", "dlss"),
            ("upscaler_mode", "ultra performance"),
            ("vram_limit", "80%"),
        ];
        let read: Vec<_> = read.iter().map(|(k, v)| (&k[..], &v[..])).collect();
        assert_eq!(read, want);
    }

    #[test]
    fn changes_only_the_lines_it_has_to() {
        let out = change(
            LMB,
            &changes(&[
                ("frame_rate", Some("60")),
                ("upscaler_mode", Some("performance")),
                ("shadow_quality", None),
                ("reflex", Some("boost")),
            ]),
        );
        let want = LMB
            .replace("frame_rate = 0 # no cap", "frame_rate = 60 # no cap")
            .replace("\"ultra-perf\"", "\"perf\"")
            .replace("shadow_quality = \"high\"\n", "")
            .replace(
                "tree_tessellation_enabled = true\n",
                "tree_tessellation_enabled = true\nreflex = \"boost\"\n",
            );
        assert_eq!(out, want);
        assert!(out.contains("frame_rate = \"F7\""), "a key binding");
    }

    #[test]
    fn what_it_writes_it_reads_back() {
        let all = [
            ("resolution", "2560x1440"),
            ("frame_rate", "unlimited"),
            ("frame_rate", "120"),
            ("hdr_peak_nits", "display"),
            ("hdr_game_nits", "200"),
            ("vram_limit", "75%"),
            ("vram_limit", "off"),
            ("upscaler_mode", "ultra quality"),
            ("rr_mode", "performance"),
            ("first_person", "off"),
            ("shadow_quality", "ultra"),
        ];
        for (key, choice) in all {
            for start in ["", LMB] {
                let out = change(start, &changes(&[(key, Some(choice))]));
                assert_eq!(read(&out)[key], choice, "{key} in {out}");
            }
        }
    }

    /// The game takes the one in its own section when there are two.
    #[test]
    fn a_second_copy_in_the_wrong_section_is_ignored_and_cleaned_up() {
        let text = "[graphics]\nreflex = \"on\"\n[graphics.game]\nreflex = \"off\"\n";
        assert_eq!(read(text)["reflex"], "on");
        let out = change(text, &changes(&[("reflex", Some("boost"))]));
        assert_eq!(out, "[graphics]\nreflex = \"boost\"\n[graphics.game]\n");
    }
}
