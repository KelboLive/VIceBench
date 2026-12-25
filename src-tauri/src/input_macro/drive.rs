//! Drives a route: hands the player's car to the game's own driver
//! (`vicehook-plugin/auto_drive.h`), which follows the roads from one point of
//! the route to the next. A route on foot goes the same way, with the player
//! walked by the game's own path-finding (`vicehook-plugin/auto_walk.h`).
//!
//! The points are the ones recorded a few times a second while someone drove,
//! or a list from a route pack. Only one every [`Gait::spacing`] metres is used:
//! that's enough to keep to the same streets, and the driver isn't given a new
//! errand every second.
//!
//! A drive is handed over whole: the plugin goes from point to point by itself,
//! every frame, so the car never slows down for one. A walk, and a drive with a
//! plugin from before it could do that, is sent on from here point by point.

use std::time::{Duration, Instant};

use super::control::{Control, End};
use super::scene::{DriveStyle, SceneState, Waypoint};
use crate::vicehook_plugin::DriveProgress;

/// How finely a route is followed.
struct Gait {
    /// Metres between the points used.
    spacing: f32,
    /// Metres before a point where the next one takes over.
    hand_over: f32,
    /// Metres a second, slowest and fastest.
    pace: (f32, f32),
}
/// The driver eases off 80 m before a point.
const DRIVING: Gait = Gait {
    spacing: 150.0,
    hand_over: 100.0,
    pace: (8.0, 60.0),
};
/// For a plugin that follows the route itself.
const WHOLE: Gait = Gait {
    spacing: 80.0,
    hand_over: 40.0,
    pace: DRIVING.pace,
};
const WALKING: Gait = Gait {
    spacing: 20.0,
    hand_over: 5.0,
    pace: (1.0, 7.0),
};
const CHECK: Duration = Duration::from_millis(250);
const MAX_FAILURES: usize = 3;
/// Metres a second, when the route doesn't say how fast it was driven.
const DEFAULT_SPEED: f32 = 15.0;

#[derive(Clone, Debug, Default)]
pub struct DriveOptions {
    /// Keep going round the route until this much time has passed. `None`
    /// drives it once.
    pub loop_for: Option<Duration>,
    pub on_foot: bool,
    pub style: DriveStyle,
    /// Put the player at the start of the route first. A benchmark has done
    /// that already.
    pub start: Option<SceneState>,
}

impl DriveOptions {
    fn gait(&self) -> &'static Gait {
        if self.on_foot { &WALKING } else { &DRIVING }
    }
}

/// The game's driver, or a test's.
pub(crate) trait Wheel {
    fn go(&mut self, to: &Waypoint, speed: f32) -> anyhow::Result<()>;
    /// The whole route at once. `false` when it has to be sent on point by
    /// point instead.
    fn follow(&mut self, _route: &[&Waypoint], _speed: f32, _looped: bool) -> anyhow::Result<bool> {
        Ok(false)
    }
    fn progress(&mut self) -> anyhow::Result<DriveProgress>;
    fn stop(&mut self) -> anyhow::Result<()>;
}

/// On the map: the third number is the height.
fn apart(a: &Waypoint, b: &Waypoint) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// The points to send the car to, in order.
fn errands<'a>(route: &'a [Waypoint], gait: &Gait) -> Vec<&'a Waypoint> {
    let (Some(mut from), Some(last)) = (route.first(), route.last()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for at in route {
        if apart(from, at) >= gait.spacing {
            out.push(at);
            from = at;
        }
    }
    // The end always counts. One just short of it would only be in the way.
    if out
        .last()
        .is_some_and(|at: &&Waypoint| apart(at, last) < gait.hand_over)
    {
        out.pop();
    }
    out.push(last);
    out
}

/// How fast it was driven when it was recorded.
fn pace(route: &[Waypoint], gait: &Gait) -> f32 {
    let metres: f32 = route.windows(2).map(|w| apart(&w[0], &w[1])).sum();
    match (route.first(), route.last()) {
        (Some(a), Some(b)) if b.t_ms > a.t_ms => {
            (metres / ((b.t_ms - a.t_ms) as f32 / 1000.0)).clamp(gait.pace.0, gait.pace.1)
        }
        _ => DEFAULT_SPEED.min(gait.pace.1),
    }
}

pub(crate) fn drive(
    route: &[Waypoint],
    options: &DriveOptions,
    control: &Control,
    wheel: &mut impl Wheel,
) -> End {
    if route.is_empty() {
        return End::Failed("the scene has no route to drive".into());
    }
    let end = follow(route, options, control, wheel);
    if !matches!(end, End::Superseded) {
        // Already stopped, most of the time. Nothing useful to say if not.
        let _ = wheel.stop();
    }
    end
}

