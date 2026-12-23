//! Open-loop freecam flythrough playback (Stage D): walks a scene's captured
//! camera waypoints ([`super::scene::CamWaypoint`]) in order, driving the
//! companion plugin's scripted camera (`freecam_start`/`freecam_set`/
//! `freecam_stop`) from stop to stop.
//!
//! Unlike [`super::drive::drive_loop`] (closed-loop: reads where the vehicle
//! actually is and corrects toward the next waypoint, because physics can
//! drift), this is open-loop and exact — a freecam's pose is entirely
//! authored by vicebench itself, nothing else ever moves it, so there is no
//! drift to correct for. Each waypoint is simply sent in turn, with the loop
//! waiting out the gap to the next one before sending it; the plugin's own
//! per-frame easing (see `vice_bench_natives.cpp`'s `tickFreecam`) turns that
//! sparse stream of setpoints into smooth, continuous motion in-game.
//!
//! Same generation/stop/supersede protocol as [`super::drive::drive_loop`]
//! and [`super::playback::player_loop`]: a superseded thread stands down
//! without touching the plugin (the newer driver owns it), and a stop is
//! noticed promptly via sliced sleeps.

use std::{
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

use super::scene::CamWaypoint;

/// How much of a wait is taken per slice, so a stop signal is noticed
/// promptly even mid-wait (same pattern as `drive.rs`'s `sleep_tick`).
const STOP_POLL_SLICE: Duration = Duration::from_millis(25);

/// Tunables for one flythrough. All fields have sensible defaults
/// ([`Default::default`]); callers override what they need.
#[derive(Clone, Debug)]
pub struct FlyOptions {
    /// Wall-clock budget for the whole flythrough; exceeding it ends the
    /// flythrough [`FlyStatus::TimedOut`] instead of hanging on a stop that
    /// never sends (a plugin round-trip wedged, say).
    pub max_duration: Duration,
    /// Consecutive plugin-call failures tolerated before the flythrough
    /// gives up (the plugin isn't answering). Mirrors
    /// [`super::drive::DriveOptions::max_consecutive_failures`].
    pub max_consecutive_failures: usize,
    /// The shortest a leg between two waypoints is ever waited out, even if
    /// their captured `t_ms` gap is smaller (or zero, e.g. two waypoints
    /// authored back-to-back by a generator). Keeps the plugin's per-frame
    /// easing enough time to actually arrive before the next setpoint lands
    /// on top of it.
    pub min_leg: Duration,
    /// The longest a leg is ever waited out, even if the captured `t_ms` gap
    /// is larger — guards against an absurd wait from a stray timestamp,
    /// same spirit as [`super::drive::DriveOptions::max_duration`] guarding
    /// the whole drive rather than one tick.
    pub max_leg: Duration,
    /// How much of the remaining distance the native plugin's camera closes
    /// per rendered frame for this one flythrough — forwarded verbatim to
    /// `vicehook_plugin::freecam_start`'s own `ease` field. `None` leaves
    /// the plugin's built-in default in place, which is what every
    /// flythrough did before this setting existed.
    pub ease: Option<f32>,
}

impl Default for FlyOptions {
    fn default() -> Self {
        Self {
            // A flythrough is a tour, not a race; ten minutes is generous —
            // same figure `DriveOptions::default` uses for the same reason.
            max_duration: Duration::from_secs(600),
            max_consecutive_failures: 5,
            min_leg: Duration::from_millis(500),
            max_leg: Duration::from_secs(30),
            ease: None,
        }
    }
}

/// How a flythrough ended, plus how far along the route it got. `Completed`
/// means every waypoint was sent; the others carry the reason it stopped
/// short. Mirrors [`super::drive::DriveStatus`].
#[derive(Clone, Debug, PartialEq)]
pub enum FlyStatus {
    Completed,
    TimedOut,
    Stopped,
    /// A newer flythrough/player/drive superseded this one; it stands down
    /// without touching the plugin (same policy as `drive_loop`/
    /// `player_loop`) — the newer owner's `freecam_start` would otherwise
    /// race this thread's leftover `freecam_set`/`freecam_stop` calls.
    Superseded,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FlyOutcome {
    pub status: FlyStatus,
    /// Waypoints sent before the flythrough ended.
    pub reached: usize,
    /// Waypoints the flythrough carried.
    pub total: usize,
}

/// Sleeps one leg's wait in slices, so a stop signal interrupts promptly.
fn sleep_leg(duration: Duration, stop: &AtomicBool) {
    let mut waited = Duration::ZERO;
    while waited < duration && !stop.load(Ordering::Relaxed) {
        let slice = STOP_POLL_SLICE.min(duration - waited);
        thread::sleep(slice);
        waited += slice;
    }
}

/// Runs one flythrough. Takes injected `start_cam`/`set_cam`/`stop_cam`
/// closures (mirroring `drive_loop`'s injected `fetch`/`inject`) so tests can
/// run the loop against a fake plugin without a live one. `current_gen`/
/// `my_gen`/`active`/`stop` are the same shared playback flags
/// `play()`/`drive()` already use — freecam flythroughs are one more kind of
/// "driver", subject to the same single-driver-at-a-time rule.
///
/// Ends [`FlyStatus::Completed`] after the last waypoint is sent (followed by
/// `stop_cam`), [`FlyStatus::TimedOut`] past `max_duration`,
/// [`FlyStatus::Failed`] after `max_consecutive_failures` consecutive plugin
/// failures, [`FlyStatus::Stopped`] when `stop` is set mid-leg, and
/// [`FlyStatus::Superseded`] when `current_gen` no longer matches `my_gen`.
/// `stop_cam` is called on every exit except `Superseded` (the newer driver
/// owns the camera) and a `start_cam` failure (nothing to stop yet).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fly_loop(
    waypoints: &[CamWaypoint],
    options: &FlyOptions,
    stop: &AtomicBool,
    my_gen: u64,
    current_gen: &AtomicU64,
    active: &AtomicBool,
    mut start_cam: impl FnMut(&CamWaypoint) -> anyhow::Result<()>,
    mut set_cam: impl FnMut(&CamWaypoint) -> anyhow::Result<()>,
    mut stop_cam: impl FnMut() -> anyhow::Result<()>,
) -> FlyOutcome {
    let total = waypoints.len();
    if total == 0 {
        return FlyOutcome {
            status: FlyStatus::Failed("flythrough carries no camera waypoints to fly to".into()),
            reached: 0,
            total,
        };
    }
    let start = Instant::now();
    let mut failures = 0usize;

    // Finish is shared by every exit path below except Superseded — called
    // once, from one place, so `stop_cam`'s own failure can't be missed on
    // any exit.
    let finish = |status: FlyStatus,
                  reached: usize,
                  stop_cam: &mut dyn FnMut() -> anyhow::Result<()>|
     -> FlyOutcome {
        if let Err(e) = stop_cam() {
            // A failed stop doesn't change the reported status — the
            // flythrough itself finished (or failed) for its own reason, and
            // the camera being stuck active is a secondary problem the
            // caller still learns about, same spirit as `drive_loop` not
            // letting a release failure mask the drive's real outcome.
            return FlyOutcome {
                status: FlyStatus::Failed(format!(
                    "{status:?}, then freecam_stop itself failed: {e:#}"
                )),
                reached,
                total,
            };
        }
        FlyOutcome {
            status,
            reached,
            total,
        }
    };

    if current_gen.load(Ordering::Relaxed) != my_gen {
        return FlyOutcome {
            status: FlyStatus::Superseded,
            reached: 0,
            total,
        };
    }
    if let Err(e) = start_cam(&waypoints[0]) {
        return FlyOutcome {
            status: FlyStatus::Failed(format!("freecam_start failed: {e:#}")),
            reached: 0,
            total,
        };
    }

    let mut idx = 0usize;
    let status = loop {
        if current_gen.load(Ordering::Relaxed) != my_gen {
            // Superseded: stand down without calling `stop_cam` or touching
            // `active` — the newer driver owns the camera (see this
            // function's own doc comment, and `drive_loop`'s identical rule).
            return FlyOutcome {
                status: FlyStatus::Superseded,
                reached: idx + 1,
                total,
            };
        }
        if stop.load(Ordering::Relaxed) {
            break FlyStatus::Stopped;
        }
        if start.elapsed() >= options.max_duration {
            break FlyStatus::TimedOut;
        }
        if idx + 1 >= total {
            break FlyStatus::Completed;
        }
        let gap_ms = waypoints[idx + 1].t_ms.saturating_sub(waypoints[idx].t_ms);
        let leg = Duration::from_millis(gap_ms).clamp(options.min_leg, options.max_leg);
        sleep_leg(leg, stop);
        if stop.load(Ordering::Relaxed) {
            break FlyStatus::Stopped;
        }
        match set_cam(&waypoints[idx + 1]) {
            Ok(()) => {
                failures = 0;
                idx += 1;
            }
            Err(_) => {
                failures += 1;
                if failures >= options.max_consecutive_failures {
                    break FlyStatus::Failed(format!(
                        "freecam_set stopped answering after {failures} tries — the companion plugin isn't responding"
                    ));
                }
            }
        }
    };
    // Mirror `drive_loop`'s final write: only this generation's thread clears
    // `active`, so a stale thread can never clobber a newer driver's flag.
    if current_gen.load(Ordering::Relaxed) == my_gen {
        active.store(false, Ordering::Relaxed);
    }
    finish(status, idx + 1, &mut stop_cam)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64},
    };

    use super::*;

    fn waypoint(t_ms: u64, x: f32) -> CamWaypoint {
        CamWaypoint {
            t_ms,
            x,
            y: 0.0,
            z: 0.0,
            pitch: 0.0,
            yaw: 0.0,
            leg_ms_override: None,
            label: None,
        }
    }

    /// A completed flythrough sends every waypoint in order (start + each
    /// `set_cam`), then stops the camera exactly once.
    #[test]
    fn completes_and_sends_every_waypoint_in_order() {
        let waypoints = vec![waypoint(0, 1.0), waypoint(10, 2.0), waypoint(20, 3.0)];
        let options = FlyOptions {
            min_leg: Duration::from_millis(1),
            max_leg: Duration::from_millis(1),
            ..FlyOptions::default()
        };
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        let started: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
        let sets: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
        let stops = Arc::new(Mutex::new(0usize));

        let started_cb = started.clone();
        let sets_cb = sets.clone();
        let stops_cb = stops.clone();
        let outcome = fly_loop(
            &waypoints,
            &options,
            &stop,
            1,
            &current_gen,
            &active,
            move |wp| {
                started_cb.lock().unwrap().push(wp.x);
                Ok(())
            },
            move |wp| {
                sets_cb.lock().unwrap().push(wp.x);
                Ok(())
            },
            move || {
                *stops_cb.lock().unwrap() += 1;
                Ok(())
            },
        );

        assert_eq!(outcome.status, FlyStatus::Completed);
        assert_eq!(outcome.reached, 3);
        assert_eq!(outcome.total, 3);
        assert_eq!(*started.lock().unwrap(), vec![1.0]);
        assert_eq!(*sets.lock().unwrap(), vec![2.0, 3.0]);
        assert_eq!(*stops.lock().unwrap(), 1);
        assert!(!active.load(Ordering::Relaxed));
    }

    /// Setting `stop` mid-flight ends the flythrough early but still stops
    /// the camera (it must never leave the player's ped frozen/hidden with
    /// nothing to restore it).
    #[test]
    fn stop_ends_the_flythrough_and_still_stops_the_camera() {
        let waypoints = vec![
            waypoint(0, 1.0),
            waypoint(10_000, 2.0),
            waypoint(20_000, 3.0),
        ];
        let options = FlyOptions {
            min_leg: Duration::from_millis(50),
            max_leg: Duration::from_secs(30),
            ..FlyOptions::default()
        };
        let stop = Arc::new(AtomicBool::new(false));
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        let stops = Arc::new(Mutex::new(0usize));

        let stop_setter = stop.clone();
        let stops_cb = stops.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            stop_setter.store(true, Ordering::Relaxed);
        });
        let outcome = fly_loop(
            &waypoints,
            &options,
            &stop,
            1,
            &current_gen,
            &active,
            |_| Ok(()),
            |_| Ok(()),
            move || {
                *stops_cb.lock().unwrap() += 1;
                Ok(())
            },
        );

        assert_eq!(outcome.status, FlyStatus::Stopped);
        assert_eq!(*stops.lock().unwrap(), 1);
        assert!(!active.load(Ordering::Relaxed));
    }

    /// A superseded flythrough (a newer driver claimed the generation) stands
    /// down without touching the plugin at all — no `stop_cam` call, the
    /// newer driver owns the camera.
    #[test]
    fn superseded_never_calls_stop_cam() {
        let waypoints = vec![waypoint(0, 1.0), waypoint(10_000, 2.0)];
        let options = FlyOptions {
            min_leg: Duration::from_millis(50),
            ..FlyOptions::default()
        };
        let stop = AtomicBool::new(false);
        let current_gen = Arc::new(AtomicU64::new(1));
        let active = AtomicBool::new(true);
        let stops = Arc::new(Mutex::new(0usize));

        let current_gen_bumper = current_gen.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            current_gen_bumper.fetch_add(1, Ordering::Relaxed);
        });
        let stops_cb = stops.clone();
        let outcome = fly_loop(
            &waypoints,
            &options,
            &stop,
            1,
            &current_gen,
            &active,
            |_| Ok(()),
            |_| Ok(()),
            move || {
                *stops_cb.lock().unwrap() += 1;
                Ok(())
            },
        );

        assert_eq!(outcome.status, FlyStatus::Superseded);
        assert_eq!(*stops.lock().unwrap(), 0);
    }

    /// No waypoints at all is a clean, immediate failure rather than a panic
    /// on `waypoints[0]`.
    #[test]
    fn empty_waypoints_fails_cleanly() {
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        let outcome = fly_loop(
            &[],
            &FlyOptions::default(),
            &stop,
            1,
            &current_gen,
            &active,
            |_| Ok(()),
            |_| Ok(()),
            || Ok(()),
        );
        assert!(matches!(outcome.status, FlyStatus::Failed(_)));
        assert_eq!(outcome.reached, 0);
        assert_eq!(outcome.total, 0);
    }

    /// Consecutive `set_cam` failures past the tolerance end the flythrough
    /// as `Failed` rather than looping forever.
    #[test]
    fn repeated_set_cam_failures_end_the_flythrough() {
        let waypoints = vec![waypoint(0, 1.0), waypoint(1, 2.0), waypoint(2, 3.0)];
        let options = FlyOptions {
            min_leg: Duration::from_millis(1),
            max_leg: Duration::from_millis(1),
            max_consecutive_failures: 2,
            ..FlyOptions::default()
        };
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        let outcome = fly_loop(
            &waypoints,
            &options,
            &stop,
            1,
            &current_gen,
            &active,
            |_| Ok(()),
            |_| Err(anyhow::anyhow!("plugin unreachable")),
            || Ok(()),
        );
        assert!(matches!(outcome.status, FlyStatus::Failed(_)));
    }
}
