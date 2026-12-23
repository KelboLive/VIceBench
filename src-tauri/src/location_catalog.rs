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
//! ## Region is NOT one of a fixed six — but it IS a closed 55-value list
//!
//! The scoping conversation behind this ticket described the source as
//! carrying "six major regions" with "stable region ids" (e.g.
//! `region:vice-city`). Having read the actual upstream data: that's true of
//! the *atlas app's own* region pages (which exist independently, for its own
//! navigation), but it is NOT a field the individual location records
//! themselves carry. A record only has a free-text address string (e.g.
//! `"Vice Regal Hotel, Washington Beach, Vice Beach"`); [`LocationRow::raw_address`]
//! is that address's own trailing segment, kept VERBATIM (here: `"Vice
//! Beach"`).
//!
//! What this import originally got wrong was assuming that string was
//! unbounded free text and therefore ungroupable — it isn't. Direct
//! inspection of the bundled `locations.txt` on this revision shows it is a
//! **closed vocabulary of exactly 55 distinct values** (guarded by this
//! module's own `raw_address_is_a_closed_55_value_vocabulary` test), most of
//! them clearly real Leonida place names, plus 13 blank rows
//! and one visible typo (`"Vice Veach"`, 1 row — almost certainly `"Vice
//! Beach"`). That's small and closed enough to hand-map responsibly, unlike
//! the "~75 distinct locality strings" the original scoping conversation
//! feared. [`canonical_region`] is that hand-reviewed mapping, applied at
//! load time; [`LocationRow::region`] is its output, [`LocationRow::raw_address`]
//! is the untouched source string. See `docs/tradeoffs.md`'s "Location
//! region grouping" entry for how the 55 raw values were grouped into the
//! resulting canonical regions, and why most are kept 1:1 rather than
//! guessed into a six-way split: without real geographic boundaries, merging
//! two distinct-sounding place names on a hunch would mislead a scene author
//! the same way the original six-region assumption would have — this
//! mapping only merges where a raw value is plainly the same place as
//! another (a city and its own airport/port, or a one-row typo), never on a
//! geographic guess. An address that isn't one of the 55 known values (a
//! blank row, or a new one introduced by a future data refresh) falls into
//! the existing "Unregioned" bucket rather than being trusted at face value.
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
    /// The canonical top-level region this row was grouped into by
    /// [`canonical_region`] — what the picker's Region tier actually groups
    /// by (see the module docs). Empty for a blank/unrecognized
    /// [`LocationRow::raw_address`]; the picker buckets that as
    /// "Unregioned".
    pub region: String,
    /// The record's own trailing address segment, VERBATIM, before
    /// [`canonical_region`] grouped it — NOT one of a fixed set of six
    /// regions (see the module docs). Kept around for display/debugging and
    /// because it's the real upstream data; not currently shown by the
    /// picker UI.
    pub raw_address: String,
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
    let raw_address = parts.next()?.trim().to_string();
    let region = canonical_region(&raw_address).to_string();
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
        raw_address,
        category,
        name,
        position,
        source_status,
        source_id,
    })
}

