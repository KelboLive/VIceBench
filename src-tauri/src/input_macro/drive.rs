//! Closed-loop route drive (Phase 3b): steers the player along a waypoint
//! route using the companion plugin's `get_position` feedback, injecting
//! ordinary throttle/steer keys through the same `SendInput` path playback
//! uses. This is NOT [`super::playback::player_loop`] replay — replay is
//! open-loop (a fixed event timeline), while this loop reads where the player
//! actually is and steers toward the next waypoint, so feedback corrects
//! drift.
//!
//! The handling model is deliberately simple — the goal is to *traverse* the
//! route, not to race it: throttle is held except through sharp heading
//! errors (the vehicle coasts through the turn instead of powering into it),
//! steering is a deadbanded left/right/straight decision, and a waypoint
//! counts as reached once the player is within `arrival_radius` of it.
//!
//! Known coarse spot (the design doc's open risk): the plugin's file protocol
//! answers `get_position` at its own ~4 Hz cadence, so steering updates at
//! that rate at best. A small plugin addition (higher-rate position, or a
//! direct vehicle read) is the follow-up if 4 Hz proves too coarse; the
//! controller's tick is decoupled from that cadence
//! ([`DriveOptions::tick_interval`]), so raising the plugin's rate needs no
//! controller change.
//!
//! Heading convention: the plugin's heading comes from `GET_ENTITY_HEADING`
//! (degrees in GTA V). The bearing math below assumes 0° along +Z and 90°
//! along +X; if the real game's frame differs, [`BEARING_X_SIGN`] is the one
//! knob to flip. The control logic is unit-tested against a fake vehicle in
//! this frame, so only that constant needs on-hardware tuning.
//!
//! Like [`super::playback::player_loop`], the loop takes injected `fetch`
//! (position) and `inject` (input) closures so tests can drive a fake vehicle
//! without a live plugin or `SendInput`, and it re-checks the generation
//! before every injection: a superseded thread stands down without touching
//! shared state. The residual a superseded thread leaves behind (a held steer
//! key) is the same one playback accepts for a held KeyDown — the App-level
//! "one driver at a time" guard keeps it out of practice.

use std::{
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

use rdev::{EventType, Key};

use super::scene::Waypoint;

/// How much of a tick's sleep is taken per slice, so a stop signal is noticed
/// promptly even mid-wait (same pattern as the sampler's stop polling).
const STOP_POLL_SLICE: Duration = Duration::from_millis(25);

/// Sign applied to the world X delta in the bearing math — see the module
/// doc's heading-convention note. `1.0` pairs with "heading 0° = +Z, 90° =
/// +X"; flip to `-1.0` if the game's frame mirrors.
const BEARING_X_SIGN: f32 = 1.0;

/// Tunables for one drive. All fields have sensible defaults
/// ([`Default::default`]); callers override what they need.
#[derive(Clone, Debug)]
pub struct DriveOptions {
    /// Horizontal distance (world units) at which the current waypoint counts
    /// as reached and the drive advances to the next one.
    pub arrival_radius: f32,
    /// Heading error (degrees) at or below which the controller holds
    /// straight instead of steering.
    pub steer_deadband_deg: f32,
    /// Heading error (degrees) above which throttle is released — the
    /// vehicle coasts through the sharp turn instead of powering into it.
    pub brake_error_deg: f32,
    /// Wall-clock budget for the whole drive; exceeding it ends the drive
    /// [`DriveStatus::TimedOut`].
    pub max_duration: Duration,
    /// Consecutive position-fetch failures tolerated before the drive gives
    /// up (the plugin isn't answering). Mirrors the sampler's tolerance.
    pub max_consecutive_failures: usize,
    /// Cadence between control ticks. The plugin answers `get_position` at
    /// its own ~4 Hz cadence, so this only spaces the loop out — a fetch
    /// that takes longer than the interval simply delays the next tick.
    pub tick_interval: Duration,
}

impl Default for DriveOptions {
    fn default() -> Self {
        Self {
            // 12 world units: scout samples land ~7.5 units apart at speed, so
            // this guarantees forward progress without demanding precision.
            arrival_radius: 12.0,
            steer_deadband_deg: 10.0,
            brake_error_deg: 60.0,
            // A scout route is a tour, not a race; ten minutes is generous.
            max_duration: Duration::from_secs(600),
            max_consecutive_failures: 3,
            tick_interval: Duration::from_millis(250),
        }
    }
}

/// Which way the controller wants to steer on a tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SteerCommand {
    Straight,
    Left,
    Right,
}

