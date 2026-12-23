//! Per-install persistence for the location catalog's promotion state: which
//! bundled [`crate::location_catalog`] rows have earned ViceBench's own
//! `Confirmed` status, as opposed to the default `Approximate` every row
//! starts at. Stored as plain JSON next to the executable
//! (`vicebench-confirmed-locations.json`), same atomic-write convention as
//! [`crate::app_config::AppConfig`] — but a separate file and a separate
//! struct, not a new field on `AppConfig`: the bundled catalog is static,
//! shipped, read-only data, while this is per-install state that only ever
//! grows as the person actually runs scenes, so it has nothing to do with
//! app configuration and nothing to gain from living in the same file.
//!
//! ## The promotion rule, precisely
//!
//! A location is promoted from Approximate to Confirmed only when BOTH of
//! the following hold for one checkpointed run that used it:
//! 1. `apply_checkpoint`'s landing verification
//!    ([`crate::checkpoint::apply_checkpoint`]'s call to its internal
//!    `verify_scene_landed`) succeeded — the player's read-back position
//!    actually matched the captured coordinate within tolerance.
//! 2. The run went through the manual "in position?" confirm gate
//!    (`commands::confirm_checkpoint`), not the auto-confirm settle path
//!    (`App::settle_complete_start`). Auto-confirmed runs never promote a
//!    location on their own, however many times they succeed.
//!
//! This is deliberately a weak, honest proxy for "someone actually looked at
//! this place and it was fine" — landing verification alone only proves the
//! teleport mechanically landed (it would not catch "technically landed, but
//! underwater"), and the manual gate is the best substitute this app has for
//! a human actually looking at the screen before the run started. See
//! `App::confirm_checkpoint_inner`'s call site for where the two conditions
//! are actually checked together.

use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, Serialize};

/// One confirmed location: when it was promoted (RFC3339 local time) — kept
/// for anyone auditing the store by hand; nothing currently reads it back
/// besides "is this id present at all".
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConfirmedLocation {
    pub confirmed_at: String,
}

/// The whole store: every confirmed location, keyed by its catalog
/// [`crate::location_catalog::LocationRow::source_id`]. A location not in
/// this map is Approximate — the default every bundled row starts at and the
/// only state ever written to disk is a promotion, never a demotion (nothing
/// in the app currently un-confirms one).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfirmedLocations {
    #[serde(default)]
    pub confirmed: BTreeMap<String, ConfirmedLocation>,

    /// The path this store was loaded from, so a later [`Self::save`] (and
    /// thus [`Self::confirm`]) writes back to the same file instead of
    /// recomputing [`Self::store_path`] — which, under `#[cfg(test)]`, is a
    /// process-wide [`TEST_STORE_PATH`] override that a *different* test can
    /// have already set to its own directory by the time this one runs.
    /// Never serialized: a loaded-from-disk store carries no path, it's set
    /// by [`Self::load_from`] right after.
    #[serde(skip)]
    path: PathBuf,
}

/// Test-only override for [`ConfirmedLocations::store_path`], mirroring
/// [`crate::app_config::set_test_config_path`] so a persisting test never
/// touches a real `vicebench-confirmed-locations.json` next to the test
/// binary.
#[cfg(test)]
static TEST_STORE_PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

#[cfg(test)]
pub(crate) fn set_test_store_path(path: PathBuf) {
    let _ = TEST_STORE_PATH.set(path);
}

impl ConfirmedLocations {
    fn store_path() -> PathBuf {
        #[cfg(test)]
        if let Some(path) = TEST_STORE_PATH.get().cloned() {
            return path;
        }
        std::env::current_exe()
            .ok()
            .and_then(|p| {
                p.parent()
                    .map(|p| p.join("vicebench-confirmed-locations.json"))
            })
            .unwrap_or_else(|| PathBuf::from("vicebench-confirmed-locations.json"))
    }

    /// Loads the store, defaulting to empty on a missing file OR a corrupt
    /// one — unlike [`crate::app_config::AppConfig::load`] this never warns
    /// the user: losing a promotion's confirmed status just means the
    /// location is treated as Approximate again (the same safe default it
    /// shipped with), not a lost setting.
    pub fn load() -> Self {
        Self::load_from(&Self::store_path())
    }

    fn load_from(path: &std::path::Path) -> Self {
        let mut store: Self = std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        store.path = path.to_path_buf();
        store
    }

    /// True when `source_id` has been promoted to Confirmed.
    pub fn is_confirmed(&self, source_id: &str) -> bool {
        self.confirmed.contains_key(source_id)
    }

    /// Promotes `source_id` to Confirmed as of `confirmed_at`, then persists
    /// the store. A no-op re-promotion (already confirmed) still re-saves
    /// with the new timestamp — simplest behavior, and promotion is rare
    /// enough that re-writing the file is free.
    pub fn confirm(&mut self, source_id: &str, confirmed_at: String) -> Result<(), String> {
        self.confirmed
            .insert(source_id.to_string(), ConfirmedLocation { confirmed_at });
        self.save()
    }

    /// Persists to the path this store was [`Self::load`]ed/[`Self::load_from`]ed
    /// from, falling back to [`Self::store_path`] only for a store that was
    /// never loaded (e.g. a fresh [`Default`] used before the real load
    /// completes).
    pub fn save(&self) -> Result<(), String> {
        let path = if self.path.as_os_str().is_empty() {
            Self::store_path()
        } else {
            self.path.clone()
        };
        self.save_to(&path)
    }

    fn save_to(&self, path: &std::path::Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Couldn't save confirmed locations: {e}"))?;
        crate::store_util::write_atomic(path, text.as_bytes())
            .map_err(|e| format!("Couldn't write the confirmed-locations file: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_fresh_store_confirms_nothing() {
        let store = ConfirmedLocations::default();
        assert!(!store.is_confirmed("gtadb:L1"));
    }

    #[test]
    fn confirm_persists_and_is_confirmed_reflects_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vicebench-confirmed-locations.json");

        let mut store = ConfirmedLocations::load_from(&path);
        assert!(!store.is_confirmed("gtadb:L1"));
        store
            .confirm("gtadb:L1", "2026-12-23T00:00:00+00:00".to_string())
            .unwrap();
        assert!(store.is_confirmed("gtadb:L1"));

        let reloaded = ConfirmedLocations::load_from(&path);
        assert!(reloaded.is_confirmed("gtadb:L1"));
        assert!(!reloaded.is_confirmed("gtadb:L2"));
    }

    #[test]
    fn load_from_a_missing_file_is_empty_not_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("does-not-exist.json");
        let store = ConfirmedLocations::load_from(&path);
        assert!(!store.is_confirmed("anything"));
    }

    #[test]
    fn load_from_a_corrupt_file_falls_back_to_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vicebench-confirmed-locations.json");
        std::fs::write(&path, b"{ not json").unwrap();
        let store = ConfirmedLocations::load_from(&path);
        assert!(!store.is_confirmed("anything"));
    }

    #[test]
    fn save_writes_atomically_with_no_leftover_tmp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vicebench-confirmed-locations.json");
        let store = ConfirmedLocations::default();
        store.save_to(&path).unwrap();
        assert!(path.exists());
        assert!(
            !dir.path()
                .join("vicebench-confirmed-locations.json.tmp")
                .exists()
        );
    }
}