fn follow(
    route: &[Waypoint],
    options: &DriveOptions,
    control: &Control,
    wheel: &mut impl Wheel,
) -> End {
    let until = options.loop_for.and_then(|d| Instant::now().checked_add(d));
    let gait = options.gait();
    let speed = pace(route, gait);
    if !options.on_foot {
        let whole = errands(route, &WHOLE);
        // Where it starts too: that's the way it faces, and a lap's end.
        let whole: Vec<&Waypoint> = route.first().into_iter().chain(whole).collect();
        match wheel.follow(&whole, speed, until.is_some()) {
            Ok(true) => return watch(until, control, wheel),
            Ok(false) => {}
            Err(e) if format!("{e:#}").contains("already there") => {
                // The whole route is one spot: stay on it.
                return match until {
                    Some(until) => control.wait_until(until).unwrap_or(End::Completed),
                    None => End::Completed,
                };
            }
            Err(e) => return End::Failed(format!("{e:#}")),
        }
    }
    let mut errands = errands(route, gait);
    if until.is_some() && apart(&route[0], errands[errands.len() - 1]) > gait.hand_over {
        errands.push(&route[0]); // and round again
    }
    let mut skipped = 0;
    let mut failures = 0;
    for (n, to) in errands.iter().cycle().enumerate() {
        if until.is_none() && n == errands.len() {
            return End::Completed;
        }
        if let Some(end) = control.ended() {
            return end;
        }
        let last = until.is_none() && n + 1 == errands.len();
        match wheel.go(to, speed) {
            Ok(()) => skipped = 0,
            Err(e) if format!("{e:#}").contains("already there") => {
                skipped += 1;
                if skipped < errands.len() {
                    continue;
                }
                // The whole route is one spot: stay on it.
                return match until {
                    Some(until) => control.wait_until(until).unwrap_or(End::Completed),
                    None => End::Completed,
                };
            }
            Err(e) => return End::Failed(format!("{e:#}")),
        }
        loop {
            let check = Instant::now() + CHECK;
            if let Some(end) = control.wait_until(until.map_or(check, |t| check.min(t))) {
                return end;
            }
            if until.is_some_and(|t| Instant::now() >= t) {
                return End::Completed;
            }
            match wheel.progress() {
                Ok(p) => {
                    failures = 0;
                    if !p.active && p.status != "arrived" {
                        return End::Failed(p.status);
                    }
                    if !p.active || (!last && p.remaining < gait.hand_over) {
                        break;
                    }
                }
                Err(e) => {
                    failures += 1;
                    if failures >= MAX_FAILURES {
                        return End::Failed(format!("the plugin stopped answering: {e:#}"));
                    }
                }
            }
        }
    }
    End::Completed
}

