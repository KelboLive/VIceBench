//! Position sampler: buffers world-space waypoints while a recording runs,
//! polled from the companion plugin's `get_position`. (The sampler starts
//! automatically on every recording once a plugin dir is set — there is no
//! separate "scout mode" to switch on.)
//!
//! Waypoints are pure metadata on the pure-input path — replay uses the timed
//! events, never these — so they feed the route's shape (fingerprint, map
//! visualization) and let a future closed-loop drive (Phase 3b) steer along the
//! same path. The plugin's file protocol polls at ~4 Hz, so the samples are
//! coarse on purpose: they mark the route's shape, not a high-resolution track.
//!
//! The sampler is best-effort: if the plugin isn't loaded (or the game is
//! paused), `get_position` times out and the sampler gives up after a few
//! consecutive failures rather than spinning on a dead plugin. A recording
//! without waypoints is still a valid recording — waypoints never gate it.
//!
//! The sampling thread is never joined: `stop()` signals it and takes the
//! buffered samples without waiting, so a stuck plugin can't hold the recorder
//! (or, on the button path, the global `AppState`) lock for the plugin's full
//! timeout. A generation counter (the same pattern as `Engine::playback_gen`)
//! lets a superseded thread stand down even if a new recording resets the stop
//! flag before the old thread notices it.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use crate::vicehook_plugin;

use super::scene::Waypoint;

/// Cadence of the sampler's `get_position` polls. The plugin checks for a
/// command every ~15 frames (~4 Hz at 60 fps), so polling faster just queues
/// commands the plugin won't answer any sooner; the `get_position` round-trip
/// itself waits for the plugin's next check, which naturally rate-limits to
/// ~4 Hz. This interval only spaces out the polls so the loop isn't busy.
const SAMPLE_INTERVAL: Duration = Duration::from_millis(100);

/// How long each sleep between polls is sliced, so a stop signal (or a newer
/// generation) is noticed promptly even mid-wait.
const STOP_POLL_SLICE: Duration = Duration::from_millis(50);

/// Consecutive `get_position` failures tolerated before the sampler gives up
/// on this recording. The plugin's own timeout is 5 s per call, so this is a
/// bounded wait, not an unbounded one: a plugin that never answers stops the
/// sampler after ~15 s instead of for the whole recording.
const MAX_CONSECUTIVE_FAILURES: usize = 3;

/// Where the player is, and the model they're driving if they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Standing {
    pub at: (f32, f32, f32, f32),
    pub vehicle: Option<u64>,
}

impl From<(f32, f32, f32, f32)> for Standing {
    fn from(at: (f32, f32, f32, f32)) -> Self {
        Self { at, vehicle: None }
    }
}

/// Buffers world-space waypoints while a recording runs. Shared state is all
/// `Arc`s so the [`super::Engine`] and the hotkey listener thread can both
/// drive the same sampler (the listener closure holds a clone).
///
/// Lifecycle: [`Self::start`] spawns the sampling thread (a no-op when no
/// plugin dir is set); [`Self::stop`] signals it to wind down and returns the
/// buffered waypoints. Neither blocks on the thread — see the module doc for
/// why.
#[derive(Clone)]
pub struct PositionSampler {
    /// The plugin dir to poll, set from config (see [`Self::set_plugin_dir`]).
    /// `None` means [`Self::start`] is a no-op — recordings still work, they
    /// just carry no waypoints.
    plugin_dir: Arc<Mutex<Option<PathBuf>>>,
    /// Buffered waypoint samples, taken (and emptied) by [`Self::stop`].
    samples: Arc<Mutex<Vec<Waypoint>>>,
    /// What was being driven at the first sample.
    vehicle: Arc<Mutex<Option<u64>>>,
    /// Set by [`Self::stop`] so the current sampling thread winds down.
    stop: Arc<AtomicBool>,
    /// Bumped by every [`Self::start`] AND [`Self::stop`]. The sampling thread
    /// captures the value it was started with and exits as soon as it no longer
    /// matches, so a thread left winding down by a previous stop can't push
    /// samples into a newer recording's buffer even if a new `start()` resets
    /// `stop` first.
    generation: Arc<AtomicU64>,
    /// When the current sampling run began, for `t_ms` stamping. `None` between
    /// runs.
    started: Arc<Mutex<Option<Instant>>>,
}

