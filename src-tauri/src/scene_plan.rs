//! Scenes planned on the map: a drive, a walk or a camera flight through
//! points clicked on it. The map screen draws the line
//! (`frontend/src/tabs/scenes/planner`); this turns it into a scene.
//!
//! A map has no heights. A drive starts on the nearest road and a walk on the
//! ground, both found by the plugin when the scene is set up. A flight's
//! heights are measured once, the first time it's flown
//! ([`crate::ground_survey`]), and kept in the scene.

use anyhow::{Result, bail};
use serde::Deserialize;

use crate::input_macro::{CamWaypoint, DriveStyle, Macro, SceneState, Waypoint};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum PlanKind {
    Drive,
    Walk,
    Fly,
}

/// A point of the line, in the game's own coordinates.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct PlanPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ScenePlan {
    pub name: String,
    pub kind: PlanKind,
    /// The whole line, start to finish. For a drive these are the places to
    /// drive through, for a flight the stops the camera glides between.
    pub path: Vec<PlanPoint>,
    /// Metres a second.
    pub speed: f32,
    /// How a drive is driven.
    pub style: DriveStyle,
    /// A drive's vehicle, by its name in the catalog.
    pub vehicle: Option<String>,
    /// A flight's metres above the ground.
    pub height: f32,
    /// Degrees a flight's camera looks up (+) or down (-).
    pub tilt: f32,
    /// A weather id, or empty for whatever it is at the time.
    pub weather: String,
}

/// More than this is a mistake, and every one of a flight's is a visit.
const MAX_POINTS: usize = 400;
/// The map is about 15 by 19 km, centred near 0, 0.
const EDGE: f32 = 12_000.0;

fn apart(a: PlanPoint, b: PlanPoint) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// Which way `b` is from `a`, as the game counts: 0 is north, growing to the
/// west, in radians.
fn bearing(a: PlanPoint, b: PlanPoint) -> f32 {
    (a.x - b.x).atan2(b.y - a.y)
}

