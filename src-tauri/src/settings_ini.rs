//! Reads and writes the real `settings.ini` the game layer reads, using
//! the registry of options the layer itself ships — so this editor can
//! never write a key or value the layer wouldn't recognize.
//!
//! Every layer's registry — VODKA's, larp-more-better's, LARPCity's, or a
//! future layer's — is consumed the same way: through
//! [`crate::registry_update`]'s runtime [`ParsedRegistry`][pr] shape,
//! whether it comes from the vendored, manually-synced snapshot of that
//! layer's upstream `crates/larp-game/src/settings.rs` (see
//! [`LayerDescriptor::settings_source`][lds]) or from a fetched-and-applied
//! override (see [`registry_update::override_for`]) — [`active_registry`]
//! is the one lookup, cached per layer, that picks whichever is active. This
//! module then presents one layer-agnostic surface — [`SettingView`],
//! [`ini_settings`], [`launch_only_settings`], [`load`], [`save`] — over
//! that registry. The UI only ever sees the view types.
//!
//! [pr]: registry_update::ParsedRegistry
//! [lds]: crate::runner::LayerDescriptor::settings_source
//!
//! The file format: `key=value` lines, `;` or `#` start a comment (to end
//! of line), `[section]` lines are ignored (cosmetic only), and a key
//! that is absent simply means "use the layer's own default" — which is
//! why saving never writes a line for a setting left at Default, and
//! instead removes any existing line for it.
//!
//! LARPCity additionally renames some keys: a file still carrying an old
//! key loads under the current key, and saving drops the old line — the
//! same thing the layer itself does. Every layer's renamed pairs (empty for
//! the two that have none) live in its [`ParsedRegistry::renamed_keys`],
//! read the same way whether vendored or overridden.

use std::{
    collections::BTreeMap,
    path::Path,
    sync::{Arc, RwLock},
};

use anyhow::{Context, Result};

use crate::{
    described_settings, lmb_toml,
    registry_update::{self, ParsedRegistry, SettingRecord},
    run_record::{EffectiveSettings, NO_DEFAULT_TEXT, RegistryKind, RegistrySource},
    runner::LayerId,
    vendor::{larp_more_better_settings_registry, larp_settings_registry, settings_registry},
};

/// The menu page a setting is grouped under — the common surface of the
/// two vendored registries' own `Page` enums.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Picture,
    Untested,
}

/// When a changed value reaches the picture — the common surface of the
/// two vendored registries' own `When` enums.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum When {
    Now,
    Reset,
    Start(String),
}

/// One value offered: its text in the file and the menu, and the number
/// stored. Mirrors the registries' own `Choice`.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub text: String,
    pub value: f64,
}

/// One option, as the editor sees it: the fields it draws, lifted out of
/// whichever registry the active runner uses — the vendored snapshot, or a
/// runtime override applied from upstream (see [`crate::registry_update`]).
/// Owned strings throughout, because an override's records are owned.
#[derive(Clone, Debug)]
pub struct SettingView {
    pub key: String,
    pub label: String,
    pub about: String,
    pub page: Page,
    pub choices: Vec<Choice>,
    pub when: When,
    pub env: Option<String>,
}

/// Per-layer [`active_registry`] cache: parsing the vendored source (or
/// cloning an active override) is the only non-trivial work here, and
/// `commands.rs`'s `snapshot()` reads through it on every command dispatch
/// that returns `AppState` with an active runner — unbounded work paid on
/// almost every click for a result that changes only when the registry
/// override does. Keyed by the layer's descriptor id rather than a fixed
/// per-runner slot, so a newly registered layer costs no code change here;
/// invalidated by [`invalidate_ini_settings_cache`], called from
/// [`registry_update::set_overrides`] — the only thing this result depends
/// on besides the (immutable, process-lifetime) vendored registries.
static REGISTRY_CACHE: RwLock<BTreeMap<String, Arc<ParsedRegistry>>> = RwLock::new(BTreeMap::new());

