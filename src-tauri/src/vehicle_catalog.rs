//! Kerosene's verified vehicle list, embedded verbatim from
//! `data/vehicles.txt` (361 rows covering 327 unique model names -- names
//! repeat across categories -- in the game's own categories). Line format: `category|name[|0xKEY][|metadata]`, where the
//! optional third column is an explicit model-key override and the metadata
//! is `;`-separated `k=v` pairs (`title=`, `name=`, `presets=`).
//!
//! The game keys its models by the low half of MurmurHash3_x64_128 of the
//! lower-case name, so every row's key is computed ([`model_key`]). Rows with
//! an explicit `0xKEY` column carry the key of a captured variant; the tests
//! check that the computed one agrees with every one of them.

use std::sync::LazyLock;

/// The catalog text, embedded at compile time from the repo copy of
/// Kerosene's verified list. Byte-identical to the source file.
const VEHICLES_TXT: &str = include_str!("../data/vehicles.txt");

/// One catalog row: the model's game category, its spawn name, its model key,
/// and a display title (the `title=` metadata for plain rows, the `name=`
/// metadata for override variants, `None` when neither is present).
///
/// `category`/`title` back the vehicle picker's browse/filter UI
/// (`commands::scenes::list_vehicle_catalog`) and the in-game HUD's list;
/// `name`/`model_key` are what [`resolve`] uses. `variant` marks a captured
/// version of a model that also has a plain row of its own.
#[derive(Clone, Debug)]
pub struct VehicleRow {
    pub category: String,
    pub name: String,
    pub model_key: u64,
    pub title: Option<String>,
    pub variant: bool,
}

static ROWS: LazyLock<Vec<VehicleRow>> = LazyLock::new(parse_catalog);

/// Every catalog row, in file order — the underlying list [`resolve`] scans
/// and what a future vehicle picker would present.
pub fn all() -> &'static [VehicleRow] {
    ROWS.as_slice()
}

/// The model key for `name` (trimmed, case-insensitive), or a user-facing
/// reason when the game has no such vehicle.
pub fn resolve(name: &str) -> Result<u64, String> {
    let query = name.trim();
    all()
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case(query))
        .map(|r| r.model_key)
        .ok_or_else(|| format!("no vehicle named {name:?} in the verified catalog"))
}

/// The game's 64-bit key for a model name: the low 64 bits of
/// MurmurHash3_x64_128, seed 0, of the lower-case name. Kerosene checked the
/// same computation against the game's whole vehicle model table.
pub fn model_key(name: &str) -> u64 {
    const C1: u64 = 0x87c3_7b91_1142_53d5;
    const C2: u64 = 0x4cf5_ad43_2745_937f;
    fn read(bytes: &[u8]) -> u64 {
        bytes
            .iter()
            .rev()
            .fold(0, |acc, &b| (acc << 8) | u64::from(b))
    }
    fn mix1(k: u64) -> u64 {
        k.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2)
    }
    fn mix2(k: u64) -> u64 {
        k.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1)
    }
    fn finish(mut k: u64) -> u64 {
        k ^= k >> 33;
        k = k.wrapping_mul(0xff51_afd7_ed55_8ccd);
        k ^= k >> 33;
        k = k.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        k ^ (k >> 33)
    }

    let name = name.to_ascii_lowercase();
    let (blocks, tail) = name.as_bytes().as_chunks::<16>();
    let (mut h1, mut h2) = (0u64, 0u64);
    for block in blocks {
        h1 ^= mix1(read(&block[..8]));
        h1 = h1.rotate_left(27).wrapping_add(h2);
        h1 = h1.wrapping_mul(5).wrapping_add(0x52dc_e729);
        h2 ^= mix2(read(&block[8..]));
        h2 = h2.rotate_left(31).wrapping_add(h1);
        h2 = h2.wrapping_mul(5).wrapping_add(0x3849_5ab5);
    }
    // Mixing zero gives zero, so a short tail needs no special case.
    h2 ^= mix2(read(tail.get(8..).unwrap_or_default()));
    h1 ^= mix1(read(&tail[..tail.len().min(8)]));
    h1 ^= name.len() as u64;
    h2 ^= name.len() as u64;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    finish(h1).wrapping_add(finish(h2))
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
    let explicit = parts
        .next()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .and_then(|k| {
            k.strip_prefix("0x")
                .and_then(|hex| u64::from_str_radix(hex, 16).ok())
        });

    // Fourth column: `;`-separated `k=v` metadata. Plain rows carry
    // `title=`; override variants carry `name=` (their display name).
    let mut title = None;
    let mut display = None;
    for pair in parts.next().unwrap_or_default().split(';') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        match key.trim() {
            "title" => title = Some(value.trim().to_string()),
            "name" => display = Some(value.trim().to_string()),
            _ => {}
        }
    }

    Some(VehicleRow {
        category: category.to_string(),
        name: name.to_string(),
        model_key: explicit.unwrap_or_else(|| model_key(name)),
        title: title.or(display),
        variant: explicit.is_some(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::{all, model_key, resolve};

    /// The embedded file parses to exactly the 361 verified rows — a
    /// truncated or corrupted copy would change this count.
    #[test]
    fn catalog_parses_all_361_rows() {
        assert_eq!(all().len(), 361);
    }

    /// The explicit keys were captured from the running game, and the player
    /// model's was read from it: the computed ones have to agree.
    #[test]
    fn computed_keys_match_every_key_captured_from_the_game() {
        assert_eq!(model_key("player_story000_00"), 0x6B13_B6B4_3F95_9856);
        let captured: Vec<_> = all().iter().filter(|r| r.variant).collect();
        assert_eq!(captured.len(), 25);
        for row in captured {
            assert_eq!(model_key(&row.name), row.model_key, "{}", row.name);
        }
    }

    #[test]
    fn keyed_names_resolve_to_their_verified_keys() {
        assert_eq!(resolve("coquette4").unwrap(), 0x96F79E5E3405B7E9);
        assert_eq!(resolve("tempesta").unwrap(), 0xC5DFEB180225A12A);
        assert_eq!(resolve("stockade").unwrap(), 0xBD6121AD56729DC4);
    }

    #[test]
    fn resolve_is_case_and_whitespace_insensitive() {
        assert_eq!(resolve("  TEMPESTA ").unwrap(), 0xC5DFEB180225A12A);
        assert_eq!(resolve("Stockade").unwrap(), 0xBD6121AD56729DC4);
        assert_eq!(resolve("Coquette4").unwrap(), 0x96F79E5E3405B7E9);
    }

    #[test]
    fn unknown_names_error() {
        assert!(resolve("not-a-vehicle").is_err());
    }

    #[test]
    fn every_vehicle_in_the_catalog_resolves() {
        assert!(all().iter().all(|r| resolve(&r.name) == Ok(r.model_key)));
    }
}