pub fn build(plan: &ScenePlan) -> Result<Macro> {
    // Two points in one place have no direction between them.
    let mut path: Vec<PlanPoint> = Vec::with_capacity(plan.path.len());
    for &p in &plan.path {
        if !(p.x.abs() <= EDGE && p.y.abs() <= EDGE) {
            bail!("one of the points isn't on the map");
        }
        if path.last().is_none_or(|&last| apart(last, p) > 0.5) {
            path.push(p);
        }
    }
    if path.len() < 2 {
        bail!("it needs a start and a finish");
    }
    if path.len() > MAX_POINTS {
        bail!("it's too long. Use fewer points");
    }
    if !plan.speed.is_finite() || plan.speed <= 0.0 {
        bail!("it needs a speed");
    }

    let mut state = SceneState {
        x: path[0].x,
        y: path[0].y,
        heading: bearing(path[0], path[1]),
        from_map: true,
        weather: plan.weather.clone(),
        weather_frozen: !plan.weather.is_empty(),
        // Every run the same: nobody is chased or killed on the way.
        clear_wanted_level: true,
        invincible: true,
        ..SceneState::default()
    };
    let mut scene = Macro {
        name: plan.name.trim().to_string(),
        ..Macro::default()
    };

    let mut metres = 0.0;
    let mut timed = Vec::with_capacity(path.len());
    for (i, &at) in path.iter().enumerate() {
        if i > 0 {
            metres += apart(path[i - 1], at);
        }
        let before = path[i.saturating_sub(1)];
        let after = path[(i + 1).min(path.len() - 1)];
        let t_ms = (metres / plan.speed * 1000.0) as u64;
        timed.push((t_ms, at, bearing(before, after)));
    }

    match plan.kind {
        PlanKind::Fly => {
            scene.category = "Freecam".to_string();
            scene.cam_waypoints = timed
                .into_iter()
                .map(|(t_ms, at, heading)| CamWaypoint {
                    t_ms,
                    x: at.x,
                    y: at.y,
                    pitch: plan.tilt.clamp(-89.0, 89.0),
                    yaw: heading.to_degrees(),
                    above_ground: Some(plan.height.clamp(2.0, 500.0)),
                    ..CamWaypoint::default()
                })
                .collect();
        }
        PlanKind::Drive | PlanKind::Walk => {
            scene.on_foot = plan.kind == PlanKind::Walk;
            scene.category = if scene.on_foot { "Walking" } else { "Driving" }.to_string();
            scene.waypoints = timed
                .into_iter()
                .map(|(t_ms, at, heading)| Waypoint {
                    t_ms,
                    x: at.x,
                    y: at.y,
                    z: 0.0,
                    heading,
                })
                .collect();
        }
    }
    if plan.kind == PlanKind::Drive {
        let name = plan.vehicle.as_deref().map(str::trim).unwrap_or_default();
        if name.is_empty() {
            bail!("a drive needs a vehicle");
        }
        state.vehicle_model_key =
            Some(crate::vehicle_catalog::resolve(name).map_err(|e| anyhow::anyhow!(e))?);
        state.vehicle_name = Some(name.to_string());
        state.seated = true;
        scene.drive_style = plan.style;
    }
    scene.scene_state = Some(state);
    Ok(scene)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn plan(kind: PlanKind, path: &[(f32, f32)]) -> ScenePlan {
        ScenePlan {
            name: " Beach run ".into(),
            kind,
            path: path.iter().map(|&(x, y)| PlanPoint { x, y }).collect(),
            speed: 10.0,
            style: DriveStyle::Fast,
            vehicle: Some(crate::vehicle_catalog::all()[0].name.clone()),
            height: 30.0,
            tilt: -10.0,
            weather: String::new(),
        }
    }

    #[test]
    fn a_drive_starts_at_the_wheel_facing_the_route() {
        let scene = build(&plan(
            PlanKind::Drive,
            &[(0.0, 0.0), (300.0, 0.0), (300.0, 300.0)],
        ))
        .unwrap();
        let state = scene.scene_state.as_ref().unwrap();
        assert!(state.seated && state.from_map && state.height_unknown());
        assert!(state.vehicle_model_key.is_some());
        // East, counting west from north.
        assert!((state.heading + std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        assert_eq!(scene.name, "Beach run");
        assert_eq!(scene.drive_style, DriveStyle::Fast);
        assert!(!scene.on_foot && scene.cam_waypoints.is_empty());
        let times: Vec<u64> = scene.waypoints.iter().map(|w| w.t_ms).collect();
        assert_eq!(times, [0, 30_000, 60_000]);
    }

    #[test]
    fn a_walk_has_no_vehicle() {
        let scene = build(&plan(PlanKind::Walk, &[(0.0, 0.0), (0.0, 50.0)])).unwrap();
        let state = scene.scene_state.as_ref().unwrap();
        assert!(scene.on_foot && !state.seated);
        assert_eq!(state.vehicle_model_key, None);
        assert_eq!(state.heading, 0.0);
    }

    #[test]
    fn a_flight_looks_where_it_goes_and_still_needs_its_heights() {
        let scene = build(&plan(
            PlanKind::Fly,
            &[(0.0, 0.0), (0.0, 100.0), (-100.0, 100.0)],
        ))
        .unwrap();
        assert!(scene.waypoints.is_empty() && scene.needs_heights());
        let yaws: Vec<f32> = scene.cam_waypoints.iter().map(|w| w.yaw.round()).collect();
        assert_eq!(yaws, [0.0, 45.0, 90.0]);
        assert_eq!(scene.cam_waypoints[1].pitch, -10.0);
    }

    #[test]
    fn says_what_is_missing() {
        for (path, why) in [
            (&[(0.0, 0.0), (0.0, 0.1)][..], "start and a finish"),
            (&[(0.0, 0.0), (99_999.0, 0.0)], "on the map"),
            (&[(0.0, 0.0), (f32::NAN, 0.0)], "on the map"),
        ] {
            let e = build(&plan(PlanKind::Walk, path)).unwrap_err();
            assert!(e.to_string().contains(why), "{e}");
        }
        let mut no_car = plan(PlanKind::Drive, &[(0.0, 0.0), (9.0, 0.0)]);
        no_car.vehicle = None;
        assert!(
            build(&no_car)
                .unwrap_err()
                .to_string()
                .contains("a vehicle")
        );
    }

    /// The new marks are part of what makes two scenes the same, and survive
    /// the trip to disk.
    #[test]
    fn keeps_its_marks_on_disk() {
        let walk = build(&plan(PlanKind::Walk, &[(0.0, 0.0), (0.0, 50.0)])).unwrap();
        let read: Macro = serde_json::from_str(&serde_json::to_string(&walk).unwrap()).unwrap();
        assert!(read.on_foot && read.scene_state.as_ref().unwrap().from_map);
        assert_eq!(read.scene_fingerprint(), walk.scene_fingerprint());
        let driven = Macro {
            on_foot: false,
            fingerprint_cache: Default::default(),
            ..walk.clone()
        };
        assert_ne!(driven.scene_fingerprint(), walk.scene_fingerprint());
    }
}
