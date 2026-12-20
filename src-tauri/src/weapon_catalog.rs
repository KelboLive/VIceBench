//! Kerosene's verified weapon list, embedded verbatim from
//! `data/weapons.txt` (Kerosene 0.13.0, generated from the game's own item
//! catalog `catalog_sp.zmt` for GTA VI 1.0.2.1). 260 rows: 130 weapons and
//! 130 unique variants. Line formats:
//!   weapons:   `0xHASH|name|category|maker|class|caliber`
//!   variants:  `variant|0xPART|name|0xWEAPON|weapon|0xSLOT|shop exclusive (where) / story signature / named`
//!
//! Unlike the vehicle list — where only the 25 explicit-override rows carry a
//! verified model key — EVERY weapon row here carries its verified item-catalog
//! hash, straight from the game's own catalog (no hand-rolled hashing). So
//! [`resolve`] arms all 130 weapons with no capture fallback.
//!
//! The 130 unique variants are deliberately NOT armable through the bare
//! companion plugin: a variant is a gun with a one-of-a-kind part fitted into
//! the gun's own slot, which Kerosene does by giving the gun and then fitting
//! the part through the inventory tree (`weapons.cpp`'s `giveVariant`). Giving
//! the part hash alone is accepted by the game but lands nowhere. VIceBench's
//! `give_weapon` is a single-hash give, so [`resolve`] returns a clear error
//! for variant names that points at the base weapon instead of silently giving
//! the wrong thing.

use std::sync::LazyLock;

/// The catalog text, embedded at compile time from the repo copy of
/// Kerosene's verified list. Byte-identical to the source file.
const WEAPONS_TXT: &str = include_str!("../data/weapons.txt");

/// Whether a catalog row is an armable weapon or a unique variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponKind {
    /// A plain weapon — armable by its own verified hash.
    Weapon,
    /// A unique variant (a gun with a one-of-a-kind part) — not armable by a
    /// single give; see the module docs.
    Variant,
}

/// One catalog row: the display name, the game category, the verified
/// item-catalog hash, and the variant's extra fields (base weapon name and
/// slot hash, `None` on plain weapons).
///
/// `maker`/`class`/`caliber`/`slot` are parsed from the catalog but nothing
/// reads them today — the weapon picker resolves a typed name to its hash via
/// [`resolve`], which needs only `name`/`hash`/`kind`/`base_name` — so the
/// struct carries `allow(dead_code)` until a consumer needs those columns.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct WeaponRow {
    pub kind: WeaponKind,
    pub name: String,
    pub category: String,
    pub hash: u32,
    pub maker: Option<String>,
    pub class: Option<String>,
    pub caliber: Option<String>,
    /// Variants only: the base weapon's name (column 5).
    pub base_name: Option<String>,
    /// Variants only: the part's slot hash (column 6).
    pub slot: Option<u32>,
}

static ROWS: LazyLock<Vec<WeaponRow>> = LazyLock::new(parse_catalog);

/// Every catalog row (weapons and variants), in file order — the underlying
/// list [`resolve`] scans and what a future weapon picker would present.
pub fn all() -> &'static [WeaponRow] {
    ROWS.as_slice()
}

/// The verified item-catalog hash for `name` (trimmed, case-insensitive), with
/// a user-facing explanation of why a name can't be resolved: unknown names
/// say so, and known variant names point at the base weapon (see the module
/// docs — a variant needs Kerosene to fit its part onto the gun). Names are
/// unique across the whole catalog (a variant's name differs from its base
/// weapon's), so the first match is the only match.
pub fn resolve(name: &str) -> Result<u32, String> {
    let query = name.trim().to_lowercase();
    let row = if query.is_empty() {
        None
    } else {
        all().iter().find(|r| r.name.eq_ignore_ascii_case(&query))
    };
    match row {
        None => Err(format!("no weapon named {name:?} in the verified catalog")),
        Some(r) if r.kind == WeaponKind::Weapon => Ok(r.hash),
        Some(r) => Err(format!(
            "{name:?} is a unique variant — a gun with a one-of-a-kind part \
             that only Kerosene can fit onto its base weapon. Arm its base \
             weapon \"{}\" instead, or install Kerosene to give the variant.",
            r.base_name.as_deref().unwrap_or("its base weapon")
        )),
    }
}