impl Default for PositionSampler {
    fn default() -> Self {
        Self {
            plugin_dir: Arc::new(Mutex::new(None)),
            samples: Arc::new(Mutex::new(Vec::new())),
            vehicle: Arc::new(Mutex::new(None)),
            stop: Arc::new(AtomicBool::new(false)),
            generation: Arc::new(AtomicU64::new(0)),
            started: Arc::new(Mutex::new(None)),
        }
    }
}

impl PositionSampler {
    /// Sets the plugin dir the sampler polls. `None` disables sampling.
    pub fn set_plugin_dir(&self, dir: Option<PathBuf>) {
        *self.plugin_dir.lock().unwrap_or_else(|e| e.into_inner()) = dir;
    }

    /// Starts sampling, if a plugin dir is set. Spawns the sampling thread; the
    /// generation bump supersedes any thread still winding down from a previous
    /// run. Never blocks (the thread is not joined here).
    pub fn start(&self) {
        let dir = self
            .plugin_dir
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let Some(dir) = dir else { return };
        // Supersede any winding-down thread from a previous run, then capture
        // the generation this thread must live under.
        let my_generation = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.stop.store(false, Ordering::Relaxed);
        *self.samples.lock().unwrap_or_else(|e| e.into_inner()) = Vec::new();
        *self.started.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        *self.vehicle.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let samples = self.samples.clone();
        let vehicle = self.vehicle.clone();
        let stop = self.stop.clone();
        let generation = self.generation.clone();
        let started = self.started.clone();
        // A spawn failure is best-effort and silently leaves the recording
        // waypoint-less — same degradation as the input listener thread.
        let _ = thread::Builder::new()
            .name("vicebench-position-sampler".into())
            .spawn(move || {
                let samples_seen = samples.clone();
                sampling_loop(
                    dir,
                    samples,
                    stop,
                    generation,
                    my_generation,
                    started,
                    |dir| {
                        let standing = vicehook_plugin::get_standing(dir)?;
                        // Only the first one matters: where the run starts.
                        if samples_seen
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .is_empty()
                        {
                            *vehicle.lock().unwrap_or_else(|e| e.into_inner()) = standing.vehicle;
                        }
                        Ok(standing.at)
                    },
                );
            });
    }

    /// Signals the sampling thread to wind down and returns the buffered
    /// waypoints (taking them — a second call returns empty). Does NOT join the
    /// thread, so a stuck plugin can't block the caller for the plugin's full
    /// timeout; the thread stands down on its own via the stop flag / generation
    /// checks. Safe to call when the sampler was never started.
    pub fn stop(&self) -> (Vec<Waypoint>, Option<u64>) {
        self.stop.store(true, Ordering::Relaxed);
        // Bump the generation so a winding-down thread can't push into a future
        // run's buffer even if a new start() resets `stop` before it notices.
        self.generation.fetch_add(1, Ordering::AcqRel);
        *self.started.lock().unwrap_or_else(|e| e.into_inner()) = None;
        (
            std::mem::take(&mut *self.samples.lock().unwrap_or_else(|e| e.into_inner())),
            self.vehicle
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take(),
        )
    }

    /// Test-only seam: buffers one waypoint as if the plugin had answered with
    /// this position, so tests can exercise the stop path's starting-position
    /// auto-stamp without a live plugin. Stamps `t_ms` from the current run's
    /// start, exactly like the sampling loop does.
    #[cfg(test)]
    pub(crate) fn push_sample_for_test(&self, x: f32, y: f32, z: f32, heading: f32) {
        let t_ms = self
            .started
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .map(|s| s.elapsed().as_millis() as u64)
            .unwrap_or(0);
        self.samples
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Waypoint {
                t_ms,
                x,
                y,
                z,
                heading,
            });
    }
}