/// Waits for a drive the plugin sees to by itself.
fn watch(until: Option<Instant>, control: &Control, wheel: &mut impl Wheel) -> End {
    let mut failures = 0;
    loop {
        let check = Instant::now() + CHECK;
        if let Some(end) = control.wait_until(until.map_or(check, |t| check.min(t))) {
            return end;
        }
        if until.is_some_and(|t| Instant::now() >= t) {
            return End::Completed;
        }
        match wheel.progress() {
            Ok(p) if p.active => failures = 0,
            Ok(p) if p.status == "arrived" => return End::Completed,
            Ok(p) => return End::Failed(p.status),
            Err(e) => {
                failures += 1;
                if failures >= MAX_FAILURES {
                    return End::Failed(format!("the plugin stopped answering: {e:#}"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn at(t_ms: u64, x: f32, y: f32) -> Waypoint {
        Waypoint {
            t_ms,
            x,
            y,
            z: 30.0,
            heading: 0.0,
        }
    }

    /// A road 600 m long, recorded every 10 m at 20 m/s.
    fn road() -> Vec<Waypoint> {
        (0..=60)
            .map(|n| at(n * 500, n as f32 * 10.0, 0.0))
            .collect()
    }

    /// A car that covers 60 m between checks.
    #[derive(Default)]
    struct Fake {
        x: f32,
        to: f32,
        speed: f32,
        sent: Vec<f32>,
        stopped: bool,
        ends: Option<&'static str>,
        /// Follows a route by itself, as a new plugin does.
        new: bool,
        followed: Vec<f32>,
        looped: bool,
    }

    impl Wheel for Fake {
        fn go(&mut self, to: &Waypoint, speed: f32) -> anyhow::Result<()> {
            if (to.x - self.x).abs() < 15.0 {
                anyhow::bail!("you're already there");
            }
            self.sent.push(to.x);
            (self.to, self.speed) = (to.x, speed);
            Ok(())
        }
        fn follow(
            &mut self,
            route: &[&Waypoint],
            speed: f32,
            looped: bool,
        ) -> anyhow::Result<bool> {
            if !self.new {
                return Ok(false);
            }
            self.followed = route.iter().map(|w| w.x).collect();
            (self.to, self.speed, self.looped) = (self.followed[route.len() - 1], speed, looped);
            Ok(true)
        }
        fn progress(&mut self) -> anyhow::Result<DriveProgress> {
            self.x += (self.to - self.x).clamp(-60.0, 60.0);
            let left = (self.to - self.x).abs();
            Ok(DriveProgress {
                active: self.ends.is_none() && left > 15.0,
                remaining: left,
                status: self.ends.unwrap_or("arrived").to_string(),
            })
        }
        fn stop(&mut self) -> anyhow::Result<()> {
            self.stopped = true;
            Ok(())
        }
    }

    #[test]
    fn follows_the_route_to_its_end_at_the_pace_it_was_driven() {
        let mut car = Fake::default();
        let end = drive(
            &road(),
            &DriveOptions::default(),
            &Control::for_test(),
            &mut car,
        );
        assert_eq!(end, End::Completed);
        assert_eq!(car.sent, [150.0, 300.0, 450.0, 600.0]);
        assert!((car.x - 600.0).abs() < 16.0);
        assert!((car.speed - 20.0).abs() < 0.1);
        assert!(car.stopped);
    }

    #[test]
    fn hands_the_whole_route_to_a_plugin_that_can_follow_it() {
        let mut car = Fake {
            new: true,
            ..Fake::default()
        };
        let options = DriveOptions::default();
        let end = drive(&road(), &options, &Control::for_test(), &mut car);
        assert_eq!(end, End::Completed);
        assert_eq!(
            car.followed,
            [0.0, 80.0, 160.0, 240.0, 320.0, 400.0, 480.0, 560.0, 600.0]
        );
        assert!(car.sent.is_empty() && car.stopped && !car.looped);

        // A benchmark's: until its time is up.
        let mut car = Fake {
            new: true,
            ..Fake::default()
        };
        let options = DriveOptions {
            loop_for: Some(Duration::from_millis(400)),
            ..options
        };
        let end = drive(&road(), &options, &Control::for_test(), &mut car);
        assert_eq!(end, End::Completed);
        assert!(car.looped && car.stopped);

        let mut car = Fake {
            new: true,
            ends: Some("you took the wheel"),
            ..Fake::default()
        };
        let end = drive(
            &road(),
            &DriveOptions::default(),
            &Control::for_test(),
            &mut car,
        );
        assert_eq!(end, End::Failed("you took the wheel".into()));
    }

    #[test]
    fn goes_round_again_until_time_is_up() {
        let mut car = Fake::default();
        let options = DriveOptions {
            loop_for: Some(Duration::from_secs(4)),
            ..DriveOptions::default()
        };
        let end = drive(&road(), &options, &Control::for_test(), &mut car);
        assert_eq!(end, End::Completed);
        // Back to the start. How far it gets after that is up to the machine.
        assert!(
            car.sent.starts_with(&[150.0, 300.0, 450.0, 600.0, 0.0]),
            "{:?}",
            car.sent
        );
    }

    #[test]
    fn says_why_the_driver_gave_up() {
        let mut car = Fake {
            ends: Some("you left the driver's seat"),
            ..Fake::default()
        };
        let end = drive(
            &road(),
            &DriveOptions::default(),
            &Control::for_test(),
            &mut car,
        );
        assert_eq!(end, End::Failed("you left the driver's seat".into()));
    }

    #[test]
    fn a_walk_keeps_to_its_corners() {
        // 30 m along and 30 m up, 1.5 m/s.
        let route = [
            at(0, 0.0, 0.0),
            at(20_000, 30.0, 0.0),
            at(40_000, 30.0, 30.0),
        ];
        assert!((pace(&route, &WALKING) - 1.5).abs() < 0.01);
        assert_eq!(errands(&route, &WALKING).len(), 2);
        assert_eq!(errands(&route, &DRIVING).len(), 1);
    }

    #[test]
    fn a_route_without_times_or_length_is_fine() {
        assert_eq!(
            pace(&[at(0, 0.0, 0.0), at(0, 500.0, 0.0)], &DRIVING),
            DEFAULT_SPEED
        );
        let mut car = Fake::default();
        let spot = [at(0, 0.0, 0.0), at(0, 5.0, 0.0)];
        let options = DriveOptions::default();
        assert_eq!(
            drive(&spot, &options, &Control::for_test(), &mut car),
            End::Completed
        );
        assert!(car.sent.is_empty());
        assert!(matches!(
            drive(&[], &options, &Control::for_test(), &mut car),
            End::Failed(_)
        ));
    }
}
