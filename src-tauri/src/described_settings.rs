//! A settings file that describes itself: Darner's `settings.ini`. Above each
//! setting is its name, what it does, the values it takes, and when a change
//! reaches the picture. So that file is the list of settings, and one Darner
//! adds to it is in VIceBench too:
//!
//! ```text
//! ; Upscaler. What upscales the picture.
//! ; Values: default, off, dlss, fsr. Takes effect at once. DARNER_UPSCALER wins over it.
//! upscaler = default
//! ```
//!
//! Since the descriptions are what the list is made of, a setting that goes back
//! to its default keeps its line, with `default` in it.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

use crate::registry_update::{ChoiceRecord, ParsedRegistry, SettingRecord, WhenRecord};

const DEFAULT: &str = "default";
const VALUES: &str = "Values: ";
const TAKES_EFFECT: &str = "Takes effect ";

/// What Darner's own menu changes in the file without describing it there, of
/// what matters most to a benchmark: its key, name, what it does, and values.
const UNDESCRIBED: &[(&str, &str, &str, &[&str])] = &[
    (
        "ray_tracing",
        "Ray tracing",
        "Ray-traced light, shadows and reflections. Off is much lighter on the graphics card.",
        &["off", "hardware"],
    ),
    (
        "ray_reconstruction",
        "Ray Reconstruction (DLSS)",
        "NVIDIA's own clean-up of ray-traced light and reflections. RTX cards only.",
        &["off", "on"],
    ),
];

/// The settings the file at `path` describes. None while there's no such file:
/// Darner makes it the first time the game starts.
pub fn registry(path: &Path) -> Arc<ParsedRegistry> {
    type Read = (PathBuf, Option<SystemTime>, u64, Arc<ParsedRegistry>);
    static LAST: Mutex<Option<Read>> = Mutex::new(None);
    let (changed, length) = std::fs::metadata(path)
        .map(|file| (file.modified().ok(), file.len()))
        .unwrap_or_default();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((of, when, long, registry)) = &*last
        && (of.as_path(), *when, *long) == (path, changed, length)
    {
        return registry.clone();
    }
    let registry = Arc::new(parse(&std::fs::read_to_string(path).unwrap_or_default()));
    *last = Some((path.to_path_buf(), changed, length, registry.clone()));
    registry
}

/// The settings `text` describes, in its order.
pub fn parse(text: &str) -> ParsedRegistry {
    let mut settings: Vec<SettingRecord> = Vec::new();
    let mut about: Vec<&str> = Vec::new();
    let mut page = "picture";
    for line in text.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if let Some(comment) = line.strip_prefix(';') {
            about.push(comment.trim());
            continue;
        }
        if line.starts_with('[') {
            page = if line.eq_ignore_ascii_case("[untested]") {
                "untested"
            } else {
                "picture"
            };
        } else if let Some((key, _)) = line.split_once('=')
            && let Some(setting) = described(key.trim(), &about, page)
            && settings.iter().all(|s| s.key != setting.key)
        {
            settings.push(setting);
        }
        about.clear();
    }
    if !settings.is_empty() {
        for (key, label, about, values) in UNDESCRIBED {
            if settings.iter().all(|s| s.key != *key) {
                let values = values.iter().map(|value| value.to_string()).collect();
                let mut setting = record(key, label, about, "picture", values);
                // Nothing says it's sooner.
                setting.when = WhenRecord::Start(String::new());
                settings.push(setting);
            }
        }
    }
    ParsedRegistry {
        settings,
        renamed_keys: Vec::new(),
    }
}

fn record(key: &str, label: &str, about: &str, page: &str, values: Vec<String>) -> SettingRecord {
    SettingRecord {
        key: key.to_string(),
        label: label.to_string(),
        about: about.to_string(),
        page: page.to_string(),
        target: "Field".to_string(),
        at_launch: false,
        upscaler_scale: false,
        choices: values
            .into_iter()
            .enumerate()
            .map(|(at, text)| ChoiceRecord {
                value: text.parse().unwrap_or(at as f64),
                text,
            })
            .collect(),
        when: WhenRecord::Now,
        env: None,
    }
}

/// One setting from the lines above it. `None` for one without a list of values,
/// like a folder's path.
fn described(key: &str, about: &[&str], page: &str) -> Option<SettingRecord> {
    let at = about.iter().position(|line| line.starts_with(VALUES))?;
    let what = about[..at].join(" ");
    let (label, what) = what.split_once(". ")?;
    let rest = about[at..].join(" ");
    let (values, effect) = rest
        .strip_prefix(VALUES)?
        .split_once(&format!(". {TAKES_EFFECT}"))?;
    let values = values_in(values)?;
    let mut setting = record(key, label, what, page, values);
    setting.when = match effect.strip_prefix("at once") {
        Some(more) if more.starts_with(':') => WhenRecord::Reset,
        Some(_) => WhenRecord::Now,
        None => WhenRecord::Start(
            effect
                .split_once(" (")
                .and_then(|(_, reason)| reason.split_once(')'))
                .map(|(reason, _)| reason.to_string())
                .unwrap_or_default(),
        ),
    };
    setting.env = effect
        .split_once(" wins")
        .and_then(|(before, _)| before.rsplit(' ').next())
        .map(str::to_string);
    Some(setting)
}

/// The values in "default, off, on", without the default, or in "default, 0 to 30".
fn values_in(list: &str) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for value in list.split(", ").map(str::trim) {
        if value == DEFAULT || value.starts_with("default (") {
            continue;
        }
        if let Some((from, to)) = value.split_once(" to ") {
            let (from, to): (i32, i32) = (from.parse().ok()?, to.parse().ok()?);
            if !(0..=200).contains(&to.checked_sub(from)?) {
                return None;
            }
            out.extend((from..=to).map(|n| n.to_string()));
        } else if value.starts_with("a ") {
            return None;
        } else {
            out.push(value.to_string());
        }
    }
    (!out.is_empty()).then_some(out)
}