/// One tick's control decision: steering plus whether throttle stays held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DriveCommand {
    steer: SteerCommand,
    throttle: bool,
}

/// How a drive ended, plus how far along the route it got. `Completed` means
/// every waypoint was reached; the others carry the reason a drive stopped
/// short.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DriveOutcome {
    pub status: DriveStatus,
    /// Waypoints reached before the drive ended.
    pub reached: usize,
    /// Waypoints the route carried.
    pub total: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DriveStatus {
    Completed,
    TimedOut,
    Stopped,
    /// A newer drive/player superseded this one; it stands down without
    /// touching shared state (same policy as `player_loop`). Not an error —
    /// the newer driver owns the slot.
    Superseded,
    Failed(String),
}

/// Tracks which keys are currently held so the controller only injects on
/// transitions: a held throttle or steer key is pressed once and released
/// once, never re-pressed per tick.
#[derive(Default)]
struct HeldKeys {
    throttle: bool,
    steer: Option<Key>,
}

impl HeldKeys {
    /// Moves the held-key set to match `cmd`, injecting only the transitions.
    fn apply(&mut self, cmd: &DriveCommand, inject: &mut impl FnMut(EventType)) {
        if cmd.throttle != self.throttle {
            inject(if cmd.throttle {
                EventType::KeyPress(Key::KeyW)
            } else {
                EventType::KeyRelease(Key::KeyW)
            });
            self.throttle = cmd.throttle;
        }
        let target = match cmd.steer {
            SteerCommand::Straight => None,
            SteerCommand::Left => Some(Key::KeyA),
            SteerCommand::Right => Some(Key::KeyD),
        };
        if target != self.steer {
            if let Some(old) = self.steer {
                inject(EventType::KeyRelease(old));
            }
            if let Some(new) = target {
                inject(EventType::KeyPress(new));
            }
            self.steer = target;
        }
    }

    /// Releases everything held, so a drive that ends never leaves a key
    /// pressed into the game.
    fn release_all(&mut self, inject: &mut impl FnMut(EventType)) {
        if self.throttle {
            inject(EventType::KeyRelease(Key::KeyW));
            self.throttle = false;
        }
        if let Some(key) = self.steer {
            inject(EventType::KeyRelease(key));
            self.steer = None;
        }
    }
}

/// Bearing (degrees) from a horizontal world delta, in the frame the plugin's
/// heading lives in: 0° along +Z, 90° along +X (see [`BEARING_X_SIGN`]).
fn bearing_deg(dx: f32, dz: f32) -> f32 {
    (BEARING_X_SIGN * dx)
        .atan2(dz)
        .to_degrees()
        .rem_euclid(360.0)
}

/// Signed heading error (degrees) from `current` to `target`, wrapped to
/// [-180, 180]. Positive means the target is clockwise from the current
/// heading (turn right); negative means counter-clockwise (turn left).
fn signed_error_deg(target_deg: f32, current_deg: f32) -> f32 {
    let mut err = (target_deg - current_deg).rem_euclid(360.0);
    if err > 180.0 {
        err -= 360.0;
    }
    err
}

/// The pure steering decision for one tick: bearing error to the waypoint,
/// deadbanded into a steer direction, with throttle dropped through sharp
/// errors (the brake-through-the-turn model from the module doc).
fn drive_command(heading_deg: f32, dx: f32, dz: f32, options: &DriveOptions) -> DriveCommand {
    let err = signed_error_deg(bearing_deg(dx, dz), heading_deg);
    let steer = if err.abs() <= options.steer_deadband_deg {
        SteerCommand::Straight
    } else if err > 0.0 {
        SteerCommand::Right
    } else {
        SteerCommand::Left
    };
    DriveCommand {
        throttle: err.abs() <= options.brake_error_deg,
        steer,
    }
}

/// Sleeps one tick's worth in slices, so a stop signal interrupts promptly.
fn sleep_tick(interval: Duration, stop: &AtomicBool) {
    let mut waited = Duration::ZERO;
    while waited < interval && !stop.load(Ordering::Relaxed) {
        let slice = STOP_POLL_SLICE.min(interval - waited);
        thread::sleep(slice);
        waited += slice;
    }
}