// Test-only observation of the memoization: how many times `active_registry`
// has been served from the cache vs. recomputed, counted PER THREAD. Lets the
// cache regression test prove the hit/miss behavior WITHOUT seeding a sentinel
// into the shared static — seeding one would leak into every concurrently
// running test that reads the same layer's entry (libtest runs tests in
// parallel), which is exactly the flakiness this counter replaces.
// Thread-local, so a test's count reflects only ITS OWN calls — a concurrent
// test hitting the same entry can't perturb it. Zero cost in release builds.
#[cfg(test)]
thread_local! {
    static INI_SETTINGS_CACHE_HITS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Test-only: this thread's cache-hit count, for the cache regression test.
#[cfg(test)]
fn ini_settings_cache_hits() -> u64 {
    INI_SETTINGS_CACHE_HITS.with(|c| c.get())
}

/// Test-only: zero this thread's cache-hit count, for the cache regression
/// test's baseline.
#[cfg(test)]
fn reset_ini_settings_cache_hits() {
    INI_SETTINGS_CACHE_HITS.with(|c| c.set(0));
}

/// Drops every cached [`active_registry`] result. Call whenever the registry
/// override changes — [`registry_update::set_overrides`] does this for both
/// of its callers (the apply flow and the test-only vendored-registry pin).
pub fn invalidate_ini_settings_cache() {
    REGISTRY_CACHE
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

/// The registry in effect for `runner`: its active override when one is
/// set, its vendored baseline parsed fresh otherwise, or — for a runtime
/// layer that ships neither — an empty registry (see the `None if` arm
/// below). The one place that decides which of the three is live, read by
/// every function below. Memoized per layer (see [`REGISTRY_CACHE`]);
/// rebuilt only the first time a layer is asked for, or again after
/// [`invalidate_ini_settings_cache`].
fn active_registry(runner: LayerId) -> Arc<ParsedRegistry> {
    if runner.describes_its_settings() {
        // Kept there for as long as the file stays the same.
        let file = runner
            .resolve_settings_ini(Path::new(""))
            .unwrap_or_default();
        return described_settings::registry(&file);
    }
    let id = runner.descriptor().id;
    if let Some(cached) = REGISTRY_CACHE
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .cloned()
    {
        #[cfg(test)]
        INI_SETTINGS_CACHE_HITS.with(|c| c.set(c.get() + 1));
        return cached;
    }
    // Compute under the WRITE lock, re-checking the cache inside it: a
    // concurrent `set_overrides` (which clears the cache) could otherwise land
    // between the read-miss above and the insert below, and the stale computed
    // registry would then be inserted AFTER the invalidation cleared it —
    // leaving the editor showing a pre-apply registry until the next override
    // change. Holding the write lock across compute+insert makes the
    // insert-and-invalidate pair atomic: an invalidation that runs after this
    // insert clears the entry we just wrote (correct — it reflects the new
    // override), and one that runs before it can't resurrect a stale entry.
    // The compute is cheap (clone of a parsed registry or a vendored parse of
    // an immutable file), so the lock is held only briefly; the disk-write
    // discipline of `set_overrides` is untouched (it invalidates AFTER
    // dropping its own guard, so no lock-ordering cycle).
    let mut cache = REGISTRY_CACHE.write().unwrap_or_else(|e| e.into_inner());
    if let Some(cached) = cache.get(id).cloned() {
        #[cfg(test)]
        INI_SETTINGS_CACHE_HITS.with(|c| c.set(c.get() + 1));
        return cached;
    }
    let registry = match registry_update::override_for(runner) {
        Some(ovr) => ParsedRegistry {
            settings: ovr.settings.clone(),
            renamed_keys: ovr.renamed_keys.clone(),
        },
        // A runtime layer ships no vendored registry (`settings_source` is
        // empty by design — see crate::runtime_registry), so there is no
        // baseline to parse. An empty registry is the typed editor's
        // "nothing to bind to": ini_settings and launch_only_settings come
        // back empty, load skips every key, and save leaves every line's
        // content untouched. The settings surface falls back to raw editing
        // (commands::read_settings_raw / write_settings_raw), which is the
        // byte-for-byte path — the hybrid editor's fallback half.
        None if runner.descriptor().settings_source.is_empty() => ParsedRegistry {
            settings: Vec::new(),
            renamed_keys: Vec::new(),
        },
        None => registry_update::vendored_registry(runner)
            .unwrap_or_else(|e| panic!("vendored registry for {id:?} failed to parse: {e:#}")),
    };
    let arc = Arc::new(registry);
    cache.insert(id.to_string(), arc.clone());
    arc
}

/// Only the settings that live in `settings.ini` at all. VODKA excludes
/// the handful that are launch-time-only (Resolution, passed through
/// `LARP_RESOLUTION` instead of written into the file); larp-more-better
/// and LARPCity have no such exclusion — their own docs have people edit
/// `resolution` in `settings.ini` directly. The parser's `at_launch` is
/// derived purely from the setting's shape (any `Target::OutputSize` is
/// `at_launch: true`, the same for all three layers), so which side of
/// that split Resolution lands on is a per-layer fact, not a parser one —
/// [`crate::runner::LayerDescriptor::output_size_is_file_setting`] carries
/// it.
pub fn ini_settings(runner: LayerId) -> Vec<SettingView> {
    let keep_at_launch = runner.descriptor().output_size_is_file_setting;
    active_registry(runner)
        .settings
        .iter()
        .filter(|s| !s.at_launch || keep_at_launch)
        .map(record_view)
        .collect()
}

/// Settings the layer passes at launch instead of writing to the file
/// (VODKA's Resolution). Shown read-only in the editor with a note
/// pointing at the launcher; empty for larp-more-better and LARPCity,
/// which treat Resolution as a file setting instead (see
/// [`crate::runner::LayerDescriptor::output_size_is_file_setting`] and
/// [`ini_settings`], the other half of the same split).
pub fn launch_only_settings(runner: LayerId) -> Vec<SettingView> {
    let keep_at_launch = runner.descriptor().output_size_is_file_setting;
    active_registry(runner)
        .settings
        .iter()
        .filter(|s| s.at_launch && !keep_at_launch)
        .map(record_view)
        .collect()
}

/// Builds a view from a runtime override's record (see
/// [`crate::registry_update`]). The record's `page` is the parser's strict
/// "picture"/"untested"; anything else (a hand-edited override file) falls
/// back to Untested rather than failing the whole registry.
fn record_view(s: &SettingRecord) -> SettingView {
    SettingView {
        key: s.key.clone(),
        label: s.label.clone(),
        about: s.about.clone(),
        page: match s.page.as_str() {
            "picture" => Page::Picture,
            _ => Page::Untested,
        },
        choices: s
            .choices
            .iter()
            .map(|c| Choice {
                text: c.text.clone(),
                value: c.value,
            })
            .collect(),
        when: match &s.when {
            registry_update::WhenRecord::Now => When::Now,
            registry_update::WhenRecord::Reset => When::Reset,
            registry_update::WhenRecord::Start(reason) => When::Start(reason.clone()),
        },
        env: s.env.clone(),
    }
}

pub type Values = BTreeMap<String, String>;

fn parsed_entry(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with([';', '#', '[']) {
        return None;
    }
    let (key, value) = line.split_once('=')?;
    let value = value.split([';', '#']).next()?.trim();
    Some((key.trim(), value))
}

/// Whether a value means "no override" (the layer's own default): `default`
/// always does, and so does `auto` when the key's record is flagged
/// `upscaler_scale` (VODKA's profile-dependent upscaler default; every
/// other layer's records carry the flag `false`, so this is a no-op rule
/// for them rather than a per-layer branch). The flag comes from
/// [`active_registry`] either way — parsed from the vendored source or
/// carried on an applied override's records — so this needs no layer
/// identity at all.
fn is_default_value(runner: LayerId, key: &str, value: &str) -> bool {
    active_registry(runner)
        .settings
        .iter()
        .find(|s| s.key == key)
        .is_some_and(|s| {
            value.eq_ignore_ascii_case("default")
                || (s.upscaler_scale && value.eq_ignore_ascii_case("auto"))
        })
}

/// The current key a file's key resolves to: LARPCity renames some keys
/// (an old key still loads, under the current one); every other key — and
/// all of VODKA's and larp-more-better's — resolves to itself, since their
/// registries' `renamed_keys` are empty. The pairs come from
/// [`active_registry`] either way — vendored or overridden — so this needs
/// no layer identity either. Owned, because an override's pairs are owned.
fn resolved_key(runner: LayerId, key: &str) -> String {
    active_registry(runner)
        .renamed_keys
        .iter()
        .find(|(old, _)| old == key)
        .map(|(_, new)| new.clone())
        .unwrap_or_else(|| key.to_string())
}

/// The text of the choice `value` names, if it names one (case-insensitively
/// by text, or numerically within a hair), or `None` when it names none.
fn matched_choice<'a>(choices: &'a [Choice], value: &str) -> Option<&'a str> {
    choices
        .iter()
        .find(|choice| choice.text.eq_ignore_ascii_case(value))
        .or_else(|| {
            let number: f64 = value.parse().ok()?;
            choices
                .iter()
                .find(|choice| (choice.value - number).abs() < 1e-4)
        })
        .map(|c| c.text.as_str())
}

/// Reads whatever lines in the file match a known, non-launch-only
/// setting key with a value that setting actually offers. Unknown keys,
/// malformed lines, and launch-only keys are silently skipped — they are
/// either foreign/future content or none of this editor's business. A
/// LARPCity file still carrying a renamed (old) key loads under the
/// current key.
pub fn load(runner: LayerId, path: &Path) -> Result<Values> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Values::new()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    let settings = ini_settings(runner);
    let mut values = Values::new();
    let lmb = lmb_toml::is(path).then(|| lmb_toml::read(&text));
    let entries: Vec<(&str, &str)> = match &lmb {
        Some(lmb) => lmb.iter().map(|(k, v)| (&k[..], &v[..])).collect(),
        None => text
            .trim_start_matches('\u{feff}')
            .lines()
            .filter_map(parsed_entry)
            .collect(),
    };
    for (key, raw_value) in entries {
        let key = resolved_key(runner, key);
        let Some(setting) = settings.iter().find(|s| s.key == key) else {
            continue;
        };
        if is_default_value(runner, &key, raw_value) {
            continue; // Default: no override.
        }
        if let Some(resolved) = matched_choice(&setting.choices, raw_value) {
            values.insert(key, resolved.to_string());
        }
    }
    Ok(values)
}

