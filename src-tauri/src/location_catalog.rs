//! The bundled location catalog: named, in-game locations a scene's starting
//! position can be picked from, embedded verbatim from `data/locations.txt`
//! (1,899 rows), parsed into a `LazyLock<Vec<LocationRow>>` — the same
//! `include_str!` + `LazyLock` pattern as [`crate::vehicle_catalog`]/
//! [`crate::weapon_catalog`].
//!
//! ## Data source and what "named" excludes
//!
//! Imported from GTADB / Map GTA via `navanem/gta6-leonida-atlas`
//! (CC BY 4.0 — see `data/locations.txt`'s header for the pinned revision,
//! source file hash, and the required attribution string; also surfaced in
//! App Settings and `THIRD_PARTY_LICENSES.md`). The upstream dataset has
//! 5,742 records; only the 1,899 with a known, human-readable name are
//! imported here — the other 3,843 carry no name at all (an empty or `"?"`
//! address), which would be useless rows in a catalog whose whole point is
//! picking a location *by name*. This is a deliberate filter made at import
//! time, not something a future refresh should "fix" by including them.
//!
//! ## Region is NOT one of a fixed six
//!
//! The scoping conversation behind this ticket described the source as
//! carrying "six major regions" with "stable region ids" (e.g.
//! `region:vice-city`). Having read the actual upstream data: that's true of
//! the *atlas app's own* region pages (which exist independently, for its own
//! navigation), but it is NOT a field the individual location records
//! themselves carry. A record only has a free-text address string (e.g.
//! `"Vice Regal Hotel, Washington Beach, Vice Beach"`); [`LocationRow::region`]
//! is that address's own trailing segment, kept VERBATIM (here: `"Vice
//! Beach"`). Forcing ~75 distinct locality strings into one of six canonical
//! region ids would require real geographic boundaries this import doesn't
//! have — getting that wrong would mislead a scene author ("this is in
//! Ambrosia" when it isn't), which is the exact kind of silent
//! over-confidence this ticket is about avoiding. So the picker groups by
//! whatever region string a record actually carries (an empty one, or a
//! record with no comma in its address at all, becomes an explicit
//! "Unregioned" group in the picker, same as the ticket asked for) rather
//! than a fabricated six-way split. Flagged as a correction to the original
//! scoping, not silently absorbed.
//!
//! Similarly, the scoping conversation named "landmarks/nature/transport/
//! businesses/evidence" as the five filter categories. Reading
//! `gta6-leonida-atlas`'s own `src/domain/types.ts` and `src/data/
//! catalogue.ts`: its real `Category` type for a GTADB-derived place is only
//! `landmark | nature | transport | business` (four, not five) — "evidence"
//! is a different field entirely (`Place.evidence`, a confidence bucket, not
//! a filter category) that this import already captures as
//! [`LocationRow::source_status`]. [`LocationRow::category`] uses the same
//! four values, assigned by the same tag-based rule `catalogue.ts`'s own
//! `categoryFor` uses.
//!
//! ## No z or heading, ever
//!
//! The upstream coordinate is a 2D `(x, y)` pair — never a `z` (height) or a
//! heading. A `LocationRow`'s [`LocationRow::position`] is therefore only
//! `Option<(f32, f32)>`, not a full `(x, y, z, heading)` — carrying fields
//! this source simply does not have would mean inventing them, which is the
//! one thing this whole ticket says never to do. When a location is picked
//! for a scene (see `commands::scenes::use_location_for_scene`), only x/y are
//! written into the scene's captured state; z/heading are left at whatever
//! the scene's state already had (0/0 for a brand-new scene). The picker
//! and its "Use for this scene" action say so plainly — this is not a
//! silent gap.

use std::sync::LazyLock;

/// The catalog text, embedded at compile time — see the module docs and the
/// file's own header for provenance.
const LOCATIONS_TXT: &str = include_str!("../data/locations.txt");

/// The upstream source's own placement-evidence label for a row, kept as
/// provenance (`source_status` in the data file). Distinct from
/// [`crate::location_confirmations`]'s vicebench-owned Approximate/Confirmed
/// status, which starts independently at Approximate for every row
/// regardless of this label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceStatus {
    /// The source has a community-mapped `(x, y)` for this record.
    Approximate,
    /// The source has no coordinates for this record at all.
    Unpositioned,
}