/// The sampling loop body, split out so tests can drive it with a fake position
/// source instead of a live plugin. Polls `fetch` at [`SAMPLE_INTERVAL`],
/// buffering each successful sample as a [`Waypoint`] stamped relative to
/// `started`. Exits when `stop` is set, when `generation` no longer matches
/// `my_generation` (a newer run superseded it), or after
/// [`MAX_CONSECUTIVE_FAILURES`] consecutive failures (the plugin isn't answering).
#[allow(clippy::too_many_arguments)]
fn sampling_loop(
    dir: PathBuf,
    samples: Arc<Mutex<Vec<Waypoint>>>,
    stop: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    my_generation: u64,
    started: Arc<Mutex<Option<Instant>>>,
    fetch: impl Fn(&Path) -> anyhow::Result<(f32, f32, f32, f32)>,
) {
    let mut failures = 0;
    while !stop.load(Ordering::Relaxed) && generation.load(Ordering::Acquire) == my_generation {
        match fetch(&dir) {
            Ok((x, y, z, heading)) => {
                failures = 0;
                // Re-check before buffering: `stop()`/a newer `start()` may have
                // landed while `fetch` was in flight. Drop the sample rather than
                // contaminate the (possibly already-taken) buffer.
                if stop.load(Ordering::Relaxed)
                    || generation.load(Ordering::Acquire) != my_generation
                {
                    break;
                }
                let t_ms = started
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .map(|s| s.elapsed().as_millis() as u64)
                    .unwrap_or(0);
                samples
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(Waypoint {
                        t_ms,
                        x,
                        y,
                        z,
                        heading,
                    });
            }
            Err(_) => {
                failures += 1;
                if failures >= MAX_CONSECUTIVE_FAILURES {
                    break;
                }
            }
        }
        // Sleep in slices so stop/generation are noticed promptly even mid-wait.
        let mut waited = Duration::ZERO;
        while waited < SAMPLE_INTERVAL
            && !stop.load(Ordering::Relaxed)
            && generation.load(Ordering::Acquire) == my_generation
        {
            thread::sleep(STOP_POLL_SLICE);
            waited += STOP_POLL_SLICE;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::atomic::AtomicUsize;

    use super::*;

    /// Drives `sampling_loop` on a thread with a fake fetch, waits until the
    /// buffer reaches `want` samples (or gives up), then stops it. Returns the
    /// buffered waypoints.
    fn run_loop(
        fetch: impl Fn(&Path) -> anyhow::Result<(f32, f32, f32, f32)> + Send + 'static,
        want: usize,
    ) -> Vec<Waypoint> {
        let samples = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let generation = Arc::new(AtomicU64::new(1));
        let started = Arc::new(Mutex::new(Some(Instant::now())));
        let (samples_c, stop_c, generation_c, started_c) = (
            samples.clone(),
            stop.clone(),
            generation.clone(),
            started.clone(),
        );
        let handle = thread::spawn(move || {
            sampling_loop(
                PathBuf::new(),
                samples_c,
                stop_c,
                generation_c,
                1,
                started_c,
                fetch,
            );
        });
        // Bounded wait for the buffer to fill, so a broken loop fails the test
        // instead of hanging the join forever.
        let mut waited = 0;
        while samples.lock().unwrap().len() < want && waited < 4_000 {
            thread::sleep(Duration::from_millis(5));
            waited += 5;
        }
        stop.store(true, Ordering::Relaxed);
        handle.join().unwrap();
        std::mem::take(&mut *samples.lock().unwrap())
    }

    /// A responding plugin: each sample is buffered, stamped with a non-decreasing
    /// `t_ms`, and the positions carry through.
    #[test]
    fn sampler_buffers_waypoints_with_increasing_t_ms() {
        let calls = Arc::new(AtomicUsize::new(0));
        let fetch_calls = calls.clone();
        let waypoints = run_loop(
            move |_: &Path| {
                let n = fetch_calls.fetch_add(1, Ordering::Relaxed);
                Ok((n as f32, 10.0, 20.0, 30.0))
            },
            2,
        );
        assert!(
            waypoints.len() >= 2,
            "expected >=2 samples, got {}",
            waypoints.len()
        );
        assert!(
            waypoints.windows(2).all(|w| w[0].t_ms <= w[1].t_ms),
            "t_ms must be non-decreasing: {:?}",
            waypoints.iter().map(|w| w.t_ms).collect::<Vec<_>>()
        );
        assert_eq!(waypoints[0].x, 0.0);
        assert_eq!(waypoints[1].x, 1.0);
        assert_eq!(waypoints[0].y, 10.0);
        assert_eq!(waypoints[0].z, 20.0);
        assert_eq!(waypoints[0].heading, 30.0);
    }

    /// A plugin that never answers: the sampler gives up after
    /// [`MAX_CONSECUTIVE_FAILURES`] consecutive failures instead of spinning for
    /// the whole recording.
    #[test]
    fn sampler_gives_up_after_consecutive_failures() {
        let calls = Arc::new(AtomicUsize::new(0));
        let fetch_calls = calls.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let generation = Arc::new(AtomicU64::new(1));
        let started = Arc::new(Mutex::new(Some(Instant::now())));
        let samples = Arc::new(Mutex::new(Vec::new()));
        let samples_c = samples.clone();
        let handle = thread::spawn(move || {
            sampling_loop(
                PathBuf::new(),
                samples_c,
                stop,
                generation,
                1,
                started,
                move |_: &Path| {
                    fetch_calls.fetch_add(1, Ordering::Relaxed);
                    Err(anyhow::anyhow!("plugin not answering"))
                },
            );
        });
        // The loop must exit on its own (no stop signal) once failures max out.
        handle.join().unwrap();
        assert_eq!(
            calls.load(Ordering::Relaxed),
            MAX_CONSECUTIVE_FAILURES,
            "sampler must stop after exactly {MAX_CONSECUTIVE_FAILURES} failures"
        );
        assert!(samples.lock().unwrap().is_empty());
    }

    /// A superseded generation (a newer run started) makes the old loop stand
    /// down even though `stop` was never set.
    #[test]
    fn sampler_stands_down_when_superseded() {
        let calls = Arc::new(AtomicUsize::new(0));
        let fetch_calls = calls.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let generation = Arc::new(AtomicU64::new(1));
        let started = Arc::new(Mutex::new(Some(Instant::now())));
        let samples = Arc::new(Mutex::new(Vec::new()));
        // Clone before the `move` closure so the originals stay usable after it.
        let (samples_c, stop_c, generation_c) = (samples.clone(), stop.clone(), generation.clone());
        let handle = thread::spawn(move || {
            sampling_loop(
                PathBuf::new(),
                samples_c,
                stop_c,
                generation_c,
                1, // started under generation 1
                started,
                move |_: &Path| {
                    fetch_calls.fetch_add(1, Ordering::Relaxed);
                    Ok((0.0, 0.0, 0.0, 0.0))
                },
            );
        });
        // Let one sample land, then supersede the generation.
        let mut waited = 0;
        while samples.lock().unwrap().is_empty() && waited < 4_000 {
            thread::sleep(Duration::from_millis(5));
            waited += 5;
        }
        generation.fetch_add(1, Ordering::AcqRel); // supersede, without setting stop
        handle.join().unwrap();
        // The loop exited on the generation change, not by running forever.
        assert!(calls.load(Ordering::Relaxed) < 100);
    }

    /// `start()` with no plugin dir is a no-op, and `stop()` on a never-started
    /// sampler returns empty.
    #[test]
    fn sampler_without_plugin_dir_is_a_noop() {
        let sampler = PositionSampler::default();
        sampler.start();
        let waypoints = sampler.stop();
        assert!(waypoints.0.is_empty());
    }
}