/// Writes `values` back into the file at `path`, touching only the lines
/// for settings this editor manages. Every other line (foreign keys,
/// section headers, comments, blank lines) is preserved byte-for-byte and
/// in its original position. A setting present in `values` gets its line
/// updated in place if one already exists, or appended under a generated
/// `[ViceBench]` section if not. A managed setting absent from `values`
/// has its existing line removed when that line is at Default or names one
/// of the setting's choices (the user removed it — Reset to Default),
/// matching the engine's own rule that a missing key means "use the
/// default". A managed setting absent from `values` whose line names no
/// choice — an unrecognized/custom value the dropdowns can't represent —
/// is preserved byte-for-byte rather than destroyed (see [`load`], which
/// skips such values, so they never reach `values`).
///
/// For LARPCity, a line carrying a renamed (old) key is always dropped:
/// its value has been folded into the current key's line (see [`load`]),
/// which is exactly what the layer itself does when it re-saves.
pub fn save(runner: LayerId, path: &Path, values: &Values) -> Result<()> {
    let existing = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };

    let settings = ini_settings(runner);
    if lmb_toml::is(path) {
        // Of what's there, only what the editor can represent goes back to its
        // default when it isn't in `values`.
        let mut changes: std::collections::BTreeMap<String, Option<String>> = load(runner, path)?
            .into_keys()
            .map(|key| (key, None))
            .collect();
        changes.extend(values.iter().map(|(k, v)| (k.clone(), Some(v.clone()))));
        return write_raw(path, &lmb_toml::change(&existing, &changes));
    }
    if runner.describes_its_settings() {
        let mut changes: BTreeMap<String, Option<String>> = load(runner, path)?
            .into_keys()
            .map(|key| (key, None))
            .collect();
        changes.extend(values.iter().map(|(k, v)| (k.clone(), Some(v.clone()))));
        return write_raw(path, &described_settings::change(&existing, &changes));
    }
    let managed_keys: std::collections::HashSet<String> =
        settings.iter().map(|s| s.key.clone()).collect();
    let renamed_away: std::collections::HashSet<String> = active_registry(runner)
        .renamed_keys
        .iter()
        .map(|(old, _)| old.clone())
        .collect();
    let mut written: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut lines: Vec<String> = Vec::new();

    for line in existing.trim_start_matches('\u{feff}').lines() {
        match parsed_entry(line) {
            Some((key, _)) if renamed_away.contains(key) => {
                // A renamed-away key: dropped, its value lives under the
                // current key (handled below / appended if needed).
            }
            Some((key, raw_value)) if managed_keys.contains(key) => {
                if let Some(new_value) = values.get(key) {
                    if written.contains(key) {
                        // A hand-edited file can carry the same managed key
                        // on two lines; whichever the layer's own parser
                        // honors (first or last), leaving both around after
                        // a save just re-asserts the ambiguity. The first
                        // occurrence above already carries the new value —
                        // drop this duplicate instead of rewriting it too.
                    } else {
                        lines.push(format!("{key}={new_value}"));
                        written.insert(key.to_string());
                    }
                } else if is_default_value(runner, key, raw_value)
                    || settings
                        .iter()
                        .any(|s| s.key == key && matched_choice(&s.choices, raw_value).is_some())
                {
                    // At Default, or a value that names one of the setting's
                    // choices but is absent from `values` — i.e. the user
                    // removed it (Reset to Default). Drop the line; the engine
                    // treats a missing key as "use the default".
                } else {
                    // Not Default and names no choice: an unrecognized/custom
                    // value (a mod's setting, a future value) this editor's
                    // dropdowns can't represent. `load` skipped it, so it never
                    // reached `values` — dropping it here would silently destroy
                    // data the user never asked to change. Preserve it
                    // byte-for-byte instead.
                    lines.push(line.to_string());
                }
            }
            _ => lines.push(line.to_string()),
        }
    }

    let remaining: Vec<_> = values
        .iter()
        .filter(|(k, _)| !written.contains(k.as_str()))
        .collect();
    if !remaining.is_empty() {
        if !lines.is_empty() && !lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push("[ViceBench]".to_string());
        for (key, value) in remaining {
            lines.push(format!("{key}={value}"));
        }
    }

    write_ini(path, &lines)
}

