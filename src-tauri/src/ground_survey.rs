//! Finds how high a camera flight planned on the map has to fly.
//!
//! The game only knows the ground around where the player is, so the plugin
//! takes them to every stop once and says how high the ground is there and
//! what stands along the way (`survey_ground`). From that the flight keeps its
//! height above the ground, goes over anything it would hit, and never climbs
//! or drops suddenly. The heights are saved with the scene, so every run
//! flies exactly the same path.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use anyhow::{Context, Result, bail};

use crate::{
    input_macro::{CamTarget, CamWaypoint},
    vicehook_plugin::{self as plugin, Surface},
};

/// Metres between the camera and the highest thing below it.
const CLEARANCE: f32 = 6.0;
/// Metres up or down for each metre along.
const STEEPEST: f32 = 0.5;

fn apart(a: &CamWaypoint, b: &CamWaypoint) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// How much of what stands around a spot the camera should watch counts.
const AROUND_A_SPOT: f32 = 12.0;

/// What's been measured since the app started. Trying a route again after a
/// small change, or saving it, only visits what's new.
static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
/// By the plugin's folder and what was asked.
type Known = HashMap<(PathBuf, [i32; 5]), Surface>;

fn measure(
    dir: &Path,
    at: (f32, f32),
    way: (f32, f32),
    reach: f32,
    step: (usize, usize),
) -> Result<Surface> {
    let asked = [at.0, at.1, way.0 * 10.0, way.1 * 10.0, reach].map(|v| (v * 10.0).round() as i32);
    let key = (dir.to_path_buf(), asked);
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(found) = known().as_ref().and_then(|k| k.get(&key)) {
        return Ok(*found);
    }
    let found = plugin::survey_ground(dir, at, way, reach, step)?;
    known().get_or_insert_default().insert(key, found);
    Ok(found)
}

/// Visits every stop. `wanted` is asked before each one.
pub fn survey(
    dir: &Path,
    stops: &[CamWaypoint],
    wanted: impl Fn() -> bool,
) -> Result<Vec<CamWaypoint>> {
    let home = plugin::get_position(dir)?;
    let found = visit(dir, stops, &wanted);
    let spot = watched(dir, stops, wanted);
    // Back where they were, whatever happened.
    let _ = plugin::teleport(dir, home.0, home.1, home.2, Some(home.3));
    let mut out = heights(stops, &found?);
    if let Some(z) = spot? {
        for at in out.iter_mut().filter_map(|s| s.looks_at.as_mut()) {
            at.z = Some(z);
        }
    }
    Ok(out)
}

/// How high the middle of what the camera watches is: a tower fills the
/// picture from its middle, not from its foot.
fn watched(dir: &Path, stops: &[CamWaypoint], wanted: impl Fn() -> bool) -> Result<Option<f32>> {
    let Some(CamTarget { x, y, z: None }) = stops.first().and_then(|s| s.looks_at) else {
        return Ok(None);
    };
    if !wanted() {
        bail!("called off");
    }
    let found = measure(
        dir,
        (x, y),
        (1.0, 0.0),
        AROUND_A_SPOT,
        (stops.len(), stops.len()),
    )
    .context("the spot it looks at")?;
    Ok(Some((found.z + found.top) / 2.0 + 1.0))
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
            measure(dir, (at.x, at.y), way, reach, (i + 1, stops.len()))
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
    fn a_watched_tower_is_seen_from_its_middle() {
        let dir = tempfile::tempdir().unwrap();
        let mut stops = line(2);
        for stop in &mut stops {
            stop.x = 5_000.0; // nowhere another test has been
            stop.looks_at = Some(CamTarget {
                x: 5_100.0,
                y: 0.0,
                z: None,
            });
        }
        let answer = r#"{"ok":true,"x":1,"y":2,"z":10,"top":40,"heading":0.5}"#;
        let plugin = plugin::fake_plugin(dir.path().to_path_buf(), 5, answer);
        let out = survey(dir.path(), &stops, || true).unwrap();
        assert!(out.iter().all(|s| s.looks_at.unwrap().z == Some(26.0)));
        assert_eq!(plugin.join().unwrap().len(), 5);
        // Again: only where the player is, and bringing them back. The last
        // command is still there, and a new stand-in would answer it.
        std::fs::remove_file(dir.path().join("vicebench-command.json")).unwrap();
        let plugin = plugin::fake_plugin(dir.path().to_path_buf(), 2, answer);
        assert_eq!(survey(dir.path(), &stops, || true).unwrap(), out);
        plugin.join().unwrap();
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
