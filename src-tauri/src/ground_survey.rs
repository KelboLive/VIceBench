//! Finds how high a camera flight planned on the map has to fly.
//!
//! The game only knows the ground around where the player is, so the plugin
//! takes them to every stop once and says how high the ground is there and
//! what stands along the way (`survey_ground`). From that the flight keeps its
//! height above the ground, goes over anything it would hit, and never climbs
//! or drops suddenly. The heights are saved with the scene, so every run
//! flies exactly the same path.

use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::{
    input_macro::CamWaypoint,
    vicehook_plugin::{self as plugin, Surface},
};

/// Metres between the camera and the highest thing below it.
const CLEARANCE: f32 = 6.0;
/// Metres up or down for each metre along.
const STEEPEST: f32 = 0.5;

fn apart(a: &CamWaypoint, b: &CamWaypoint) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// Visits every stop. `wanted` is asked before each one.
pub fn survey(
    dir: &Path,
    stops: &[CamWaypoint],
    wanted: impl Fn() -> bool,
) -> Result<Vec<CamWaypoint>> {
    let home = plugin::get_position(dir)?;
    let found = visit(dir, stops, wanted);
    // Back where they were, whatever happened.
    let _ = plugin::teleport(dir, home.0, home.1, home.2, Some(home.3));
    Ok(heights(stops, &found?))
}

fn visit(dir: &Path, stops: &[CamWaypoint], wanted: impl Fn() -> bool) -> Result<Vec<Surface>> {
    let mut found = Vec::with_capacity(stops.len());
    for (i, at) in stops.iter().enumerate() {
        if !wanted() {
            bail!("called off");
        }
        let before = &stops[i.saturating_sub(1)];
        let after = &stops[(i + 1).min(stops.len() - 1)];
        let long = apart(before, after).max(1.0);
        let way = ((after.x - before.x) / long, (after.y - before.y) / long);
        // Half way to the next stop: that one looks at the other half.
        let reach = apart(before, at).max(apart(at, after)) / 2.0 + CLEARANCE;
        found.push(
            plugin::survey_ground(dir, (at.x, at.y), way, reach)
                .with_context(|| format!("point {} of {}", i + 1, stops.len()))?,
        );
    }
    Ok(found)
}

fn heights(stops: &[CamWaypoint], ground: &[Surface]) -> Vec<CamWaypoint> {
    let mut out = stops.to_vec();
    for (i, stop) in out.iter_mut().enumerate() {
        // The line to a neighbour passes what stands beside the neighbour.
        let near = &ground[i.saturating_sub(1)..(i + 2).min(ground.len())];
        let top = near.iter().map(|s| s.top).fold(f32::MIN, f32::max);
        let above = stop.above_ground.take().unwrap_or(CLEARANCE);
        stop.z = (ground[i].z + above).max(top + CLEARANCE);
    }
    // Climb early rather than steeply. Only ever upwards, so what was clear
    // stays clear.
    for i in 1..out.len() {
        out[i].z = out[i]
            .z
            .max(out[i - 1].z - STEEPEST * apart(&out[i - 1], &out[i]));
    }
    for i in (1..out.len()).rev() {
        out[i - 1].z = out[i - 1]
            .z
            .max(out[i].z - STEEPEST * apart(&out[i - 1], &out[i]));
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn line(n: usize) -> Vec<CamWaypoint> {
        (0..n)
            .map(|i| CamWaypoint {
                t_ms: i as u64 * 10_000,
                y: i as f32 * 100.0,
                above_ground: Some(20.0),
                ..CamWaypoint::default()
            })
            .collect()
    }

    fn flat(z: f32) -> Surface {
        Surface { z, top: z }
    }

    #[test]
    fn keeps_its_height_over_a_hill() {
        let ground = [flat(0.0), flat(30.0), flat(10.0)];
        let z: Vec<f32> = heights(&line(3), &ground).iter().map(|s| s.z).collect();
        assert_eq!(z, [36.0, 50.0, 36.0]); // over the hill beside them
    }

    #[test]
    fn goes_over_a_tower_without_a_jolt() {
        let mut ground = vec![flat(0.0); 9];
        ground[4].top = 150.0;
        let out = heights(&line(9), &ground);
        assert!(out[3..=5].iter().all(|s| s.z == 156.0));
        for pair in out.windows(2) {
            assert!((pair[0].z - pair[1].z).abs() <= STEEPEST * 100.0 + 0.01);
        }
        assert!(out.iter().all(|s| s.above_ground.is_none()));
        assert_eq!(out[0].z, 20.0);
    }

    #[test]
    fn asks_about_every_stop_and_brings_the_player_home() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = plugin::fake_plugin(
            dir.path().to_path_buf(),
            4,
            r#"{"ok":true,"x":1,"y":2,"z":10,"top":40,"heading":0.5}"#,
        );
        let out = survey(dir.path(), &line(2), || true).unwrap();
        assert_eq!((out[0].z, out[1].z), (46.0, 46.0));
        let asked = plugin.join().unwrap();
        assert!(asked[1].contains("survey_ground") && asked[1].contains("\"reach\""));
        assert!(asked[3].contains("teleport") && asked[3].contains("\"z\":10"));
    }
}