/// `text` with `changes` made: a new value, or `None` for the default. All the
/// rest stays as it is.
pub fn change(text: &str, changes: &BTreeMap<String, Option<String>>) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut left: BTreeMap<&str, Option<&str>> = changes
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_deref()))
        .collect();
    let mut out: Vec<String> = Vec::new();
    // After the first section's last setting: where Darner adds its own.
    let mut end = None;
    let mut sections = 0;
    for line in text.lines() {
        let bare = line.trim_start_matches('\u{feff}').trim();
        if bare.starts_with('[') {
            sections += 1;
        }
        let key = (!bare.starts_with([';', '#', '[']))
            .then(|| bare.split_once('='))
            .flatten()
            .map(|(key, _)| key.trim());
        match key.and_then(|key| Some((key, changes.get(key)?))) {
            Some((key, value)) => {
                left.remove(key);
                let value = value.as_deref().unwrap_or(DEFAULT);
                out.push(format!("{key} = {value}"));
            }
            None => out.push(line.to_string()),
        }
        if key.is_some() && sections <= 1 {
            end = Some(out.len());
        }
    }
    let added = left
        .into_iter()
        .filter_map(|(key, value)| Some(format!("{key} = {}", value?)));
    let end = end.unwrap_or(out.len());
    out.splice(end..end, added);
    let mut text = out.join(newline);
    if !text.is_empty() {
        text.push_str(newline);
    }
    text
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const FILE: &str = "\
; This file is about settings, not one of them.

[picture]

; Resolution. The size it draws at.
; Values: default, 2560x1440, 1920x1080. Takes effect at the next start (it is picked once). DARNER_RESOLUTION wins over it.
resolution = 2560x1440

; Upscaler. What upscales the picture (off: nothing). More on it.
; Values: default, off, dlss, fsr. Takes effect at once: it starts drawing anew. DARNER_UPSCALER wins over it.
upscaler = default

; Gamma. How light it is.
; Values: default, 0 to 3. Takes effect at once.
gamma = default
ray_tracing = off

[untested]

; Far, trees.. How far trees are drawn.
; Values: default, 0.5, 1. Takes effect at once.
far_trees = default

[layer]

; Folder. Where things are kept.
; Values: default, a folder's path. Takes effect at the next start.
folder = default

; Keep things. For PCs with 64 GB
; or more.
; Values: default (off), off, on. Takes effect at the next start. DARNER_KEEP wins.
keep = default
";

    fn texts(setting: &SettingRecord) -> Vec<&str> {
        setting.choices.iter().map(|c| c.text.as_str()).collect()
    }

    #[test]
    fn the_file_is_the_list_of_settings() {
        let settings = parse(FILE).settings;
        let keys: Vec<&str> = settings.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "resolution",
                "upscaler",
                "gamma",
                "far_trees",
                "keep",
                "ray_tracing",
                "ray_reconstruction"
            ]
        );
        let of = |key: &str| settings.iter().find(|s| s.key == key).unwrap();
        let resolution = of("resolution");
        assert_eq!(resolution.label, "Resolution");
        assert_eq!(resolution.about, "The size it draws at.");
        assert_eq!(texts(resolution), ["2560x1440", "1920x1080"]);
        assert_eq!(
            resolution.when,
            WhenRecord::Start("it is picked once".into())
        );
        assert_eq!(resolution.env.as_deref(), Some("DARNER_RESOLUTION"));
        assert_eq!(of("upscaler").when, WhenRecord::Reset);
        assert_eq!(texts(of("gamma")), ["0", "1", "2", "3"]);
        assert_eq!(
            (of("gamma").when.clone(), &of("gamma").env),
            (WhenRecord::Now, &None)
        );
        assert_eq!(of("far_trees").label, "Far, trees.");
        assert_eq!(of("far_trees").page, "untested");
        assert_eq!(of("far_trees").choices[0].value, 0.5);
        assert_eq!(of("keep").about, "For PCs with 64 GB or more.");
        assert_eq!(texts(of("keep")), ["off", "on"]);
        assert_eq!(of("keep").env.as_deref(), Some("DARNER_KEEP"));
        assert!(parse("").settings.is_empty());
    }

    /// Only the changed lines are touched, and every description stays with its
    /// setting.
    #[test]
    fn a_change_leaves_the_rest_of_the_file_alone() {
        let changes = BTreeMap::from([
            ("resolution".to_string(), None),
            ("upscaler".to_string(), Some("dlss".to_string())),
            ("ray_reconstruction".to_string(), Some("on".to_string())),
            ("not_there".to_string(), None),
        ]);
        let expected = FILE
            .replace("resolution = 2560x1440", "resolution = default")
            .replace("upscaler = default", "upscaler = dlss")
            .replace(
                "ray_tracing = off\n",
                "ray_tracing = off\nray_reconstruction = on\n",
            );
        assert_eq!(change(FILE, &changes), expected);
        assert_eq!(change(FILE, &BTreeMap::new()), FILE);
        let windows = FILE.replace('\n', "\r\n");
        assert_eq!(change(&windows, &changes), expected.replace('\n', "\r\n"));
        assert_eq!(
            parse(&change(FILE, &changes)).settings,
            parse(FILE).settings
        );
    }

    #[test]
    fn a_new_file_is_read_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        assert!(registry(&path).settings.is_empty());
        std::fs::write(&path, FILE).unwrap();
        assert_eq!(registry(&path).settings.len(), 7);
    }
}