/// Hand-reviewed mapping from a raw upstream address (the 55-value closed
/// vocabulary described in the module docs) to a canonical top-level region.
///
/// Grouping rule actually applied: merge a raw value into another ONLY when
/// it is plainly the same place (a city's own airport or port, a one-row
/// misspelling) — never on a geographic guess about neighborhoods this
/// import has no boundary data for. That's why the large majority of the 55
/// raw values map 1:1 to themselves below; see `docs/tradeoffs.md`'s
/// "Location region grouping" entry for the full reasoning and the resulting
/// region count.
///
/// Returns `""` — bucketed as "Unregioned" by the picker, same as an empty
/// [`LocationRow::raw_address`] — for a blank address or any address this
/// list doesn't recognize (e.g. a new value introduced by a future data
/// refresh that hasn't been reviewed yet).
fn canonical_region(raw_address: &str) -> &'static str {
    match raw_address {
        "Vice City" | "Vice City International Airport" | "Port Vice City" | "Little Cuba" => {
            "Vice City"
        }
        "Vice Beach" | "Vice Veach" => "Vice Beach",
        "Port Gellhorn"
        | "Gellhorn International Raceway"
        | "Port Gellhorn International Raceway" => "Port Gellhorn",
        "Lummox County" => "Lummox County",
        "Capri" => "Capri",
        "Hamlet" => "Hamlet",
        "Kelly County" => "Kelly County",
        "Mariana County" => "Mariana County",
        "Leonida" => "Leonida",
        "Key Lento" => "Key Lento",
        "Belville" => "Belville",
        "Watson Bay" => "Watson Bay",
        "Ambrosia" => "Ambrosia",
        "Vice-Dale County" => "Vice-Dale County",
        "Waning Sands" => "Waning Sands",
        "Catalan Key" => "Catalan Key",
        "Leonard County" => "Leonard County",
        "Southwind" => "Southwind",
        "Millport" => "Millport",
        "Peregrine Bay" => "Peregrine Bay",
        "Grayson" => "Grayson",
        "Rialto Islands" => "Rialto Islands",
        "Emerald Springs" => "Emerald Springs",
        "Buckskin" => "Buckskin",
        "Tequesta" => "Tequesta",
        "Gloriana Key" => "Gloriana Key",
        "Permit Keys" => "Permit Keys",
        "Moreau" => "Moreau",
        "Maroon Key" => "Maroon Key",
        "Belpoint" => "Belpoint",
        "Yorktown" => "Yorktown",
        "Wild Hog Point" => "Wild Hog Point",
        "Starfish Island" => "Starfish Island",
        "Sharktooth Island" => "Sharktooth Island",
        "Redhill" => "Redhill",
        "Ocean Beach" => "Ocean Beach",
        "Mount Kalaga National Park" => "Mount Kalaga National Park",
        "Little Hardin Island" => "Little Hardin Island",
        "La Perle" => "La Perle",
        "Grassrivers" => "Grassrivers",
        "Goose Key" => "Goose Key",
        "Ferry Island" => "Ferry Island",
        "Draper Island" => "Draper Island",
        "Crosstown" => "Crosstown",
        "Buck Creek" => "Buck Creek",
        "Bobcat Key" => "Bobcat Key",
        "Bluegrass" => "Bluegrass",
        "Abismo Key" => "Abismo Key",
        _ => "",
    }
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

    /// Guards the module docs' "closed vocabulary of 55 distinct values"
    /// claim — a data refresh that changes this needs `canonical_region`
    /// hand-reviewed again, not silently trusted.
    #[test]
    fn raw_address_is_a_closed_55_value_vocabulary() {
        let mut raw: Vec<&str> = all().iter().map(|r| r.raw_address.as_str()).collect();
        raw.sort_unstable();
        raw.dedup();
        assert_eq!(
            raw.len(),
            55,
            "raw_address vocabulary changed size — re-review canonical_region's mapping"
        );
    }

    /// Every raw address in the bundled file resolves to a non-empty
    /// canonical region, except the blank rows — i.e. `canonical_region`'s
    /// match arms haven't drifted out of sync with the real data.
    #[test]
    fn every_non_blank_raw_address_has_a_canonical_region() {
        for row in all() {
            if row.raw_address.is_empty() {
                assert_eq!(row.region, "", "blank raw_address should stay Unregioned");
            } else {
                assert_ne!(
                    row.region, "",
                    "raw_address {:?} has no canonical_region mapping",
                    row.raw_address
                );
            }
        }
    }

    /// The one confirmed upstream typo — `"Vice Veach"` — lands in the same
    /// canonical region as `"Vice Beach"`, not its own stray region.
    #[test]
    fn vice_veach_typo_maps_to_vice_beach() {
        assert_eq!(canonical_region("Vice Veach"), "Vice Beach");
        assert_eq!(canonical_region("Vice Beach"), "Vice Beach");
    }

    /// A city's own airport/port raw values fold into the city's canonical
    /// region rather than staying separate near-duplicates.
    #[test]
    fn vice_city_airport_and_port_fold_into_vice_city() {
        assert_eq!(
            canonical_region("Vice City International Airport"),
            "Vice City"
        );
        assert_eq!(canonical_region("Port Vice City"), "Vice City");
        assert_eq!(canonical_region("Little Cuba"), "Vice City");
    }

    /// Both raceway-name variants fold into Port Gellhorn's canonical
    /// region.
    #[test]
    fn gellhorn_raceway_variants_fold_into_port_gellhorn() {
        assert_eq!(
            canonical_region("Gellhorn International Raceway"),
            "Port Gellhorn"
        );
        assert_eq!(
            canonical_region("Port Gellhorn International Raceway"),
            "Port Gellhorn"
        );
    }

    /// An address outside the reviewed 55-value list (e.g. introduced by a
    /// future data refresh) falls into "Unregioned" rather than being
    /// trusted verbatim.
    #[test]
    fn unrecognized_raw_address_falls_back_to_unregioned() {
        assert_eq!(canonical_region("Some Brand New Place"), "");
    }
}