fn parse_catalog() -> Vec<WeaponRow> {
    WEAPONS_TXT
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(parse_row)
        .collect()
}

fn parse_row(line: &str) -> Option<WeaponRow> {
    let mut parts = line.split('|');
    let first = parts.next()?.trim();
    if first.eq_ignore_ascii_case("variant") {
        let part_hash = hex32(parts.next()?)?;
        let name = parts.next()?.trim().to_string();
        // Column 4 is the base weapon's hash — never used for arming (see the
        // module docs); column 5 is its name, which the error message quotes.
        let _base_hash = parts.next()?;
        let base_name = parts.next()?.trim().to_string();
        let slot = hex32(parts.next()?)?;
        if name.is_empty() || base_name.is_empty() {
            return None;
        }
        return Some(WeaponRow {
            kind: WeaponKind::Variant,
            name,
            category: "Unique variants".to_string(),
            hash: part_hash,
            maker: None,
            class: None,
            caliber: None,
            base_name: Some(base_name),
            slot: Some(slot),
        });
    }
    let hash = hex32(first)?;
    let name = parts.next()?.trim().to_string();
    if name.is_empty() {
        return None;
    }
    Some(WeaponRow {
        kind: WeaponKind::Weapon,
        name,
        category: parts.next().unwrap_or_default().trim().to_string(),
        hash,
        maker: opt(parts.next()),
        class: opt(parts.next()),
        caliber: opt(parts.next()),
        base_name: None,
        slot: None,
    })
}

/// Parses a `0x`-prefixed 32-bit hex column, or `None` when absent/invalid.
fn hex32(s: &str) -> Option<u32> {
    s.trim()
        .strip_prefix("0x")
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
}

/// Trims a column into `Some(non-empty)`, or `None` for an empty column.
fn opt(s: Option<&str>) -> Option<String> {
    s.map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::{WeaponKind, all, resolve};

    /// The embedded file parses to exactly the 260 verified rows — a
    /// truncated or corrupted copy would change this count.
    #[test]
    fn catalog_parses_all_260_rows() {
        assert_eq!(all().len(), 260);
    }

    /// 130 armable weapons + 130 unique variants (see module docs).
    #[test]
    fn catalog_splits_into_130_weapons_and_130_variants() {
        let weapons = all()
            .iter()
            .filter(|r| r.kind == WeaponKind::Weapon)
            .count();
        let variants = all()
            .iter()
            .filter(|r| r.kind == WeaponKind::Variant)
            .count();
        assert_eq!(weapons, 130);
        assert_eq!(variants, 130);
    }

    /// Every row carries a verified hash straight from the game's catalog —
    /// unlike vehicles, there is no unkeyed fallback here. (No row is named
    /// "Unarmed" and none carries a zero hash, so the assertion is strict.)
    #[test]
    fn every_row_carries_a_verified_hash() {
        assert!(all().iter().all(|r| r.hash != 0));
    }

    #[test]
    fn weapon_names_resolve_to_their_verified_hashes() {
        assert_eq!(resolve("Duke 1922").unwrap(), 0x63701876);
        assert_eq!(resolve("Girardi ES9").unwrap(), 0x362C337E);
        assert_eq!(resolve("Klose K17").unwrap(), 0x5875B5DC);
    }

    #[test]
    fn resolve_is_case_and_whitespace_insensitive() {
        assert_eq!(resolve("  duke 1922 ").unwrap(), 0x63701876);
        assert_eq!(resolve("GIRARDI ES9").unwrap(), 0x362C337E);
    }

    #[test]
    fn unknown_names_error() {
        assert!(resolve("not-a-weapon").is_err());
        assert!(resolve("").is_err());
    }

    /// Variant names must not silently arm the part hash (accepted by the
    /// game but lands nowhere): the error has to point at the base weapon,
    /// so the picker can tell the user what to do instead.
    #[test]
    fn variant_names_point_at_their_base_weapon() {
        let err = resolve("The Silver 1922").unwrap_err();
        assert!(
            err.contains("Duke 1922"),
            "error should name the base weapon: {err}"
        );
    }
}
