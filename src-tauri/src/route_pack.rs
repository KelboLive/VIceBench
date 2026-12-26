//! The bundled route pack: a versioned folder of route files (like
//! `reference-scenes`, but for routes) that ships with the app and that anyone
//! can extend. Installing copies them into the user's scenes folder alongside
//! their own recordings. New routes are planned on the map in the Scenes tab.
//!
//! A route is a [`Macro`] with `waypoints` filled and `events` empty: the
//! closed-loop drive steers along the waypoints using the companion plugin's
//! `get_position` feedback, so there is no recorded input to replay. The
//! waypoint list is route metadata, not replayed input — the same rule scout
//! waypoints follow (see [`crate::input_macro::Waypoint`]: they don't change
//! `content_hash`, which hashes only the timed events).

use std::path::Path;

use anyhow::Result;

/// Copies every bundled route file in `pack_dir` into `scenes_dir`, skipping
/// (not overwriting) any route whose target file is already taken — keeping
/// the user's own version of a route they recorded or edited is more useful
/// than silently clobbering it with the shipped one. Returns
/// `(installed, skipped_names)`. A missing or empty `pack_dir` is not an error
/// — it just means this build doesn't have any routes bundled yet, which is the
/// common case until someone commits route files to `route-pack/`.
///
/// Bundled routes are NOT stamped `reference`: a route is a path for the
/// closed-loop drive, not one of the scenes the reference suite runs.
pub fn install_route_pack(pack_dir: &Path, scenes_dir: &Path) -> Result<(usize, Vec<String>)> {
    crate::scene_templates::install_pack(pack_dir, scenes_dir, |_| {})
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::install_route_pack;
    use crate::input_macro::{Macro, Waypoint};

    fn wp(x: f32, z: f32, heading: f32) -> Waypoint {
        Waypoint {
            t_ms: 0,
            x,
            y: 0.0,
            z,
            heading,
        }
    }

    fn route(name: &str, waypoints: &[Waypoint]) -> Macro {
        Macro {
            name: name.to_string(),
            category: "Driving (route)".to_string(),
            waypoints: waypoints.to_vec(),
            ..Macro::default()
        }
    }

    /// A bundled route installs into the scenes folder and keeps its waypoints.
    #[test]
    fn install_route_pack_copies_route_files() {
        let scenes = tempfile::tempdir().unwrap();
        let pack = tempfile::tempdir().unwrap();

        route("Downtown Loop", &[wp(0.0, 0.0, 0.0), wp(10.0, 10.0, 0.0)])
            .save(pack.path())
            .unwrap();

        let (installed, skipped) = install_route_pack(pack.path(), scenes.path()).unwrap();
        assert_eq!(installed, 1);
        assert!(skipped.is_empty());

        let list = Macro::list(scenes.path());
        assert_eq!(list.len(), 1);
        let (_, route) = &list[0];
        assert_eq!(route.name, "Downtown Loop");
        assert_eq!(route.waypoints.len(), 2);
    }

    /// A route whose target file is already taken is skipped, not fatal to the
    /// whole pack — the same filename-keyed skip the reference pack uses (M7):
    /// one collision never sinks the rest of the pack.
    #[test]
    fn a_colliding_bundled_route_is_skipped_not_fatal_to_the_whole_pack() {
        let scenes = tempfile::tempdir().unwrap();
        let pack = tempfile::tempdir().unwrap();

        // The user already saved "Downtown Loop".
        route("Downtown Loop", &[wp(0.0, 0.0, 0.0)])
            .save(scenes.path())
            .unwrap();

        // The pack ships a colliding "Downtown Loop" plus a clean "Coast Run".
        route("Downtown Loop", &[wp(5.0, 5.0, 0.0)])
            .save(pack.path())
            .unwrap();
        route("Coast Run", &[wp(1.0, 1.0, 0.0)])
            .save(pack.path())
            .unwrap();

        let (installed, skipped) = install_route_pack(pack.path(), scenes.path()).unwrap();
        assert_eq!(installed, 1, "only the non-colliding route may install");
        assert_eq!(skipped, vec!["Downtown Loop".to_string()]);

        // The user's version survives (still the first waypoint they saved),
        // and the clean route installs.
        let list = Macro::list(scenes.path());
        assert_eq!(list.len(), 2);
        let downtown = list
            .iter()
            .find(|(_, m)| m.name == "Downtown Loop")
            .map(|(_, m)| m)
            .unwrap();
        assert_eq!(downtown.waypoints.len(), 1, "the user's route is untouched");
    }

    /// A missing or empty pack is not an error — it just means no routes are
    /// bundled yet.
    #[test]
    fn a_missing_or_empty_pack_installs_nothing() {
        let scenes = tempfile::tempdir().unwrap();
        let missing = std::path::Path::new("/nonexistent/route-pack");
        let (installed, skipped) = install_route_pack(missing, scenes.path()).unwrap();
        assert_eq!(installed, 0);
        assert!(skipped.is_empty());

        let empty = tempfile::tempdir().unwrap();
        let (installed, skipped) = install_route_pack(empty.path(), scenes.path()).unwrap();
        assert_eq!(installed, 0);
        assert!(skipped.is_empty());
    }
}
