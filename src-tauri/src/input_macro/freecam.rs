//! Flies a camera scene: sends the companion plugin's scripted camera from
//! stop to stop. The plugin moves it evenly along each leg
//! (`vicehook-plugin/freecam.h`), so all this has to get right is when each
//! leg starts. Every leg is timed from the start of the flight rather than
//! from the one before it, so the time commands take never adds up.

use std::time::{Duration, Instant};

use super::control::{Control, End};
use super::scene::CamWaypoint;
use crate::vicehook_plugin::{CamMove, CamPose};

/// A leg is never quicker or slower than this, whatever its timestamps say.
const MIN_LEG: Duration = Duration::from_millis(500);
const MAX_LEG: Duration = Duration::from_secs(30);
/// The camera follows its path a moment behind: this lets it arrive before
/// the picture goes back to the player.
const ARRIVE: Duration = Duration::from_millis(700);
/// Commands in a row the plugin can miss before the flight is called off.
const MAX_FAILURES: usize = 3;

#[derive(Clone, Debug, Default)]
pub struct FlyOptions {
    /// Keep flying the route until this much time has passed. `None` flies it
    /// once.
    pub loop_for: Option<Duration>,
    /// How closely the camera follows its path. `None` is the plugin's own.
    pub ease: Option<f32>,
    /// Fly it like a drone ([`super::scene::Macro::cam_smooth`]).
    pub smooth: bool,
}

/// The plugin's camera, or a test's.
pub(crate) trait Camera {
    fn start(&mut self, at: &CamWaypoint) -> anyhow::Result<()>;
    fn send(&mut self, to: &CamWaypoint, how: CamMove) -> anyhow::Result<()>;
    fn stop(&mut self) -> anyhow::Result<()>;
}

/// Where a stop puts the camera.
pub(crate) fn pose(at: &CamWaypoint) -> CamPose {
    CamPose {
        x: at.x,
        y: at.y,
        z: at.z,
        pitch: at.pitch,
        yaw: at.yaw,
        roll: at.roll,
        looks_at: at.looks_at.map(|s| (s.x, s.y, s.z.unwrap_or(at.z))),
    }
}

fn leg(from: &CamWaypoint, to: &CamWaypoint) -> Duration {
    Duration::from_millis(to.t_ms.saturating_sub(from.t_ms)).clamp(MIN_LEG, MAX_LEG)
}

fn apart(a: &CamWaypoint, b: &CamWaypoint) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt()
}

/// Whether the last stop is about a leg away from the first, as an orbit's
/// is: then a repeat carries straight on instead of cutting back.
fn closes(stops: &[CamWaypoint]) -> bool {
    let longest = stops
        .windows(2)
        .map(|w| apart(&w[0], &w[1]))
        .fold(0.0, f32::max);
    match stops {
        [first, _, .., last] => apart(last, first) <= longest * 1.5,
        _ => false,
    }
}

pub(crate) fn fly(
    stops: &[CamWaypoint],
    options: &FlyOptions,
    control: &Control,
    camera: &mut impl Camera,
) -> End {
    let Some(first) = stops.first() else {
        return End::Failed("the scene has no camera stops to fly to".into());
    };
    if let Some(end) = control.ended() {
        return end;
    }
    if let Err(e) = camera.start(first) {
        return End::Failed(format!("the camera didn't start: {e:#}"));
    }
    let end = follow(stops, options, control, camera);
    if end == End::Superseded {
        return end;
    }
    // Not being able to put the player back matters more than how it ended.
    match camera.stop() {
        Err(e) if !matches!(end, End::Failed(_)) => End::Failed(format!(
            "the camera wasn't given back ({e:#}). Press F10 in the game"
        )),
        _ => end,
    }
}

