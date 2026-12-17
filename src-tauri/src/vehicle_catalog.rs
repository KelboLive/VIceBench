//! Kerosene's verified GTA VI vehicle list, embedded verbatim from
//! `data/vehicles.txt` (361 rows, one per model, in the game's own
//! categories). Line format: `category|name[|0xKEY][|metadata]`, where the
//! optional third column is an explicit model-key override and the metadata
//! is `;`-separated `k=v` pairs (`title=`, `name=`, `presets=`).
//!
//! IMPORTANT — only the 25 rows with an explicit `0xKEY` override column
//! carry a **verified** model key. The other 336 rows would need a
//! MurmurHash3_x64_128 of the lower-case name, and a hand-rolled hash was
//! found buggy, so those keys are deliberately NOT computed here: a wrong
//! key would spawn the wrong model, which is worse than no key. [`resolve`]
//! therefore returns `Ok` only for override-keyed rows and a clear error
//! for everything else — callers should tell the user to spawn the vehicle
//! in Kerosene and Capture Vehicle to record its key instead.

use std::sync::LazyLock;

/// The catalog text, embedded at compile time from the repo copy of
/// Kerosene's verified list. Byte-identical to the source file.
const VEHICLES_TXT: &str = include_str!("../data/vehicles.txt");

/// One catalog row: the model's game category, its spawn name, its verified
/// model key (only present on explicit-override rows), and a display title
/// (the `title=` metadata for plain rows, the `name=` metadata for override
/// variants, `None` when neither is present).
///
/// `category`/`title` are read only by the future vehicle picker, so the
/// struct carries `allow(dead_code)` until that lands; `name`/`model_key`
/// are what [`resolve`]/[`lookup`] use today.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct VehicleRow {
    pub category: String,
    pub name: String,
    pub model_key: Option<u64>,
    pub title: Option<String>,
}

static ROWS: LazyLock<Vec<VehicleRow>> = LazyLock::new(parse_catalog);

/// Every catalog row, in file order. For a future vehicle picker; name
/// resolution goes through [`resolve`]/[`lookup`] instead.
pub fn all() -> &'static [VehicleRow] {
    ROWS.as_slice()
}

/// The verified model key for `name` (trimmed, case-insensitive), if the
/// catalog has one. `None` for unknown names AND for known names whose row
/// has no explicit key — see the module docs: only override-keyed rows are
/// resolvable by name. Names repeat across categories (e.g. `coquette4`
/// appears under Super, Sports and Police & Service); the first row with an
/// explicit key wins, which is the one every variant of that name agrees on.
#[allow(dead_code)] // Public name→key API; wired up by the vehicle-spawn fix.
pub fn lookup(name: &str) -> Option<u64> {
    resolve(name).ok()
}

/// Like [`lookup`], but with a user-facing explanation of why a name can't
/// be resolved: unknown names say so, and known-but-unkeyed names point at
/// the capture flow ("spawn it in Kerosene and Capture Vehicle").
pub fn resolve(name: &str) -> Result<u64, String> {
    let query = name.trim().to_lowercase();
    let matches: Vec<&VehicleRow> = if query.is_empty() {
        Vec::new()
    } else {
        all().iter().filter(|r| r.name.eq_ignore_ascii_case(&query)).collect()
    };
    if let Some(key) = matches.iter().filter_map(|r| r.model_key).next() {
        return Ok(key);
    }
    if matches.is_empty() {
        Err(format!("no vehicle named {name:?} in the verified catalog"))
    } else {
        Err(format!(
            "{name:?} is in the verified catalog, but its model key isn't verified — \
             only explicit-override rows carry verified keys. Spawn it in Kerosene \
             and Capture Vehicle instead to record its key."
        ))
    }
}

fn parse_catalog() -> Vec<VehicleRow> {
    VEHICLES_TXT
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(parse_row)
        .collect()
}

fn parse_row(line: &str) -> Option<VehicleRow> {
    let mut parts = line.split('|');
    let category = parts.next()?.trim();
    let name = parts.next()?.trim();
    if category.is_empty() || name.is_empty() {
        return None;
    }
    // Third column: the explicit key override, empty on plain rows.
    let model_key = parts
        .next()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .and_then(|k| k.strip_prefix("0x").and_then(|hex| u64::from_str_radix(hex, 16).ok()));

    // Fourth column: `;`-separated `k=v` metadata. Plain rows carry
    // `title=`; override variants carry `name=` (their display name).
    let mut title = None;
    let mut display = None;
    for pair in parts.next().unwrap_or_default().split(';') {
        let Some((key, value)) = pair.split_once('=') else { continue };
        match key.trim() {
            "title" => title = Some(value.trim().to_string()),
            "name" => display = Some(value.trim().to_string()),
            _ => {}
        }
    }

    Some(VehicleRow {
        category: category.to_string(),
        name: name.to_string(),
        model_key,
        title: title.or(display),
    })
}

#[cfg(test)]
mod tests {
    use super::{all, lookup, resolve};

    /// The embedded file parses to exactly the 361 verified rows — a
    /// truncated or corrupted copy would change this count.
    #[test]
    fn catalog_parses_all_361_rows() {
        assert_eq!(all().len(), 361);
    }

    /// Only the explicit-override rows carry verified keys; everything else
    /// must stay `None` (see module docs — no hand-rolled hashing).
    #[test]
    fn only_override_keyed_rows_carry_verified_keys() {
        assert_eq!(all().iter().filter(|r| r.model_key.is_some()).count(), 25);
    }

    #[test]
    fn keyed_names_resolve_to_their_verified_keys() {
        assert_eq!(resolve("coquette4").unwrap(), 0x96F79E5E3405B7E9);
        assert_eq!(resolve("tempesta").unwrap(), 0xC5DFEB180225A12A);
        assert_eq!(resolve("stockade").unwrap(), 0xBD6121AD56729DC4);
    }

    #[test]
    fn lookup_is_case_and_whitespace_insensitive() {
        assert_eq!(lookup("  TEMPESTA "), Some(0xC5DFEB180225A12A));
        assert_eq!(lookup("Stockade"), Some(0xBD6121AD56729DC4));
        assert_eq!(lookup("Coquette4"), Some(0x96F79E5E3405B7E9));
    }

    #[test]
    fn unknown_names_error() {
        assert!(resolve("not-a-vehicle").is_err());
        assert!(lookup("not-a-vehicle").is_none());
    }

    /// Known-but-unkeyed names must not silently fail: the error has to
    /// point at the capture flow, so the caller can tell the user what to
    /// do instead.
    #[test]
    fn unkeyed_names_point_at_the_capture_flow() {
        let err = resolve("emerus").unwrap_err();
        assert!(err.contains("Capture Vehicle"), "error should mention the capture flow: {err}");
        assert!(lookup("emerus").is_none());
    }
}