/// Writes `lines` into the file at `path`, atomically: the content lands in a
/// sibling tmp first, then one rename moves it into place, so a crash
/// mid-write can never leave a half-written `settings.ini`. Shared by [`save`]
/// and [`apply_creator`], the two writers of this file.
fn write_ini(path: &Path, lines: &[String]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("ini.vicebench-tmp");
    std::fs::write(&tmp, lines.join("\r\n") + "\r\n")
        .with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

/// Reads the whole settings.ini file at `path` as raw text — the read half of
/// the raw editor for layers with no registry (see [`active_registry`]'s
/// empty arm and [`crate::runtime_registry`]). The text lands byte-for-byte
/// (a BOM included), so a read-then-write round trip never mutates the file.
/// A missing file reads as empty, matching [`load`]'s treatment of one.
pub fn read_raw(path: &Path) -> Result<String> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

/// Writes `text` into the file at `path`, atomically (same tmp+rename shape
/// as [`write_ini`]) — the write half of the raw editor. Unlike [`write_ini`],
/// which re-forms managed lines into CRLF, the text lands byte-for-byte: the
/// raw editor edits the file as-is, so re-forming here would rewrite the
/// user's content (their line endings, their comments, their unknown keys).
pub fn write_raw(path: &Path, text: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("ini.vicebench-tmp");
    std::fs::write(&tmp, text).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

/// Writes the creator's effective settings picture into the file at `path`,
/// so the layer resolves exactly those values for the run — the apply half
/// of the creator-settings feature (see [`crate::input_macro::CreatorSettings`],
/// and [`crate::settings_apply`] for how a run uses it).
///
/// Unlike [`save`], which edits the runner's own file and protects values the
/// editor can't represent, this reproduces one specific picture: every key in
/// `values` whose value is a literal gets that line written — updated in place
/// if one exists, appended under a generated `[ViceBench]` section if not —
/// and every key whose value is [`NO_DEFAULT_TEXT`] (the creator's file
/// carried nothing for it, so the layer's own default is in effect) has its
/// existing line dropped, so the runner's file resolves the same default for
/// the run. Lines for keys the creator's picture doesn't cover at all — a
/// registry key the creator's didn't have, foreign keys, comments, section
/// headers — are preserved byte-for-byte. A renamed-away (old) LARPCity key
/// is dropped, its value living under the current key exactly as [`load`]
/// folds it.
///
/// `values` is the creator's whole picture — what [`capture_effective`]
/// records — so launch-only settings (VODKA's Resolution) carry
/// [`NO_DEFAULT_TEXT`] and are never written: the layer passes them at
/// launch, not from the file. A file that doesn't exist yet is created.
pub fn apply_creator(runner: LayerId, path: &Path, values: &Values) -> Result<()> {
    let existing = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };

    if lmb_toml::is(path) {
        let changes = values
            .iter()
            .map(|(k, v)| (k.clone(), (v != NO_DEFAULT_TEXT).then(|| v.clone())))
            .collect();
        return write_raw(path, &lmb_toml::change(&existing, &changes));
    }
    if runner.describes_its_settings() {
        let changes = values
            .iter()
            .map(|(k, v)| (k.clone(), (v != NO_DEFAULT_TEXT).then(|| v.clone())))
            .collect();
        return write_raw(path, &described_settings::change(&existing, &changes));
    }
    let renamed_away: std::collections::HashSet<String> = active_registry(runner)
        .renamed_keys
        .iter()
        .map(|(old, _)| old.clone())
        .collect();

    let mut written: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut lines: Vec<String> = Vec::new();

    for line in existing.trim_start_matches('\u{feff}').lines() {
        match parsed_entry(line) {
            Some((key, _)) if renamed_away.contains(key) => {
                // A renamed-away key: dropped, its value lives under the
                // current key (handled below / appended if needed).
            }
            Some((key, _)) if values.contains_key(key) => {
                let value = &values[key];
                if value == NO_DEFAULT_TEXT {
                    // The creator's file carried nothing for this key — the
                    // layer's own default is in effect. Drop the runner's
                    // line so the run resolves the same default, whether it
                    // names a choice or a custom value.
                } else if written.contains(key) {
                    // A duplicate line for the same key: the first carries
                    // the value; drop this one rather than re-asserting the
                    // ambiguity (see [`save`]).
                } else {
                    lines.push(format!("{key}={value}"));
                    written.insert(key.to_string());
                }
            }
            _ => lines.push(line.to_string()),
        }
    }

    let remaining: Vec<_> = values
        .iter()
        .filter(|(k, v)| !written.contains(k.as_str()) && v.as_str() != NO_DEFAULT_TEXT)
        .collect();
    if !remaining.is_empty() {
        if !lines.is_empty() && !lines.last().is_some_and(|l| l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push("[ViceBench]".to_string());
        for (key, value) in remaining {
            lines.push(format!("{key}={value}"));
        }
    }

    write_ini(path, &lines)
}

/// Captures the settings in effect for one run, for reproducibility: every
/// registry setting (file + launch-only) resolved to the value the layer
/// would actually use at launch. Unlike [`load`], this does not filter
/// Default values or match choices — it records the file's literal state
/// (a value at Default or a custom one is kept verbatim), or the registry's
/// own default when the file carries nothing for the key, so a run record
/// pins the exact settings regardless of how they were set.
///
/// `ini_path` is the resolved `settings.ini` for the runner. It may be
/// `None` (nothing resolved) or point at a file that doesn't exist yet —
/// then every value is the registry's default and the path still says where
/// it would live. `runner_root` is the runner's install folder, recorded for
/// context. Returns `Err` only when the file exists but can't be read; a
/// missing file is not an error.
pub fn capture_effective(
    runner: LayerId,
    ini_path: Option<&Path>,
    runner_root: Option<&Path>,
) -> Result<EffectiveSettings> {
    // One lookup: the override decides both the provenance and how the
    // values resolve. `None` keeps the vendored registry in effect.
    let ovr = registry_update::override_for(runner);
    let registry = match &ovr {
        Some(ovr) => RegistrySource {
            kind: RegistryKind::Override,
            source_url: Some(ovr.source_url.clone()),
            fetched_at: Some(ovr.fetched_at.clone()),
        },
        None => RegistrySource {
            kind: RegistryKind::Vendored,
            source_url: None,
            fetched_at: None,
        },
    };
    let raw = read_raw_settings(runner, ini_path)?;
    let values = resolve_effective_values(runner, &raw, ovr.as_deref());
    Ok(EffectiveSettings {
        values,
        settings_ini_path: ini_path.map(|p| p.display().to_string()),
        runner_root: runner_root.map(|p| p.display().to_string()),
        registry,
    })
}

/// The file's literal state: resolved key -> raw text, last line wins.
/// LARPCity's renamed (old) keys fold into the current key here, exactly
/// as [`load`] does. A missing file yields an empty map (not an error); a
/// file that exists but can't be read is an error.
fn read_raw_settings(runner: LayerId, ini_path: Option<&Path>) -> Result<BTreeMap<String, String>> {
    let mut raw: BTreeMap<String, String> = BTreeMap::new();
    if let Some(path) = ini_path {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        if lmb_toml::is(path) {
            return Ok(lmb_toml::read(&text));
        }
        for (key, value) in text
            .trim_start_matches('\u{feff}')
            .lines()
            .filter_map(parsed_entry)
        {
            raw.insert(resolved_key(runner, key), value.to_string());
        }
    }
    Ok(raw)
}

/// A key's layer-specific default text from the TYPED vendored registry —
/// the one piece of information the parsed/override [`SettingRecord`] shape
/// doesn't carry at all (it has no default-value field; see
/// [`registry_update::SettingRecord`]), so only the no-override path can
/// show it — under an override, every absent key is [`NO_DEFAULT_TEXT`]
/// regardless (see [`resolve_effective_values`]). Keyed on the descriptor's
/// bare id rather than layer identity, so a layer with no typed registry of
/// its own (a future one, or any built-in once its typed registry is
/// retired) falls through to `None` — the same "(layer default)" an
/// override shows — rather than failing to compile.
fn vendored_default_for(runner: LayerId, key: &str) -> Option<&'static str> {
    match runner.descriptor().id {
        "vodka" => settings_registry::SETTINGS
            .iter()
            .find(|s| s.key == key)
            .and_then(|s| s.target.layer_default()),
        "larpmorebetter" => larp_more_better_settings_registry::SETTINGS
            .iter()
            .find(|s| s.key == key)
            .and_then(|s| s.target.layer_default()),
        "larpcity" => larp_settings_registry::SETTINGS
            .iter()
            .find(|s| s.key == key)
            .and_then(|s| s.target.layer_default()),
        _ => None,
    }
}

/// Resolves every registry setting to its effective value — pure, no I/O,
/// no global state, so tests can drive both branches directly. With an
/// override, the override's records are the registry: a key the file doesn't
/// set is [`NO_DEFAULT_TEXT`], since override records carry no default text.
/// Launch-only settings (VODKA only) are never read from the file — the
/// launcher passes them, and `launch_summary` carries what was passed; every
/// other layer's records are never `at_launch`, so the check is a no-op for
/// them rather than a per-layer branch. Without an override, the vendored
/// registry supplies each setting's default via [`vendored_default_for`].
fn resolve_effective_values(
    runner: LayerId,
    raw: &BTreeMap<String, String>,
    ovr: Option<&registry_update::RunnerOverride>,
) -> BTreeMap<String, String> {
    let mut values: BTreeMap<String, String> = BTreeMap::new();
    let settings: Vec<SettingRecord> = match ovr {
        Some(ovr) => ovr.settings.clone(),
        None if runner.describes_its_settings() => active_registry(runner).settings.clone(),
        None => registry_update::vendored_registry(runner)
            .map(|r| r.settings)
            .unwrap_or_default(),
    };
    for s in &settings {
        let value = if s.at_launch {
            NO_DEFAULT_TEXT.to_string()
        } else {
            raw.get(&s.key).cloned().unwrap_or_else(|| match ovr {
                Some(_) => NO_DEFAULT_TEXT.to_string(),
                None => vendored_default_for(runner, &s.key)
                    .unwrap_or(NO_DEFAULT_TEXT)
                    .to_string(),
            })
        };
        values.insert(s.key.clone(), value);
    }
    values
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// The built-in layers whose settings VIceBench has a list of.
    fn with_settings() -> impl Iterator<Item = LayerId> {
        LayerId::ALL
            .into_iter()
            .filter(|layer| !layer.descriptor().settings_source.is_empty())
    }

    use serde::Serialize;

    #[test]
    fn vodka_round_trips_through_a_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        std::fs::write(
            &path,
            "; a user comment\n[Settings]\nhdr=on\nunknown_future_key=7\n",
        )
        .unwrap();

        let mut values = load(LayerId::VODKA, &path).unwrap();
        assert_eq!(values.get("hdr").map(String::as_str), Some("on"));

        values.insert("display_mode".into(), "windowed".into());
        values.remove("hdr");
        save(LayerId::VODKA, &path, &values).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("; a user comment"));
        assert!(text.contains("unknown_future_key=7"));
        assert!(!text.contains("hdr="));
        assert!(text.contains("display_mode=windowed"));
    }

    /// A hand-edited file can carry the same managed key on two lines
    /// (a stray duplicate from a bad merge, a mod, manual editing). `save`
    /// must collapse that to one line with the new value -- rewriting both
    /// occurrences re-asserts the exact ambiguity a managed key is supposed
    /// to resolve, and some engines honor whichever one they parse last.
    #[test]
    fn save_collapses_a_duplicate_managed_key_to_one_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        std::fs::write(&path, "[Settings]\nhdr=on\nhdr=off\n").unwrap();

        let mut values = load(LayerId::VODKA, &path).unwrap();
        values.insert("hdr".into(), "on".into());
        save(LayerId::VODKA, &path, &values).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        let hdr_lines: Vec<&str> = text.lines().filter(|l| l.starts_with("hdr=")).collect();
        assert_eq!(
            hdr_lines.len(),
            1,
            "expected exactly one hdr= line, got: {text:?}"
        );
        assert_eq!(hdr_lines[0], "hdr=on");
    }

    #[test]
    fn larp_city_round_trips_through_a_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        std::fs::write(
            &path,
            "; a user comment\n[Settings]\nhdr=on\nunknown_future_key=7\n",
        )
        .unwrap();

        let mut values = load(LayerId::LARP_CITY, &path).unwrap();
        assert_eq!(values.get("hdr").map(String::as_str), Some("on"));

        values.insert("frame_rate".into(), "30".into());
        values.remove("hdr");
        save(LayerId::LARP_CITY, &path, &values).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("; a user comment"));
        assert!(text.contains("unknown_future_key=7"));
        assert!(!text.contains("hdr="));
        assert!(text.contains("frame_rate=30"));
    }

    #[test]
    fn larp_city_renamed_keys_load_under_the_current_key_and_save_drops_the_old_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        // `lod_scale` is a renamed-away key; its current key is
        // `object_detail_distance`.
        std::fs::write(&path, "lod_scale=0.5\n").unwrap();

        let values = load(LayerId::LARP_CITY, &path).unwrap();
        assert_eq!(
            values.get("object_detail_distance").map(String::as_str),
            Some("0.5")
        );

        save(LayerId::LARP_CITY, &path, &values).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("lod_scale="));
        assert!(text.contains("object_detail_distance=0.5"));
    }

    #[test]
    fn a_value_that_names_no_choice_is_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        std::fs::write(&path, "hdr=on\nnot_a_real_choice=banana\n").unwrap();

        let values = load(LayerId::VODKA, &path).unwrap();
        assert_eq!(values.len(), 1);
        assert!(values.contains_key("hdr"));
    }

    #[test]
    fn an_unrecognized_value_on_a_managed_key_survives_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        // `hdr` is a managed setting whose choices are only "off"/"on";
        // "banana" names neither, so `load` skips it and it never reaches
        // `values` — exactly the custom/mod value M4 is about.
        std::fs::write(&path, "hdr=banana\n").unwrap();

        let values = load(LayerId::VODKA, &path).unwrap();
        assert!(values.is_empty(), "an unrecognized value must not load");

        // Saving without touching `hdr` must preserve the custom value: the
        // editor can't represent it in its dropdowns, so dropping it would
        // silently destroy data the user never asked to change.
        save(LayerId::VODKA, &path, &values).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.lines().any(|l| l.trim() == "hdr=banana"),
            "unrecognized value must be preserved, got {text:?}"
        );
    }

    // ── apply_creator (the creator-settings apply half) ──────────────────
    //
    // `apply_creator` reproduces one specific settings picture — the scene
    // creator's — into a file: literal values get their line written,
    // `NO_DEFAULT_TEXT` keys have their line dropped (the creator's file
    // carried nothing for them, so the layer's own default is in effect),
    // and everything the picture doesn't cover is preserved byte-for-byte.

    #[test]
    fn apply_creator_writes_literals_in_place_drops_no_default_lines_and_preserves_foreign_content()
    {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        std::fs::write(
            &path,
            "; a user comment\r\n[Settings]\r\nhdr=off\r\nresolution=1920x1080\r\nunknown_future_key=7\r\n",
        )
        .unwrap();

        let mut values = Values::new();
        values.insert("hdr".into(), "on".into());
        values.insert("display_mode".into(), "windowed".into());
        // Launch-only in the creator's picture: the layer passes it at
        // launch, never from the file.
        values.insert("resolution".into(), NO_DEFAULT_TEXT.to_string());

        apply_creator(LayerId::VODKA, &path, &values).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("; a user comment"));
        assert!(text.contains("[Settings]"));
        assert!(text.contains("unknown_future_key=7"));
        assert!(text.contains("hdr=on"));
        assert!(!text.contains("hdr=off"));
        assert!(
            !text.contains("resolution="),
            "a no-default (launch-only) key's line must be dropped, got {text:?}"
        );
        // display_mode wasn't in the file: appended under the generated section.
        assert!(text.contains("[ViceBench]\r\ndisplay_mode=windowed"));
    }

    #[test]
    fn apply_creator_creates_a_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini"); // never created

        let mut values = Values::new();
        values.insert("hdr".into(), "on".into());

        apply_creator(LayerId::VODKA, &path, &values).unwrap();

        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[ViceBench]\r\nhdr=on\r\n"
        );
    }

    #[test]
    fn apply_creator_drops_a_renamed_away_key_for_larp_city() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        std::fs::write(&path, "lod_scale=0.5\r\n").unwrap();

        // The creator's picture folds the old key under the current one
        // (exactly as `load`/`capture_effective` do).
        let mut values = Values::new();
        values.insert("object_detail_distance".into(), "0.5".into());

        apply_creator(LayerId::LARP_CITY, &path, &values).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("lod_scale="));
        assert!(text.contains("object_detail_distance=0.5"));
    }

    #[test]
    fn applying_the_creator_picture_reproduces_it_exactly() {
        // The round-trip the feature rests on: capture a file's picture,
        // apply it into a file, capture again — the second picture must be
        // the first, or the run wouldn't resolve what the creator ran. Driven
        // through the pure resolution helpers (no process-global override
        // store), the same path `capture_effective` takes with the vendored
        // registry.
        for runner in with_settings() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.ini");
            std::fs::write(
                &path,
                "; a user comment\r\nhdr=on\r\nframe_rate=30\r\nlod_scale=0.5\r\nunknown_future_key=7\r\n",
            )
            .unwrap();

            let first = resolve_effective_values(
                runner,
                &read_raw_settings(runner, Some(&path)).unwrap(),
                None,
            );
            apply_creator(runner, &path, &first).unwrap();
            let second = resolve_effective_values(
                runner,
                &read_raw_settings(runner, Some(&path)).unwrap(),
                None,
            );

            assert_eq!(
                first, second,
                "{runner:?}: applying the creator's picture must reproduce it exactly"
            );
        }
    }

    // ── Effective-settings capture (reproducibility) ─────────────────────
    //
    // `capture_effective` splits into two pure helpers so the resolution
    // logic can be tested without touching the process-global override
    // store (which `ini_settings`/`load` also consult). These drive both
    // branches directly.

    fn override_record(key: &str, at_launch: bool) -> registry_update::SettingRecord {
        registry_update::SettingRecord {
            key: key.to_string(),
            label: key.to_string(),
            about: String::new(),
            page: "picture".to_string(),
            target: "Field".to_string(),
            at_launch,
            upscaler_scale: false,
            choices: vec![],
            when: registry_update::WhenRecord::Now,
            env: None,
        }
    }

    #[test]
    fn read_raw_settings_keeps_the_literal_file_state_last_line_wins() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        // BOM stripped; duplicate key -> last line wins; a foreign key is
        // kept (registry filtering happens later, in resolution).
        std::fs::write(
            &path,
            "\u{feff}[Settings]\nhdr=on\nhdr=off\nnot_a_setting=banana\n",
        )
        .unwrap();

        let raw = read_raw_settings(LayerId::VODKA, Some(&path)).unwrap();
        assert_eq!(raw.get("hdr").map(String::as_str), Some("off"));
        assert_eq!(raw.get("not_a_setting").map(String::as_str), Some("banana"));
    }

    #[test]
    fn read_raw_settings_folds_larp_city_renamed_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        std::fs::write(&path, "lod_scale=0.5\n").unwrap();

        let raw = read_raw_settings(LayerId::LARP_CITY, Some(&path)).unwrap();
        assert_eq!(
            raw.get("object_detail_distance").map(String::as_str),
            Some("0.5")
        );
        assert!(!raw.contains_key("lod_scale"));
    }

    #[test]
    fn read_raw_settings_treats_a_missing_file_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini"); // never created
        assert!(
            read_raw_settings(LayerId::VODKA, Some(&path))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn effective_values_keep_file_text_verbatim_and_fill_registry_defaults() {
        let mut raw: BTreeMap<String, String> = BTreeMap::new();
        // A custom value that names no choice is kept verbatim (unlike
        // `load`, which skips it).
        raw.insert("hdr".into(), "banana".into());
        raw.insert("display_mode".into(), "windowed".into());

        let values = resolve_effective_values(LayerId::VODKA, &raw, None);

        assert_eq!(values.get("hdr").map(String::as_str), Some("banana"));
        assert_eq!(
            values.get("display_mode").map(String::as_str),
            Some("windowed")
        );
        // An absent key with a registry default falls back to that default.
        assert_eq!(values.get("reflex").map(String::as_str), Some("on"));
        // A Field target has no single default -> "(layer default)".
        assert_eq!(
            values.get("hdr_peak_brightness").map(String::as_str),
            Some(NO_DEFAULT_TEXT)
        );
    }

    #[test]
    fn effective_values_mark_launch_only_settings_as_layer_default() {
        let mut raw: BTreeMap<String, String> = BTreeMap::new();
        // Resolution is launch-only (VODKA OutputSize): never read from the
        // file, even when the file carries it.
        raw.insert("resolution".into(), "1920x1080".into());

        let values = resolve_effective_values(LayerId::VODKA, &raw, None);
        assert_eq!(
            values.get("resolution").map(String::as_str),
            Some(NO_DEFAULT_TEXT)
        );
    }

    #[test]
    fn effective_values_under_an_override_use_layer_default_for_absent_keys() {
        let ovr = registry_update::RunnerOverride {
            source_url: "https://example.invalid/x.rs".to_string(),
            fetched_at: "2026-12-19T00:00:00+00:00".to_string(),
            settings: vec![
                override_record("hdr", false),
                override_record("resolution", true),
            ],
            renamed_keys: vec![],
        };
        let mut raw: BTreeMap<String, String> = BTreeMap::new();
        raw.insert("hdr".into(), "on".into());

        let values = resolve_effective_values(LayerId::VODKA, &raw, Some(&ovr));
        assert_eq!(values.len(), 2);
        assert_eq!(values.get("hdr").map(String::as_str), Some("on"));
        // An absent key under an override -> "(layer default)" (override
        // records carry no default text); resolution is launch-only -> same.
        assert_eq!(
            values.get("resolution").map(String::as_str),
            Some(NO_DEFAULT_TEXT)
        );
    }

    #[test]
    fn capture_effective_records_the_paths_without_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("game");
        // No ini path resolved; the runner root is recorded for context. The
        // values depend on the active registry, so only the deterministic
        // path/root assembly is asserted here.
        let captured = capture_effective(LayerId::VODKA, None, Some(&root)).unwrap();
        assert_eq!(captured.settings_ini_path, None);
        assert_eq!(
            captured.runner_root.as_deref(),
            Some(root.to_str().unwrap())
        );
    }

    // ── ini_settings cache ────────────────────────────────────────────────

    /// Regression for `ini_settings`'s per-runner memoization, proven with a
    /// test-only, thread-local cache-hit counter (see
    /// [`INI_SETTINGS_CACHE_HITS`]) rather than by seeding a sentinel into the
    /// shared static: a sentinel would leak into every concurrently running
    /// test that reads the same runner slot — libtest runs tests in parallel,
    /// so the seed-then-restore window is a real race, not a theoretical one.
    /// The counter is thread-local, so a concurrent test hitting the same slot
    /// can't perturb THIS thread's count — but the cache itself is shared, so a
    /// concurrent test can repopulate the VODKA entry between this test's
    /// invalidate and its recompute, making the recompute observe a hit it
    /// "shouldn't" see. The hit-count assertions below therefore run inside a
    /// bounded retry loop: each attempt re-invalidates and re-primes from a
    /// cold slot, and an attempt that observes a concurrent repopulation (a hit
    /// where a miss was required) is retried rather than failing. The content
    /// assertions are race-free and checked on every attempt. In practice the
    /// race window is a few instructions wide, so the first attempt almost
    /// always lands; the loop only exists to make the test deterministic under
    /// full parallel load instead of flaky.
    ///
    /// Proves: a second call for the same runner is served from the cache
    /// (hit count climbs, no recompute), and after
    /// `invalidate_ini_settings_cache` the next call recomputes the real
    /// registry (hit count does not climb for that call).
    #[test]
    fn ini_settings_reads_from_the_cache_then_refreshes_after_invalidate() {
        // Bounded retries: a concurrent test repopulating the shared cache
        // between our invalidate and recompute makes the hit-count assertion
        // observe a spurious hit; retry from a cold slot until we get a clean
        // run. The content assertions hold on every attempt.
        for _attempt in 1..=25 {
            // Start from a guaranteed-cold slot: another test on this thread (or
            // an earlier one) may have already warmed the Vodka slot, which
            // would make the "priming" call below a cache HIT instead of the
            // miss it must be.
            invalidate_ini_settings_cache();
            reset_ini_settings_cache_hits();
            // Prime the slot with a real recompute (a miss).
            let first = ini_settings(LayerId::VODKA);
            assert!(
                first.len() > 1,
                "the real Vodka registry has more than one setting"
            );
            if ini_settings_cache_hits() != 0 {
                // A concurrent test repopulated the slot between our invalidate
                // and our prime call — retry from cold.
                continue;
            }

            // A second call is served from the cache: same content, hit count up.
            let cached = ini_settings(LayerId::VODKA);
            assert_eq!(
                cached.iter().map(|s| &s.key).collect::<Vec<_>>(),
                first.iter().map(|s| &s.key).collect::<Vec<_>>(),
                "a cached call must return the memoized value"
            );
            if ini_settings_cache_hits() != 1 {
                // The cached call didn't register as the single expected hit —
                // retry.
                continue;
            }

            invalidate_ini_settings_cache();
            let fresh = ini_settings(LayerId::VODKA);
            // The recomputed registry must match the first read — race-free.
            assert_eq!(
                fresh.iter().map(|s| &s.key).collect::<Vec<_>>(),
                first.iter().map(|s| &s.key).collect::<Vec<_>>(),
                "the recomputed registry must match the first read"
            );
            if ini_settings_cache_hits() == 1 {
                // Clean run: the recompute did not hit the cache. Done.
                return;
            }
            // A concurrent test repopulated the slot between our invalidate and
            // recompute — retry.
        }
        panic!(
            "the cache regression test never observed a clean run in 25 attempts — \
             a concurrent test is repopulating the shared registry cache too aggressively"
        );
    }

    // ── Dropdown → settings.ini end-to-end verification ──────────────────
    //
    // The Game-settings tab renders one themed dropdown per setting whose
    // option values are the RAW `Choice.text`; picking one stages that text via
    // `set_setting_pending`, and "Save settings.ini" writes the pending map.
    // These tests mirror that exact flow for every setting × every choice on
    // all three runners, proving the written file carries the raw token (never
    // the numeric `Choice.value`) and reads back unchanged.

    /// Every choice of every setting must be dropdown-safe: non-empty, unique
    /// within its setting, and free of characters that would break an ini line.
    fn assert_registry_is_dropdown_safe(runner: LayerId) {
        for s in ini_settings(runner) {
            assert!(!s.choices.is_empty(), "{} ships no choices", s.key);
            let mut seen = std::collections::HashSet::new();
            for c in &s.choices {
                assert!(!c.text.is_empty(), "{} has an empty choice text", s.key);
                assert!(
                    seen.insert(c.text.as_str()),
                    "{} has duplicate choice text {:?}",
                    s.key,
                    c.text
                );
                assert!(
                    !c.text.contains(['=', ';', '#', '\n', '\r']),
                    "{} choice {:?} would corrupt the ini line",
                    s.key,
                    c.text
                );
            }
        }
    }

    /// A choice the engine does NOT treat as Default, so `load` keeps it.
    fn non_default_choice(runner: LayerId, s: &SettingView) -> Option<&str> {
        s.choices
            .iter()
            .find(|c| !is_default_value(runner, &s.key, &c.text))
            .map(|c| c.text.as_str())
    }

    /// Stage one choice's raw text (exactly what the dropdown sends), save, and
    /// assert the file carries `key=text` — and, when the numeric value renders
    /// differently, does NOT carry the value. Then `load` must read it back.
    fn assert_choice_writes_raw_text(runner: LayerId, path: &Path, key: &str, choice: &Choice) {
        std::fs::write(path, "").unwrap();
        let mut pending = Values::new();
        pending.insert(key.to_string(), choice.text.to_string());
        save(runner, path, &pending).unwrap();

        let text = std::fs::read_to_string(path).unwrap();
        // Compare whole trimmed lines, not substrings: a value like `1` is a
        // prefix of `100%`, so a substring check would false-alarm.
        let has_line = |want: &str| text.lines().any(|l| l.trim() == want);
        let text_line = format!("{key}={}", choice.text);
        assert!(
            has_line(&text_line),
            "{}: expected exact line `{text_line}` in file, got {text:?}",
            runner.display_name()
        );

        // Guard the text-vs-value bug: if the numeric value renders as a
        // different string, the file must not carry that value as its own line.
        let value_line = format!("{key}={}", choice.value);
        if value_line != text_line {
            assert!(
                !has_line(&value_line),
                "{}: wrote numeric value `{value_line}` instead of raw text `{text_line}`",
                runner.display_name()
            );
        }

        // Round-trip: the app must read the same raw token back.
        let loaded = load(runner, path).unwrap();
        assert_eq!(
            loaded.get(key).map(String::as_str),
            Some(choice.text.as_str()),
            "{}: load returned {:?}, expected {:?}",
            runner.display_name(),
            loaded.get(key),
            choice.text
        );
    }

    #[test]
    fn every_dropdown_choice_writes_its_raw_text_to_the_file() {
        for runner in with_settings() {
            assert_registry_is_dropdown_safe(runner);
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.ini");
            for s in ini_settings(runner) {
                for c in &s.choices {
                    assert_choice_writes_raw_text(runner, &path, &s.key, c);
                }
            }
        }
    }

    #[test]
    fn choosing_default_writes_no_line_for_that_setting() {
        for runner in with_settings() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.ini");
            for s in ini_settings(runner) {
                // An empty token removes the key from the pending map, so save
                // must leave no line for it (the engine reads a missing key as
                // "use the default").
                std::fs::write(&path, "").unwrap();
                save(runner, &path, &Values::new()).unwrap();
                let text = std::fs::read_to_string(&path).unwrap();
                assert!(
                    !text.contains(&format!("{}=", s.key)),
                    "{}: Default wrote a line for {}, got {text:?}",
                    runner.display_name(),
                    s.key
                );
            }
        }
    }

    #[test]
    fn editing_one_dropdown_preserves_the_rest_of_the_initial_file() {
        // The "initial file" scenario: a settings.ini the game already wrote,
        // with comments, a foreign key, and two existing settings. Change one
        // dropdown and save; the change lands, the others and the foreign
        // content survive byte-for-byte.
        for runner in with_settings() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.ini");
            let settings = ini_settings(runner);

            // A choice the engine does NOT treat as Default, so `load` keeps it.
            // `a` needs two choices so a real change is possible; `b` just needs
            // a non-default choice to sit untouched in the file.
            let a = settings
                .iter()
                .find(|s| non_default_choice(runner, s).is_some() && s.choices.len() >= 2)
                .expect("need a setting with a non-default choice and 2+ options");
            let b = settings
                .iter()
                .find(|s| s.key != a.key && non_default_choice(runner, s).is_some())
                .expect("need two such settings");
            let a_text = non_default_choice(runner, a).unwrap();
            let b_text = non_default_choice(runner, b).unwrap();

            std::fs::write(
                &path,
                format!(
                    "; user comment\r\n[Settings]\r\n{}={}\r\n{}={}\r\nsome_future_key=42\r\n",
                    a.key, a_text, b.key, b_text
                ),
            )
            .unwrap();

            // Load the initial file (what the app does on open), then stage a
            // change to `a` only — exactly one dropdown picking a new option.
            let mut pending = load(runner, &path).unwrap();
            assert_eq!(pending.get(&a.key).map(String::as_str), Some(a_text));
            assert_eq!(pending.get(&b.key).map(String::as_str), Some(b_text));
            let new_a = a
                .choices
                .iter()
                .find(|c| c.text != a_text)
                .map(|c| c.text.clone())
                .expect("`a` has 2+ choices, so a different one exists");
            pending.insert(a.key.clone(), new_a.clone());
            save(runner, &path, &pending).unwrap();

            let text = std::fs::read_to_string(&path).unwrap();
            // Whole trimmed lines, not substrings (a value can be a prefix of
            // another, e.g. `1` inside `100%`).
            let has_line = |want: &str| text.lines().any(|l| l.trim() == want);
            assert!(
                has_line(&format!("{}={}", a.key, new_a)),
                "{}: changed {} not applied, got {text:?}",
                runner.display_name(),
                a.key
            );
            assert!(
                has_line(&format!("{}={}", b.key, b_text)),
                "{}: untouched {} lost, got {text:?}",
                runner.display_name(),
                b.key
            );
            assert!(
                has_line("; user comment") && has_line("some_future_key=42"),
                "{}: foreign content lost, got {text:?}",
                runner.display_name()
            );
            assert!(
                !has_line(&format!("{}={}", a.key, a_text)),
                "{}: stale {} value survived, got {text:?}",
                runner.display_name(),
                a.key
            );
        }
    }

    // ── Registry snapshot fixture ────────────────────────────────────────
    //
    // frontend/src/test-vectors/registry-snapshot.json pins the three
    // registries' runner-agnostic view (key/label/about per row, split into
    // the ini and launch-only rows) plus the runner options, for the demo
    // parity suite (frontend/src/demo-parity.test.ts). The guard below runs
    // in every `cargo test` and fails on any drift; the ignored writer
    // regenerates the file deliberately:
    //   cargo test write_registry_snapshot_fixture -- --ignored

    /// The snapshot's `$comment` — regenerated text, never hand-edited.
    const SNAPSHOT_COMMENT: &str = "Generated from the Rust registries — regenerate via \
        'cargo test write_registry_snapshot_fixture -- --ignored' in src-tauri (the weekly \
        vendor-sync workflow does this automatically). Do not hand-edit.";

    /// One pinned row: the three text fields the demo parity suite mirrors.
    /// Field order is the file's key order (about, key, label).
    #[derive(Serialize)]
    struct SnapshotRow {
        about: String,
        key: String,
        label: String,
    }

    #[derive(Serialize)]
    struct SnapshotRegistry {
        ini: Vec<SnapshotRow>,
        launch_only: Vec<SnapshotRow>,
    }

    #[derive(Serialize)]
    struct SnapshotRunnerOption {
        display_name: &'static str,
        /// The runner's own serde id (lowercase): "vodka"/"larpmorebetter"/"larpcity".
        id: LayerId,
    }

    #[derive(Serialize)]
    struct Snapshot {
        #[serde(rename = "$comment")]
        comment: &'static str,
        /// BTreeMap ⇒ alphabetical keys (larp_city, larp_more_better, vodka).
        registries: BTreeMap<&'static str, SnapshotRegistry>,
        /// Vec ⇒ LayerId::ALL order.
        runner_options: Vec<SnapshotRunnerOption>,
    }

    fn snapshot_rows(settings: &[SettingView]) -> Vec<SnapshotRow> {
        settings
            .iter()
            .map(|s| SnapshotRow {
                about: s.about.clone(),
                key: s.key.clone(),
                label: s.label.clone(),
            })
            .collect()
    }

    fn registry_snapshot() -> Snapshot {
        let mut registries = BTreeMap::new();
        for runner in with_settings() {
            registries.insert(
                runner.descriptor().snapshot_key,
                SnapshotRegistry {
                    ini: snapshot_rows(&ini_settings(runner)),
                    launch_only: snapshot_rows(&launch_only_settings(runner)),
                },
            );
        }
        Snapshot {
            comment: SNAPSHOT_COMMENT,
            registries,
            runner_options: LayerId::ALL
                .iter()
                .map(|r| SnapshotRunnerOption {
                    display_name: r.display_name(),
                    id: *r,
                })
                .collect(),
        }
    }

    /// The fixture's exact bytes: serde_json pretty (2-space indent, LF, no
    /// trailing newline) plus the file's final newline.
    fn snapshot_json() -> String {
        let mut json = serde_json::to_string_pretty(&registry_snapshot())
            .expect("the snapshot must serialize");
        json.push('\n');
        json
    }

    #[test]
    fn registry_snapshot_matches_the_committed_fixture() {
        // Normalize CRLF so a core.autocrlf checkout compares equal; the
        // writer always emits LF for the repository blob.
        let committed = include_str!("../../frontend/src/test-vectors/registry-snapshot.json")
            .replace("\r\n", "\n");
        assert!(
            snapshot_json() == committed,
            "the live Rust registries have drifted from the committed snapshot \
             (frontend/src/test-vectors/registry-snapshot.json). Regenerate it \
             deliberately, review the diff, and commit it: \
             cd src-tauri && cargo test write_registry_snapshot_fixture -- --ignored. \
             frontend/src/demo-parity.test.ts documents what the snapshot locks."
        );
    }

    #[test]
    #[ignore = "writes the committed fixture; run deliberately: \
                cargo test write_registry_snapshot_fixture -- --ignored"]
    fn write_registry_snapshot_fixture() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../frontend/src/test-vectors/registry-snapshot.json");
        std::fs::write(path, snapshot_json()).unwrap();
    }

    // ── Raw editor read/write ───────────────────────────────────────────

    /// `read_raw` lands the file's text byte-for-byte — a BOM included — so a
    /// read-then-write round trip never mutates the file. This is the raw
    /// editor's contract: the user's line endings, comments, and unknown keys
    /// survive untouched.
    #[test]
    fn read_raw_preserves_bytes_including_a_bom() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        // A BOM + CRLF line endings + a comment + an unknown key.
        let bom = [0xEF, 0xBB, 0xBF];
        let body = b"[Settings]\r\n; a comment\r\nhdr=on\r\nunknown=7\r\n";
        let mut bytes = bom.to_vec();
        bytes.extend_from_slice(body);
        std::fs::write(&path, &bytes).unwrap();

        let text = read_raw(&path).unwrap();
        // The BOM survives as U+FEFF when read_to_string decodes it — that's
        // the byte-preserving contract.
        assert!(text.starts_with('\u{FEFF}'), "BOM must survive the read");
        assert!(text.contains("hdr=on"));
        assert!(text.contains("unknown=7"));
        assert!(text.contains("; a comment"));
    }

    /// `write_raw` lands the text byte-for-byte — no CRLF re-forming, no
    /// trailing newline added. The raw editor edits the file as-is.
    #[test]
    fn write_raw_lands_text_byte_for_byte() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        // LF-only text with no trailing newline — write_raw must not re-form.
        let text = "[Settings]\nhdr=on\nunknown=7";
        write_raw(&path, text).unwrap();

        let landed = std::fs::read(&path).unwrap();
        assert_eq!(landed, text.as_bytes(), "write_raw must land bytes as-is");
    }

    /// A missing file reads as empty, matching `load`'s treatment of one.
    #[test]
    fn read_raw_treats_a_missing_file_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        let text = read_raw(&path).unwrap();
        assert_eq!(text, "", "a missing file reads as empty");
    }

    /// Round trip: read_raw → write_raw → read_raw is identity. The raw
    /// editor's contract is that what you read is what you write.
    #[test]
    fn raw_round_trip_is_identity() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        let original = "[Settings]\r\n; comment\r\nhdr=on\r\n";
        std::fs::write(&path, original).unwrap();

        let text = read_raw(&path).unwrap();
        write_raw(&path, &text).unwrap();
        let landed = read_raw(&path).unwrap();
        assert_eq!(landed, text, "read→write→read must be identity");
    }

    // ── Registry-less runtime layer ─────────────────────────────────────

    /// A runtime layer with no vendored registry and no override gets an empty
    /// registry instead of a panic: `ini_settings` / `launch_only_settings`
    /// come back empty (the typed editor has nothing to bind to), `load` skips
    /// every key, and `save` leaves unmanaged lines untouched. This is what
    /// lets `snapshot` and every other registry consumer run for a runtime
    /// layer, and why the frontend falls back to the raw editor (`has_registry`
    /// false in [`crate::commands::SettingsState`]).
    #[test]
    fn a_registryless_runtime_layer_has_an_empty_registry() {
        crate::runtime_registry::inject_standard_test_layers();
        let runtime: LayerId = serde_json::from_str(r#""runtime_generic""#).unwrap();

        assert!(
            ini_settings(runtime).is_empty(),
            "a registry-less runtime layer exposes no typed settings"
        );
        assert!(
            launch_only_settings(runtime).is_empty(),
            "a registry-less runtime layer has no launch-only settings"
        );

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.ini");
        std::fs::write(&path, "[Settings]\r\nhdr=on\r\nunknown=7\r\n").unwrap();
        let values = load(runtime, &path).unwrap();
        assert!(
            values.is_empty(),
            "load skips every key when the registry is empty"
        );

        // Saving an empty map keeps the file's unmanaged lines.
        save(runtime, &path, &values).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("hdr=on"));
        assert!(text.contains("unknown=7"));
    }

    /// Darner's file is its list of settings, so nothing that's saved may take a
    /// setting's line, or what's said about it, out.
    #[test]
    fn darners_settings_come_from_its_own_file() {
        let home = tempfile::tempdir().unwrap();
        crate::runner::set_localappdata_for_test(home.path());
        let darner = LayerId::DARNER;
        let path = darner.resolve_settings_ini(Path::new("")).unwrap();
        // It hasn't been started yet.
        assert!(ini_settings(darner).is_empty());

        let file = "\
[picture]

; Upscaler. What upscales it.
; Values: default, off, dlss. Takes effect at once.
upscaler = dlss

; Motion blur. Blurs what moves.
; Values: default, off, on. Takes effect at once.
motion_blur = default
ray_tracing = off
pc_controls = truekeys
";
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, file).unwrap();
        let values = load(darner, &path).unwrap();
        assert_eq!(
            values,
            Values::from([
                ("upscaler".into(), "dlss".into()),
                ("ray_tracing".into(), "off".into())
            ])
        );

        let wanted = Values::from([("motion_blur".into(), "off".into())]);
        save(darner, &path, &wanted).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            saved,
            file.replace("upscaler = dlss", "upscaler = default")
                .replace("motion_blur = default", "motion_blur = off")
                .replace("ray_tracing = off", "ray_tracing = default")
        );
        assert_eq!(load(darner, &path).unwrap(), wanted);

        let creators = Values::from([
            ("upscaler".into(), "off".into()),
            ("motion_blur".into(), NO_DEFAULT_TEXT.into()),
        ]);
        apply_creator(darner, &path, &creators).unwrap();
        let picture = capture_effective(darner, Some(&path), None).unwrap().values;
        assert_eq!(picture["upscaler"], "off");
        assert_eq!(picture["motion_blur"], "default");
        assert!(!picture.contains_key("pc_controls"));
    }
}