fn follow(
    stops: &[CamWaypoint],
    options: &FlyOptions,
    control: &Control,
    camera: &mut impl Camera,
) -> End {
    let first = &stops[0];
    let mut due = Instant::now();
    let until = options.loop_for.and_then(|d| due.checked_add(d));
    let over = || until.is_some_and(|t| Instant::now() >= t);
    let mut failures = 0;
    let mut send = |to: &CamWaypoint, how: CamMove| -> Option<End> {
        match camera.send(to, how) {
            Ok(()) => {
                failures = 0;
                None
            }
            Err(e) if format!("{e:#}").contains("not active") => Some(End::Failed(
                "the camera was given back in the game".to_string(),
            )),
            Err(e) => {
                failures += 1;
                (failures >= MAX_FAILURES)
                    .then(|| End::Failed(format!("the plugin stopped answering: {e:#}")))
            }
        }
    };
    loop {
        let mut legs: Vec<(&CamWaypoint, Duration)> = stops
            .windows(2)
            .map(|w| (&w[1], leg(&w[0], &w[1])))
            .collect();
        let back = until.is_some() && closes(stops);
        if back && let Some(&(_, last)) = legs.last() {
            legs.push((first, last));
        }
        for (i, &(to, over_time)) in legs.iter().enumerate() {
            if over() {
                return End::Completed;
            }
            if let Some(end) = control.ended() {
                return end;
            }
            // Commands that had to time out put the flight behind: carry on
            // from here rather than rushing to catch up.
            let now = Instant::now();
            due = due.max(now.checked_sub(MIN_LEG).unwrap_or(now)) + over_time;
            // The next lap starts where this one ends, or cuts back.
            let next = legs.get(i + 1).or(if back { legs.first() } else { None });
            let how = if options.smooth {
                CamMove::Drone(over_time, next.map(|&(at, over)| (pose(at), over)))
            } else {
                CamMove::Glide(over_time)
            };
            if let Some(end) = send(to, how) {
                return end;
            }
            if let Some(end) = control.wait_until(until.map_or(due, |t| due.min(t))) {
                return end;
            }
        }
        let Some(until) = until else {
            return control.wait(ARRIVE).unwrap_or(End::Completed);
        };
        if stops.len() == 1 {
            return control.wait_until(until).unwrap_or(End::Completed);
        }
        if over() {
            return End::Completed;
        }
        if !back && let Some(end) = send(first, CamMove::Cut) {
            return end;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::atomic::Ordering;

    use super::*;

    #[derive(Default)]
    struct Fake {
        log: Vec<String>,
        fails: Option<&'static str>,
        fails_to_start: bool,
        stop_after: Option<(usize, Control)>,
    }

    impl Camera for Fake {
        fn start(&mut self, at: &CamWaypoint) -> anyhow::Result<()> {
            if self.fails_to_start {
                anyhow::bail!("no camera");
            }
            self.log.push(format!("start {}", at.x));
            Ok(())
        }
        fn send(&mut self, to: &CamWaypoint, how: CamMove) -> anyhow::Result<()> {
            if let Some(why) = self.fails {
                anyhow::bail!(why);
            }
            self.log.push(match how {
                CamMove::Glide(over) => format!("{} in {}", to.x, over.as_millis()),
                CamMove::Cut => format!("cut {}", to.x),
                CamMove::Drone(over, next) => format!(
                    "{} in {} then {:?}",
                    to.x,
                    over.as_millis(),
                    next.map(|(at, _)| at.x)
                ),
            });
            if let Some((n, control)) = &self.stop_after
                && self.log.len() > *n
            {
                control.stop.store(true, Ordering::Relaxed);
            }
            Ok(())
        }
        fn stop(&mut self) -> anyhow::Result<()> {
            self.log.push("stop".to_string());
            Ok(())
        }
    }

    fn stop_at(t_ms: u64, x: f32, y: f32) -> CamWaypoint {
        CamWaypoint {
            t_ms,
            x,
            y,
            ..CamWaypoint::default()
        }
    }

    fn line() -> Vec<CamWaypoint> {
        vec![
            stop_at(0, 1.0, 0.0),
            stop_at(500, 2.0, 0.0),
            stop_at(1100, 3.0, 0.0),
        ]
    }

    #[test]
    fn flies_every_leg_on_time_then_gives_the_camera_back() {
        let mut camera = Fake::default();
        let began = Instant::now();
        let end = fly(
            &line(),
            &FlyOptions::default(),
            &Control::for_test(),
            &mut camera,
        );
        assert_eq!(end, End::Completed);
        assert_eq!(camera.log, ["start 1", "2 in 500", "3 in 600", "stop"]);
        assert!(began.elapsed() >= Duration::from_millis(1100) + ARRIVE);
    }

    #[test]
    fn a_line_cuts_back_to_repeat_and_ends_on_time() {
        let mut camera = Fake::default();
        let options = FlyOptions {
            loop_for: Some(Duration::from_millis(1400)),
            ..FlyOptions::default()
        };
        let began = Instant::now();
        let end = fly(&line(), &options, &Control::for_test(), &mut camera);
        assert_eq!(end, End::Completed);
        assert_eq!(
            camera.log,
            [
                "start 1", "2 in 500", "3 in 600", "cut 1", "2 in 500", "stop"
            ]
        );
        assert!(began.elapsed() < Duration::from_millis(1700));
    }

    /// An orbit's last stop is one step from its first.
    #[test]
    fn an_orbit_carries_straight_on() {
        let orbit = [
            stop_at(0, 1.0, 0.0),
            stop_at(500, 0.0, 1.0),
            stop_at(1000, -1.0, 0.0),
            stop_at(1500, 0.0, -1.0),
        ];
        assert!(closes(&orbit));
        assert!(!closes(&line()));
        let mut camera = Fake::default();
        let options = FlyOptions {
            loop_for: Some(Duration::from_millis(1800)),
            ..FlyOptions::default()
        };
        fly(&orbit, &options, &Control::for_test(), &mut camera);
        assert_eq!(camera.log[4], "1 in 500", "{:?}", camera.log);
    }

    #[test]
    fn a_drone_always_knows_where_it_goes_next() {
        let mut camera = Fake::default();
        let options = FlyOptions {
            smooth: true,
            ..FlyOptions::default()
        };
        fly(&line(), &options, &Control::for_test(), &mut camera);
        assert_eq!(
            camera.log,
            [
                "start 1",
                "2 in 500 then Some(3.0)",
                "3 in 600 then None",
                "stop"
            ]
        );
    }

    #[test]
    fn stopping_gives_the_camera_back_but_being_replaced_does_not() {
        let control = Control::for_test();
        let mut camera = Fake {
            stop_after: Some((1, control.clone())),
            ..Fake::default()
        };
        let end = fly(&line(), &FlyOptions::default(), &control, &mut camera);
        assert_eq!(end, End::Stopped);
        assert_eq!(camera.log.last().unwrap(), "stop");

        let mut control = Control::for_test();
        control.mine = 7;
        let mut camera = Fake::default();
        let end = fly(&line(), &FlyOptions::default(), &control, &mut camera);
        assert_eq!(end, End::Superseded);
        assert!(camera.log.is_empty());
    }

    #[test]
    fn failures_say_what_went_wrong() {
        let mut camera = Fake {
            fails: Some("freecam not active -- freecam_start first"),
            ..Fake::default()
        };
        let options = FlyOptions::default();
        let end = fly(&line(), &options, &Control::for_test(), &mut camera);
        assert_eq!(
            end,
            End::Failed("the camera was given back in the game".into())
        );
        let mut camera = Fake {
            fails_to_start: true,
            ..Fake::default()
        };
        let end = fly(&line(), &options, &Control::for_test(), &mut camera);
        assert!(matches!(end, End::Failed(why) if why.contains("no camera")));
        assert!(camera.log.is_empty(), "nothing to give back");
        assert!(matches!(
            fly(&[], &options, &Control::for_test(), &mut camera),
            End::Failed(_)
        ));
    }
}