/// The closed-loop drive body, split out so tests can drive it with a fake
/// vehicle instead of a live plugin. Polls `fetch` (position + heading) at
/// [`DriveOptions::tick_interval`], steering toward the next waypoint via
/// `inject`, and advances when the player is within `arrival_radius` of it.
/// Ends [`DriveStatus::Completed`] on the last waypoint, [`DriveStatus::
/// TimedOut`] past `max_duration`, [`DriveStatus::Failed`] after
/// `max_consecutive_failures` consecutive fetch failures (the plugin isn't
/// answering), [`DriveStatus::Stopped`] when `stop` is set, and
/// [`DriveStatus::Superseded`] when `current_gen` no longer matches `my_gen`.
/// Every held key is released on any exit except supersede (where the newer
/// driver owns the input slot — see the module doc's residual note).
// Eight parameters: the route, its tunables, the three shared playback
// flags/generations, and the two side-effect callbacks. Bundling them into a
// struct would just move the same fields the tests already construct, so the
// allow is narrower than the refactor (same call as `player_loop`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn drive_loop(
    waypoints: &[Waypoint],
    options: &DriveOptions,
    stop: &AtomicBool,
    my_gen: u64,
    current_gen: &AtomicU64,
    active: &AtomicBool,
    mut fetch: impl FnMut() -> anyhow::Result<(f32, f32, f32, f32)>,
    mut inject: impl FnMut(EventType),
) -> DriveOutcome {
    let total = waypoints.len();
    if total == 0 {
        return DriveOutcome {
            status: DriveStatus::Failed("route carries no waypoints to drive to".into()),
            reached: 0,
            total,
        };
    }
    let start = Instant::now();
    let mut held = HeldKeys::default();
    let mut failures = 0usize;
    let mut idx = 0usize;
    let status = loop {
        if current_gen.load(Ordering::Relaxed) != my_gen {
            // Superseded: stand down without releasing keys or touching
            // `active` — the newer driver owns the input slot (see module doc).
            return DriveOutcome {
                status: DriveStatus::Superseded,
                reached: idx,
                total,
            };
        }
        if stop.load(Ordering::Relaxed) {
            break DriveStatus::Stopped;
        }
        if start.elapsed() >= options.max_duration {
            break DriveStatus::TimedOut;
        }
        match fetch() {
            Ok((x, _y, z, heading)) => {
                failures = 0;
                let wp = &waypoints[idx];
                let dx = wp.x - x;
                let dz = wp.z - z;
                if (dx * dx + dz * dz).sqrt() <= options.arrival_radius {
                    idx += 1;
                    if idx >= total {
                        break DriveStatus::Completed;
                    }
                } else {
                    held.apply(&drive_command(heading, dx, dz, options), &mut inject);
                }
            }
            Err(_) => {
                failures += 1;
                if failures >= options.max_consecutive_failures {
                    break DriveStatus::Failed(format!(
                        "position feedback stopped answering after {failures} tries — the companion plugin isn't responding"
                    ));
                }
            }
        }
        sleep_tick(options.tick_interval, stop);
    };
    held.release_all(&mut inject);
    // Mirror `player_loop`'s final write: only this generation's thread clears
    // `active`, so a stale thread can never clobber a newer driver's flag.
    if current_gen.load(Ordering::Relaxed) == my_gen {
        active.store(false, Ordering::Relaxed);
    }
    DriveOutcome {
        status,
        reached: idx,
        total,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::{Arc, Mutex};

    use super::*;

    /// A fake vehicle + plugin the loop can drive deterministically: the
    /// `inject` closure translates key events into vehicle state (W =
    /// throttle, A/D = steer), and `fetch` integrates one control step and
    /// reports the new position/heading. The vehicle's motion frame matches
    /// the controller's bearing convention (heading 0° = +Z, 90° = +X,
    /// clockwise), so steering decisions move it toward its target.
    struct FakeVehicle {
        x: f32,
        y: f32,
        z: f32,
        heading_deg: f32,
        throttle: bool,
        turn: f32,
        speed: f32,
        turn_rate_deg: f32,
    }

    impl FakeVehicle {
        fn new(x: f32, z: f32, heading_deg: f32) -> Self {
            Self {
                x,
                y: 0.0,
                z,
                heading_deg,
                throttle: false,
                turn: 0.0,
                speed: 5.0,
                turn_rate_deg: 15.0,
            }
        }

        /// One control step: turn, then move along the heading if on throttle.
        fn step(&mut self) {
            self.heading_deg =
                (self.heading_deg + self.turn * self.turn_rate_deg).rem_euclid(360.0);
            if self.throttle {
                let rad = self.heading_deg.to_radians();
                self.x += self.speed * rad.sin();
                self.z += self.speed * rad.cos();
            }
        }
    }

    fn wp(x: f32, z: f32) -> Waypoint {
        Waypoint {
            t_ms: 0,
            x,
            y: 0.0,
            z,
            heading: 0.0,
        }
    }

    /// Runs `drive_loop` against a fake vehicle, returning the outcome and
    /// every injected event in order.
    fn drive_with_fake(
        waypoints: Vec<Waypoint>,
        options: DriveOptions,
        vehicle: FakeVehicle,
    ) -> (DriveOutcome, Vec<EventType>) {
        let (outcome, log, _stop, _gen, _active) = drive_with_fake_ex(
            waypoints,
            options,
            vehicle,
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicU64::new(1)),
            Arc::new(AtomicBool::new(true)),
        );
        (outcome, log)
    }

    #[allow(clippy::too_many_arguments)]
    fn drive_with_fake_ex(
        waypoints: Vec<Waypoint>,
        options: DriveOptions,
        vehicle: FakeVehicle,
        stop: Arc<AtomicBool>,
        current_gen: Arc<AtomicU64>,
        active: Arc<AtomicBool>,
    ) -> (
        DriveOutcome,
        Vec<EventType>,
        Arc<AtomicBool>,
        Arc<AtomicU64>,
        Arc<AtomicBool>,
    ) {
        let vehicle = Arc::new(Mutex::new(vehicle));
        let log: Arc<Mutex<Vec<EventType>>> = Arc::new(Mutex::new(Vec::new()));

        let fetch_vehicle = vehicle.clone();
        let fetch = move || {
            let mut v = fetch_vehicle.lock().unwrap();
            v.step();
            Ok((v.x, v.y, v.z, v.heading_deg))
        };

        let log_cb = log.clone();
        let inject_vehicle = vehicle.clone();
        let inject = move |event_type: EventType| {
            log_cb.lock().unwrap().push(event_type);
            let mut v = inject_vehicle.lock().unwrap();
            match event_type {
                EventType::KeyPress(Key::KeyW) => v.throttle = true,
                EventType::KeyRelease(Key::KeyW) => v.throttle = false,
                EventType::KeyPress(Key::KeyA) => v.turn = -1.0,
                EventType::KeyPress(Key::KeyD) => v.turn = 1.0,
                EventType::KeyRelease(Key::KeyA) | EventType::KeyRelease(Key::KeyD) => v.turn = 0.0,
                _ => {}
            }
        };

        let outcome = drive_loop(
            &waypoints,
            &options,
            &stop,
            1,
            &current_gen,
            &active,
            fetch,
            inject,
        );
        (
            outcome,
            std::mem::take(&mut *log.lock().unwrap()),
            stop,
            current_gen,
            active,
        )
    }

    fn fast_options() -> DriveOptions {
        DriveOptions {
            tick_interval: Duration::from_millis(5),
            max_duration: Duration::from_secs(10),
            ..Default::default()
        }
    }

    /// The happy path: a vehicle driving straight down +Z traverses both
    /// waypoints and completes, with throttle pressed at the start and
    /// released at the end.
    #[test]
    fn drive_traverses_straight_route_to_completion() {
        let (outcome, log) = drive_with_fake(
            vec![wp(0.0, 50.0), wp(0.0, 100.0)],
            fast_options(),
            FakeVehicle::new(0.0, 0.0, 0.0),
        );
        assert_eq!(outcome.status, DriveStatus::Completed);
        assert_eq!(outcome.reached, 2);
        assert_eq!(outcome.total, 2);
        assert_eq!(log.first(), Some(&EventType::KeyPress(Key::KeyW)));
        assert_eq!(log.last(), Some(&EventType::KeyRelease(Key::KeyW)));
    }

    /// A waypoint off-axis: the controller steers right toward it (bearing
    /// 45° from a 0° heading) and still completes.
    #[test]
    fn drive_steers_right_toward_off_axis_waypoint() {
        let (outcome, log) = drive_with_fake(
            vec![wp(30.0, 30.0)],
            fast_options(),
            FakeVehicle::new(0.0, 0.0, 0.0),
        );
        assert_eq!(outcome.status, DriveStatus::Completed);
        assert!(
            log.contains(&EventType::KeyPress(Key::KeyD)),
            "expected a right steer toward the off-axis waypoint: {log:?}"
        );
    }

    /// A waypoint directly behind (180° error): throttle is released through
    /// the sharp turn (brake model), then re-applied as the error shrinks,
    /// and the vehicle still converges.
    #[test]
    fn drive_brakes_through_sharp_turn_then_converges() {
        let (outcome, log) = drive_with_fake(
            vec![wp(0.0, -50.0)],
            fast_options(),
            FakeVehicle::new(0.0, 0.0, 0.0),
        );
        assert_eq!(outcome.status, DriveStatus::Completed);
        // First command is a brake-steer (no throttle yet): the first key is
        // the steer, not W.
        assert_eq!(
            log.first(),
            Some(&EventType::KeyPress(Key::KeyD)),
            "sharp error must brake (no throttle press first): {log:?}"
        );
        // Throttle comes back once the error is inside the brake threshold.
        assert!(
            log.contains(&EventType::KeyPress(Key::KeyW)),
            "throttle must re-apply as the turn completes: {log:?}"
        );
    }

    /// A vehicle that can't move: the drive ends `TimedOut` at its budget
    /// instead of running forever.
    #[test]
    fn drive_times_out_when_vehicle_cannot_move() {
        let mut stuck = FakeVehicle::new(0.0, 0.0, 0.0);
        stuck.speed = 0.0;
        let options = DriveOptions {
            tick_interval: Duration::from_millis(5),
            max_duration: Duration::from_millis(100),
            ..Default::default()
        };
        let (outcome, _log) = drive_with_fake(vec![wp(0.0, 50.0)], options, stuck);
        assert_eq!(outcome.status, DriveStatus::TimedOut);
        assert_eq!(outcome.reached, 0);
    }

    /// A plugin that never answers: the drive gives up after
    /// `max_consecutive_failures` instead of spinning.
    #[test]
    fn drive_fails_when_plugin_stops_answering() {
        let options = fast_options();
        let stop = Arc::new(AtomicBool::new(false));
        let current_gen = Arc::new(AtomicU64::new(1));
        let active = Arc::new(AtomicBool::new(true));
        let mut failures = 0usize;
        let outcome = drive_loop(
            &[wp(0.0, 50.0)],
            &options,
            &stop,
            1,
            &current_gen,
            &active,
            || {
                failures += 1;
                Err(anyhow::anyhow!("plugin not answering"))
            },
            |_| {},
        );
        assert!(matches!(outcome.status, DriveStatus::Failed(_)));
        assert_eq!(failures, options.max_consecutive_failures);
        assert!(
            !active.load(Ordering::Relaxed),
            "active must clear on failure"
        );
    }

    /// A stop signal ends the drive `Stopped` and releases every held key,
    /// so a stopped drive never leaves a key pressed into the game.
    #[test]
    fn drive_stops_and_releases_held_keys() {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_cb = stop.clone();
        let current_gen = Arc::new(AtomicU64::new(1));
        let active = Arc::new(AtomicBool::new(true));
        let vehicle = Arc::new(Mutex::new(FakeVehicle::new(0.0, 0.0, 0.0)));
        let log: Arc<Mutex<Vec<EventType>>> = Arc::new(Mutex::new(Vec::new()));

        let fetch_vehicle = vehicle.clone();
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let calls_cb = calls.clone();
        let stop_cb2 = stop_cb.clone();
        let fetch = move || {
            let n = calls_cb.fetch_add(1, Ordering::Relaxed);
            if n >= 1 {
                stop_cb2.store(true, Ordering::Relaxed);
            }
            let mut v = fetch_vehicle.lock().unwrap();
            v.step();
            Ok((v.x, v.y, v.z, v.heading_deg))
        };

        let log_cb = log.clone();
        let inject_vehicle = vehicle.clone();
        let inject = move |event_type: EventType| {
            log_cb.lock().unwrap().push(event_type);
            let mut v = inject_vehicle.lock().unwrap();
            match event_type {
                EventType::KeyPress(Key::KeyW) => v.throttle = true,
                EventType::KeyRelease(Key::KeyW) => v.throttle = false,
                _ => {}
            }
        };

        let outcome = drive_loop(
            &[wp(0.0, 500.0)],
            &fast_options(),
            &stop,
            1,
            &current_gen,
            &active,
            fetch,
            inject,
        );
        assert_eq!(outcome.status, DriveStatus::Stopped);
        let log = std::mem::take(&mut *log.lock().unwrap());
        assert_eq!(
            log.last(),
            Some(&EventType::KeyRelease(Key::KeyW)),
            "stopped drive must release throttle: {log:?}"
        );
    }

    /// A superseded generation: the loop stands down immediately without
    /// injecting, releasing, or writing `active` (the newer driver owns it).
    #[test]
    fn drive_superseded_stands_down_without_touching_state() {
        let (outcome, log, _stop, _gen, active) = drive_with_fake_ex(
            vec![wp(0.0, 50.0)],
            fast_options(),
            FakeVehicle::new(0.0, 0.0, 0.0),
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicU64::new(2)), // a newer drive already bumped it
            Arc::new(AtomicBool::new(true)),
        );
        assert_eq!(outcome.status, DriveStatus::Superseded);
        assert!(log.is_empty(), "superseded drive must not inject: {log:?}");
        assert!(
            active.load(Ordering::Relaxed),
            "superseded drive must not clear active"
        );
    }

    /// An empty route is a caller error, surfaced as `Failed` without
    /// injecting anything.
    #[test]
    fn empty_route_fails_without_injecting() {
        let (outcome, log) =
            drive_with_fake(vec![], fast_options(), FakeVehicle::new(0.0, 0.0, 0.0));
        assert!(matches!(outcome.status, DriveStatus::Failed(_)));
        assert!(log.is_empty());
    }

    /// The bearing frame: 0° = +Z, 90° = +X, 180° = -Z, 270° = -X.
    #[test]
    fn bearing_deg_follows_the_documented_frame() {
        assert_eq!(bearing_deg(0.0, 1.0), 0.0);
        assert_eq!(bearing_deg(1.0, 0.0), 90.0);
        assert_eq!(bearing_deg(0.0, -1.0), 180.0);
        assert_eq!(bearing_deg(-1.0, 0.0), 270.0);
    }

    /// The signed error wraps the short way around: 350° → 10° is +20°
    /// (right), not -340°.
    #[test]
    fn signed_error_wraps_the_short_way() {
        assert_eq!(signed_error_deg(10.0, 350.0), 20.0);
        assert_eq!(signed_error_deg(350.0, 10.0), -20.0);
        assert_eq!(signed_error_deg(0.0, 180.0), 180.0);
    }

    /// The pure decision: deadband holds straight, beyond it steers toward
    /// the target, and past the brake threshold throttle drops.
    #[test]
    fn drive_command_deadbands_and_brakes() {
        let options = DriveOptions::default();
        // ~6° error: inside the deadband → straight, throttle on.
        let cmd = drive_command(0.0, 0.1, 1.0, &options);
        assert_eq!(
            cmd,
            DriveCommand {
                steer: SteerCommand::Straight,
                throttle: true
            }
        );
        // 45° error: steer right, throttle on (inside the brake threshold).
        let cmd = drive_command(0.0, 30.0, 30.0, &options);
        assert_eq!(
            cmd,
            DriveCommand {
                steer: SteerCommand::Right,
                throttle: true
            }
        );
        // 90° error: steer right, throttle off (sharp turn → brake).
        let cmd = drive_command(0.0, 50.0, 0.0, &options);
        assert_eq!(
            cmd,
            DriveCommand {
                steer: SteerCommand::Right,
                throttle: false
            }
        );
        // -45° error: steer left, throttle on.
        let cmd = drive_command(0.0, -30.0, 30.0, &options);
        assert_eq!(
            cmd,
            DriveCommand {
                steer: SteerCommand::Left,
                throttle: true
            }
        );
    }
}