/// One catalog row. `region`/`category`/`name` back the location picker's
/// browse/group/search UI (`commands::scenes::list_location_catalog`);
/// `position`/`source_id` are what picking a row actually needs.
#[derive(Clone, Debug)]
pub struct LocationRow {
    /// The record's own trailing address segment, verbatim — NOT one of a
    /// fixed set of six regions (see the module docs). Empty when the
    /// source address has no comma; the picker buckets that as
    /// "Unregioned".
    pub region: String,
    /// `landmark` | `nature` | `transport` | `business`.
    pub category: String,
    /// The record's own leading address segment (the place name).
    pub name: String,
    /// `(x, y)` game-unit position, `None` when the source has none for
    /// this record (never invented — see the module docs on why there's no
    /// `z`/heading at all).
    pub position: Option<(f32, f32)>,
    pub source_status: SourceStatus,
    /// Stable per-pinned-revision id from the upstream file, e.g.
    /// `"gtadb:L1"` — what [`crate::location_confirmations`] keys promotion
    /// state on.
    pub source_id: String,
}

static ROWS: LazyLock<Vec<LocationRow>> = LazyLock::new(parse_catalog);

/// Every catalog row, in file order — what the location picker lists and
/// groups.
pub fn all() -> &'static [LocationRow] {
    ROWS.as_slice()
}

/// Looks up a single row by its stable `source_id` — used to validate a
/// picked location before it's stamped onto a scene, and by the promotion
/// path to confirm an id a run just landed still names a real catalog row.
pub fn find(source_id: &str) -> Option<&'static LocationRow> {
    all().iter().find(|r| r.source_id == source_id)
}

fn parse_catalog() -> Vec<LocationRow> {
    LOCATIONS_TXT
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(parse_row)
        .collect()
}

fn parse_row(line: &str) -> Option<LocationRow> {
    let mut parts = line.split('|');
    let region = parts.next()?.trim().to_string();
    let category = parts.next()?.trim().to_string();
    let name = parts.next()?.trim().to_string();
    if name.is_empty() {
        return None;
    }
    let x = parts.next()?.trim();
    let y = parts.next()?.trim();
    let position = if x.is_empty() || y.is_empty() {
        None
    } else {
        match (x.parse::<f32>(), y.parse::<f32>()) {
            (Ok(x), Ok(y)) => Some((x, y)),
            _ => None,
        }
    };
    let source_status = match parts.next()?.trim() {
        "APPROXIMATE" => SourceStatus::Approximate,
        _ => SourceStatus::Unpositioned,
    };
    let source_id = parts.next()?.trim().to_string();
    if source_id.is_empty() {
        return None;
    }
    Some(LocationRow {
        region,
        category,
        name,
        position,
        source_status,
        source_id,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// The embedded file parses to exactly the 1,899 known-name rows — a
    /// truncated or corrupted copy, or a re-run of the import that forgot
    /// the name filter, would change this count.
    #[test]
    fn catalog_parses_all_1899_known_name_rows() {
        assert_eq!(all().len(), 1899);
    }

    /// Every row has a non-empty name and a non-empty, unique-looking
    /// `source_id` — the two things the rest of the catalog (and the
    /// confirmations store) key on.
    #[test]
    fn every_row_has_a_name_and_a_source_id() {
        for row in all() {
            assert!(!row.name.is_empty());
            assert!(!row.source_id.is_empty());
        }
    }

    /// `source_id`s are unique — the confirmations store and `find` both
    /// assume a 1:1 mapping.
    #[test]
    fn source_ids_are_unique() {
        let mut ids: Vec<&str> = all().iter().map(|r| r.source_id.as_str()).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), before, "duplicate source_id in the catalog");
    }

    /// A row with no (x, y) in the source carries `position: None` — never
    /// an invented coordinate.
    #[test]
    fn unpositioned_rows_carry_no_position() {
        let row = find("gtadb:L1").expect("gtadb:L1 should be in the imported catalog");
        assert!(row.position.is_some());
        let unpositioned = all()
            .iter()
            .find(|r| r.source_status == SourceStatus::Unpositioned)
            .expect("at least one row should be unpositioned");
        assert!(unpositioned.position.is_none());
    }

    /// `find` resolves a known id and is `None` for a made-up one.
    #[test]
    fn find_resolves_known_ids_only() {
        assert!(find("gtadb:L1").is_some());
        assert!(find("not-a-real-id").is_none());
    }

    /// Every category is one of the four real upstream categories — never
    /// the "evidence" category the original scoping mistakenly named (see
    /// the module docs).
    #[test]
    fn categories_are_the_four_real_upstream_values() {
        for row in all() {
            assert!(
                matches!(
                    row.category.as_str(),
                    "landmark" | "nature" | "transport" | "business"
                ),
                "unexpected category {:?}",
                row.category
            );
        }
    }
}
