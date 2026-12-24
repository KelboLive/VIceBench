//! The telemetry pump: one background thread that polls the monitor at
//! the same 20 Hz cadence the old egui repaint loop ran at, batches the
//! results, and emits them as a `"telemetry"` event to every window (the
//! main window and the HUD overlay both listen). Everything the frontend
//! needs to redraw — live stats, the active run, recording state, the
//! pending scene, toasts, the onboarding banner, suite/checkpoint state —
//! travels in one [`Telemetry`] payload per batch.
//!
//! The thread also owns the two pieces of frontend-shaped state that the
//! Rust side can't hand over in a single snapshot:
//!
//! - **Hitches** are detected inside `ActiveRun::ingest`, which drops the
//!   run (and its hitches) the moment the target duration is reached —
//!   including the ones its final poll produced. The thread keeps its own
//!   cursor into the run's hitch list, and when a run finishes it reads
//!   the unstreamed tail back from the record `stop_benchmark` saved, so
//!   the final batch of stutters is never lost.
//! - **Toasts** are one-shot: `App.message` is a sticky slot, so the
//!   thread remembers the last message it emitted and only emits a new
//!   toast when the slot's text changes. The frontend auto-dismisses
//!   toasts on its own timer.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::{
    app::{App, CreatorRunPhase, MessageKind, OnboardingStep, relaunch},
    background_load::BackgroundWatch,
    checkpoint::apply_checkpoint,
    metrics::{Hitch, Snapshot},
};

/// One batch of everything the frontend needs to redraw.
#[derive(Clone, Serialize)]
pub struct Telemetry {
    /// Whether the watched game process is currently attached.
    pub attached: bool,
    /// The active benchmark run, if any.
    pub run: Option<RunStatus>,
    /// The most recent sample ever polled this session — sticky, so the
    /// stat tiles keep their last reading while idle instead of blanking.
    pub latest: Option<Snapshot>,
    /// Samples produced since the previous batch (empty when idle).
    pub new_samples: Vec<Snapshot>,
    /// Hitches detected since the previous batch (empty when idle).
    pub new_hitches: Vec<Hitch>,
    /// Whether a scene recording is in progress, and how far along.
    pub recording: RecordingStatus,
    /// Whether a scene-preview playback is currently running, so the
    /// Scenes tab can show "Stop preview" instead of "Preview…".
    pub playing: bool,
    /// The just-stopped recording waiting on a name/save, if any.
    pub pending: Option<PendingSummary>,
    /// A one-shot toast, only when the app's message slot changed.
    pub toast: Option<Toast>,
    /// The first-run checklist, only while the banner should show.
    pub onboarding: Option<OnboardingState>,
    /// Set once when a benchmark run was saved, so the frontend refreshes
    /// History exactly once per finished run.
    pub finished_run_id: Option<String>,
    /// Whether the Dashboard's "in position?" confirmation is armed.
    pub checkpoint_pending: bool,
    /// The result of the checkpoint's auto-apply attempt, if one happened.
    pub auto_apply: Option<AutoApply>,
    /// Seconds left in a verified checkpoint's settle window, while one is
    /// pending — the Dashboard renders this as the auto-start countdown. `None`
    /// when no settle is pending (manual gate, or nothing armed).
    pub checkpoint_settle_remaining_s: Option<f64>,
    /// Where a creator-settings relaunch is in its lifecycle (see
    /// [`crate::app::CreatorRunPhase`]), while one is in flight — the same
    /// projection [`crate::commands`] puts on `AppState`, so the Dashboard's
    /// relaunch banner keeps up to date across the gap without a command
    /// round-trip. `None` when no relaunch is pending.
    pub creator_relaunch: Option<CreatorRunPhase>,
    /// Same projection as [`crate::commands::AppState::creator_relaunch_cold_launch`] —
    /// `true` while `creator_relaunch` is pending and nothing was attached
    /// when it was armed.
    pub creator_relaunch_cold_launch: bool,
    /// Reference-suite progress.
    pub suite: SuiteStatus,
    /// The graphics settings the game launches with, projected from the
    /// cached settings.ini overrides (see [`crate::app::App::settings_values`],
    /// kept up with the file). The HUD renders
    /// these as two pills: upscaler + mode, frame generation + generator.
    /// `None` means the key isn't in settings.ini — the game's own default
    /// (its own TAAU upscaler, no frame generation). This is the *configured*
    /// state the game launches with; nothing here verifies it's active at
    /// runtime from outside the game.
    pub graphics: GraphicsConfig,
    /// How many entries [`crate::error_log`] has recorded this process run
    /// (see [`crate::error_log::count`]). The frontend compares this against
    /// its own last-seen cursor and toasts the difference — the push path
    /// for entries that never went through the `message` slot above, so a
    /// silently-caught error doesn't go unnoticed until someone exports the
    /// log.
    pub error_log_count: u64,
}

/// The four graphics keys the HUD's pills read, straight out of the cached
/// settings.ini overrides. Raw registry choice tokens (`off`/`dlss`/`fsr`/
/// `xess`, `native`/`quality`/…, `off`/`2x`/`3x`/`4x`, `dlss`/`fsr`/`xess`) —
/// the frontend owns the display mapping.
#[derive(Clone, Serialize)]
pub struct GraphicsConfig {
    pub upscaler: Option<String>,
    pub upscaler_mode: Option<String>,
    pub frame_generation: Option<String>,
    pub frame_generator: Option<String>,
}

/// Project the four graphics keys out of the cached settings.ini overrides.
/// Pure map lookups — safe to call every pump tick.
fn graphics_config(values: &crate::settings_ini::Values) -> GraphicsConfig {
    GraphicsConfig {
        upscaler: values.get("upscaler").cloned(),
        upscaler_mode: values.get("upscaler_mode").cloned(),
        frame_generation: values.get("frame_generation").cloned(),
        frame_generator: values.get("frame_generator").cloned(),
    }
}

#[derive(Clone, Serialize)]
pub struct RunStatus {
    pub scene_name: String,
    pub scene_starting_checkpoint: String,
    pub scene_requires_mods: Vec<String>,
    pub elapsed_s: f64,
    pub target_s: f64,
    pub progress: f32,
    pub sample_count: usize,
    pub hitch_count: usize,
    /// The slowest 1% / 0.1% of frames so far this run, averaged — recomputed
    /// fresh every tick from every sample the run has collected so far (see
    /// [`crate::run_record::live_fps_percentile_lows`]), the identical
    /// formula the saved report uses at the end of the run. `0.0` before the
    /// first sample lands, matching that function's empty convention.
    pub low_1pct_fps: f64,
    pub low_0_1pct_fps: f64,
}

#[derive(Clone, Serialize)]
pub struct RecordingStatus {
    pub active: bool,
    pub elapsed_s: f64,
    pub event_count: usize,
}

#[derive(Clone, Serialize)]
pub struct PendingSummary {
    pub duration_s: f64,
    pub event_count: usize,
    pub category: String,
    pub requires_mods: Vec<String>,
    pub starting_checkpoint: String,
    pub scene_state: Option<crate::input_macro::SceneState>,
    /// How many world-space waypoints the scout sampler buffered for this
    /// recording (see [`crate::input_macro::Waypoint`]). `0` for a recording
    /// made without the plugin loaded — the pending card shows a "scouted"
    /// pill only when this is non-zero. A count, not the array: the frontend
    /// only needs it to badge the route, and the full positions stay on the
    /// backend for the closed-loop drive (Phase 3b).
    pub waypoint_count: usize,
    /// How many camera stops a freecam flythrough-in-progress has so far
    /// (see [`crate::input_macro::CamWaypoint`]). `0` for every pending scene
    /// that isn't a freecam flythrough. Unlike [`Self::waypoint_count`]
    /// (filled once, at the moment a scout recording stops), this grows live
    /// while the pending card is open, one `add_cam_waypoint` call at a time
    /// — the Scenes tab shows it as a running count so the person can see
    /// each addition land.
    pub cam_waypoint_count: usize,
    /// The most recently added camera stop's own leg duration in ms (see
    /// [`crate::input_macro::CamWaypoint::leg_ms_override`]'s doc comment
    /// for what "leg" means here) — the HUD overlay's Freecam tile shows
    /// this live. `None` when there's only one stop (or zero): the first
    /// stop has no leg of its own, and every non-freecam pending scene has
    /// zero camera stops.
    pub last_cam_waypoint_leg_ms: Option<u64>,
    /// Every camera stop's own position, leg duration and label, in playback
    /// order — the per-waypoint data [`Self::cam_waypoint_count`] alone can't
    /// carry (a count, not an array). Powers the waypoint editor's per-leg
    /// duration fields (every leg, not just the last), the inline label
    /// field, and the in-editor path diagram. Empty for every pending scene
    /// that isn't a freecam flythrough, same as `cam_waypoint_count` being 0.
    pub cam_waypoints: Vec<CamWaypointRow>,
    /// Every drive-route waypoint's own position and heading, in path order —
    /// the pending-scene twin of [`Self::cam_waypoints`], same reasoning:
    /// [`Self::waypoint_count`] alone can't carry per-point data. Empty for
    /// every pending scene that isn't a scouted route, same as
    /// `waypoint_count` being 0. Powers the in-editor route path diagram.
    pub waypoints: Vec<RouteWaypointRow>,
}

/// One camera stop, projected for the wire — see
/// [`crate::input_macro::CamWaypoint`] for what each field means.
/// `t_ms`/`pitch` aren't included: the editor doesn't need them, and leaving
/// them off keeps this row minimal to what the waypoint editor actually uses.
#[derive(Clone, Serialize)]
pub struct CamWaypointRow {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// Degrees, matching [`crate::input_macro::CamWaypoint::yaw`] — which way
    /// the camera looks, plotted by the path diagram as a short direction
    /// tick on this stop's dot.
    pub yaw: f32,
    /// This stop's own leg-duration override in ms (see
    /// [`crate::input_macro::CamWaypoint::leg_ms_override`]). `None` for the
    /// first stop (no leg of its own) and for any later stop still using the
    /// default even spacing.
    pub leg_ms: Option<u64>,
    pub label: Option<String>,
}

/// One route waypoint, projected for the wire — see
/// [`crate::input_macro::Waypoint`] for what each field means. `t_ms` isn't
/// included: the path diagram only needs the route's shape, not sample
/// timing.
#[derive(Clone, Serialize)]
pub struct RouteWaypointRow {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// Degrees, converted from [`crate::input_macro::Waypoint::heading`]'s
    /// radians — matches [`CamWaypointRow::yaw`]'s unit so the shared path
    /// diagram can treat both as "a direction in degrees" with no
    /// per-source special case.
    pub heading_deg: f32,
}

#[derive(Clone, Serialize)]
pub struct Toast {
    pub text: String,
    pub kind: MessageKind,
}

#[derive(Clone, Serialize)]
pub struct OnboardingState {
    pub steps: Vec<OnboardingStep>,
    /// The tab the banner's "Next step" jumps to: the first unfinished
    /// step, if any.
    pub next_tab: Option<String>,
}

/// `App.scene_state_auto_apply_result` projected for the wire: `None` on
/// the Rust side means "nothing was even attempted", which the frontend
/// renders as no line at all.
#[derive(Clone, Serialize)]
pub struct AutoApply {
    pub applied: bool,
    pub error: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct SuiteStatus {
    pub active: bool,
    /// Scenes still queued (0 once the last scene has started).
    pub remaining: usize,
    pub total: usize,
    /// The scene the suite is on right now, when active.
    pub current_scene: Option<String>,
    /// The status strip's heading for the active suite kind (`None` when no
    /// suite is active), from `SuiteKind::status_label` — an exhaustive
    /// match on `App::suite_kind` so every suite kind gets its own correct,
    /// user-meaningful label instead of the frontend guessing from a flag
    /// or two.
    pub suite_kind_label: Option<String>,
}

/// Spawns the telemetry thread. Polls every 50 ms (20 Hz, matching the
/// old egui loop), emits a batch every 100 ms.
pub fn spawn(handle: AppHandle, app: Arc<Mutex<App>>) {
    // `Builder::spawn` (not `thread::spawn`) so a thread-creation failure —
    // resource exhaustion — returns `Err` instead of panicking through Tauri's
    // setup and killing the app. If it does fail, the whole telemetry stream
    // (FPS, CPU, VRAM, toasts, onboarding) is absent; log it so the export
    // can explain the dead dashboard.
    if let Err(e) = std::thread::Builder::new().spawn(move || {
        let poll = Duration::from_millis(50);
        let emit_every = Duration::from_millis(100);

        let mut latest: Option<Snapshot> = None;
        let mut samples: Vec<Snapshot> = Vec::new();
        let mut hitches: Vec<Hitch> = Vec::new();
        // Cursor into the active run's hitch list; reset whenever the run
        // identity changes (a new run started, or none is active).
        let mut run_identity: Option<Instant> = None;
        let mut hitch_cursor = 0usize;
        // Id of the most recently finished run whose unstreamed hitch tail
        // has been flushed back from its saved record, so each finished
        // run's tail reaches the wire exactly once.
        let mut last_flushed_finished: Option<String> = None;
        // Tail-start cursor for the finished run's flush, keyed by run id.
        // Captured the first time a finished run is seen (while `hitch_cursor`
        // still holds the active-run position from before the run was dropped)
        // and reused on retries, so a failed `load_hitches` doesn't silently
        // lose the tail — and a retry doesn't re-extend from the cursor that
        // gets reset to 0 once `active_run` is gone (which would double-count).
        let mut flush_cursor: Option<(String, usize)> = None;
        // Consecutive failed `load_hitches` attempts for the current finished
        // run. Bounded so a permanently missing record doesn't busy-loop the
        // 50 ms poll forever; reset whenever a new finished run is seen.
        let mut flush_attempts = 0usize;
        // Last message text emitted as a toast, for one-shot dedup.
        let mut last_toast: Option<String> = None;
        let mut last_emit = Instant::now();
        // Edge-trigger latch for the error log: `true` once a failed
        // "telemetry" emit has been recorded, so a persistently failing
        // emit doesn't log every tick. Cleared on the next successful emit.
        let mut emit_failed = false;

        // Phase 4b: the background-load contamination sampler. The watch lives
        // on this thread (its process enumeration runs OFF the global lock);
        // the accumulated stats are committed to the active run each tick so
        // `stop_benchmark` reads them race-free. The watch is (re)created when a
        // new run starts and dropped when none is active — both keyed off the
        // same `run_identity` edge the hitch cursor already tracks below.
        let mut bg_watch: Option<BackgroundWatch> = None;
        // ViceBench's own executable name, so the sampler excludes the benchmark
        // tool itself from the "background load" it measures (see
        // `crate::background_load`). Falls back to the release exe name if the
        // current executable can't be resolved.
        let self_exe = std::env::current_exe()
            .ok()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "vicebench.exe".to_string());

        // Give up flushing a finished run's hitch tail after this many failed
        // `load_hitches` attempts (~2 s at the 50 ms poll) so a permanently
        // missing record doesn't busy-loop the poll forever.
        const FLUSH_MAX_ATTEMPTS: usize = 40;

        // Every lock below is poison-tolerant (`into_inner()`): a panic in some
        // other thread must not take the telemetry thread down with it — this is
        // the app's only data source, and killing it blanks the UI for good.
        // Poisoning means a thread panicked while holding the lock, so the
        // guarded state may be mid-update; recovering it keeps telemetry alive,
        // but the recovery must not be silent — `warn_poisoned` says so.
        let warn_poisoned = || {
            eprintln!(
                "telemetry: app state lock was poisoned — continuing with the recovered state"
            );
        };
        loop {
            // Phase 1 (locked): poll the monitor and extract whatever
            // relaunch-lifecycle transition (apply + relaunch / complete the
            // start / restore on exit) or startup swap-recovery check is due
            // this tick — WITHOUT performing it yet.
            let extract = {
                let mut app = app.lock().unwrap_or_else(|e| {
                    warn_poisoned();
                    e.into_inner()
                });
                app.poll_monitor_extract()
            };

            // Phase 2 (UNLOCKED): the relaunch lifecycle's real I/O — the
            // data-root copy / settings swap / process spawn, the settings-
            // in-effect file read, or the restore-on-exit remove/rename — and
            // the startup crash recovery's settings.ini touches. This used to
            // all run inside the lock held above (the relaunch-lock audit's
            // Critical finding: a full recursive folder copy and a process
            // spawn, driven from inside this thread's own lock acquisition
            // every ~50 ms); now none of it runs with the global `Mutex<App>`
            // held, matching the checkpoint round-trip's discipline below.
            let swap_results = extract.swap_sites.map(relaunch::apply_swap_recovery);
            let relaunch_outcome = extract.transition.map(relaunch::apply_relaunch_transition);

            // Phase 4b (UNLOCKED): background-load contamination sampling. The
            // watch lives on this thread — enumerating every process is blocking
            // I/O, so it runs OFF the global lock (same discipline as the
            // relaunch/checkpoint round-trips above). `poll()` self-throttles to
            // 2 Hz, so most ticks return `None` and skip the commit; when a
            // sample lands, commit the accumulated stats to the active run so
            // `stop_benchmark` reads them race-free (the commit and the stop both
            // go through the `Mutex<App>`, so the lock serializes them — no
            // take/put-back window to lose a sample). A run with no samples yet
            // keeps `background_stats: None`, which stamps a clean (not guessed)
            // `contaminated` flag.
            if let Some(watch) = bg_watch.as_mut() && watch.poll().is_some() {
                let stats = watch.stats();
                let mut app = app.lock().unwrap_or_else(|e| {
                    warn_poisoned();
                    e.into_inner()
                });
                if let Some(run) = app.active_run.as_mut() {
                    run.background_stats = Some(stats);
                }
            }

            // Phase 3 (locked): commit the relaunch/swap outcome (may start a
            // run), ingest this tick's rows into whatever run is now active,
            // auto-stop it if finished, and take any checkpoint plan a suite
            // advance just armed — same relative order the old monolithic
            // `poll_monitor` + immediate take had.
            let (run_save, pending_apply, settings_changed) = {
                let mut app = app.lock().unwrap_or_else(|e| {
                    warn_poisoned();
                    e.into_inner()
                });
                let run_save =
                    app.poll_monitor_commit(extract.rows.clone(), swap_results, relaunch_outcome);
                // A suite auto-advance that just finished a scene may have
                // armed a checkpoint during the commit's auto-stop; take
                // the plan out so the blocking round-trip runs unlocked.
                let apply = app.pending_checkpoint_apply.take();
                // Mark the upcoming unlocked teleport as in-flight so a Confirm
                // landing during the round-trip is refused instead of starting a
                // benchmark the teleport would then corrupt mid-run.
                if let Some(apply) = &apply {
                    app.mark_checkpoint_apply_in_flight(apply.epoch);
                }
                (run_save, apply, std::mem::take(&mut app.settings_changed))
            };
            if settings_changed {
                let _ = handle.emit("app-state-changed", ());
            }
            samples.extend(extract.rows);

            // The auto-stop inside poll_monitor may have handed back a finished
            // run to save. Complete it with the lock RELEASED — the exe hash /
            // git probe / file writes are the blocking part — then re-lock to
            // publish. The suite advance inside publish can arm a checkpoint;
            // take it here (when nothing else is already pending) so it is
            // applied in this same tick, matching the old synchronous path.
            let mut checkpoint_apply = pending_apply;
            if let Some(run_save) = run_save {
                // Phase 2b (UNLOCKED): the History rescan the publish needs —
                // O(every saved run) and growing unboundedly, so it must not run
                // under the lock (same split as `delete_run_inner`). Take the
                // store handle before `save` consumes the pending; only rescan
                // when the save succeeded.
                let store = run_save.store();
                let (record, result) = run_save.save();
                let history = if result.is_ok() {
                    Some(store.list_with_failures())
                } else {
                    None
                };
                let mut app = app.lock().unwrap_or_else(|e| {
                    warn_poisoned();
                    e.into_inner()
                });
                app.publish_run_save(record, result, history);
                if checkpoint_apply.is_none() {
                    checkpoint_apply = app.pending_checkpoint_apply.take();
                    if let Some(apply) = &checkpoint_apply {
                        app.mark_checkpoint_apply_in_flight(apply.epoch);
                    }
                }
            }

            // Setting a scene up takes seconds, and minutes when the game is
            // still loading. On a thread of its own, so the numbers on screen
            // and every other tick carry on meanwhile.
            if let Some(apply) = checkpoint_apply {
                let shared = app.clone();
                let epoch = apply.epoch;
                let carry_out = move || {
                    let lock = || shared.lock().unwrap_or_else(|e| e.into_inner());
                    let result =
                        crate::checkpoint::wait_for_game(&apply, || lock().checkpoint_gen == epoch)
                            .and_then(|()| apply_checkpoint(&apply));
                    // Dropped there when it was called off in the meantime.
                    lock().checkpoint_finish(epoch, result);
                };
                if let Err(e) = std::thread::Builder::new()
                    .name("vicebench-scene-setup".into())
                    .spawn(carry_out)
                {
                    app.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .checkpoint_finish(epoch, Err(format!("couldn't start a thread: {e}")));
                }
            }

            // Collect hitches from the active run, keeping the cursor in
            // step with the run's identity. When a run finishes,
            // `poll_monitor`'s auto-stop ingests the final rows and drops
            // the run in the same call, so its last hitches are no longer
            // reachable from `active_run` — but `stop_benchmark` saved the
            // full hitch list before dropping it, so read the unstreamed
            // tail back from the saved record. This runs before the cursor
            // reset below, and also covers the suite path, where the next
            // scene starts inside the same poll and `active_run` is already
            // `Some` again by the time we look.
            {
                let app = app.lock().unwrap_or_else(|e| {
                    warn_poisoned();
                    e.into_inner()
                });

                if let Some(finished) = app.last_finished_run.as_ref()
                    && last_flushed_finished.as_deref() != Some(finished.id.as_str())
                {
                    // Tail-start cursor: on the first look at a finished run,
                    // `hitch_cursor` still holds the active-run position from
                    // before the run was dropped, so `saved[cursor..]` is
                    // exactly the unstreamed tail. On a retry, reuse the
                    // captured value — the live cursor is reset to 0 once
                    // `active_run` is gone, so reading from it again would
                    // double-count the hitches already streamed.
                    let tail_start = match &flush_cursor {
                        Some((id, cur)) if id.as_str() == finished.id.as_str() => *cur,
                        _ => {
                            flush_attempts = 0;
                            hitch_cursor
                        }
                    };
                    match app.run_store.load_hitches(&finished.id) {
                        Ok(saved) => {
                            if tail_start < saved.len() {
                                hitches.extend_from_slice(&saved[tail_start..]);
                            }
                            last_flushed_finished = Some(finished.id.clone());
                            flush_cursor = Some((finished.id.clone(), tail_start));
                        }
                        Err(_) => {
                            // Transient load failure: remember the tail start
                            // and retry on a later poll. Give up after a
                            // bounded number of attempts so a permanently
                            // missing record doesn't busy-loop the poll.
                            flush_cursor = Some((finished.id.clone(), tail_start));
                            flush_attempts += 1;
                            if flush_attempts >= FLUSH_MAX_ATTEMPTS {
                                last_flushed_finished = Some(finished.id.clone());
                                // Giving up means the tail never reaches the
                                // wire (and the run record's hitch list stays
                                // short) — log it once, so the export shows
                                // why a finished run's hitches are missing.
                                crate::error_log::record(
                                    crate::error_log::LogLevel::Error,
                                    "telemetry",
                                    format!(
                                        "gave up flushing run {}'s hitch tail after {} attempts — those hitches won't reach the run record",
                                        finished.id.as_str(),
                                        FLUSH_MAX_ATTEMPTS
                                    ),
                                );
                            }
                        }
                    }
                }

                match &app.active_run {
                    Some(run) => {
                        if run_identity != Some(run.started_at) {
                            run_identity = Some(run.started_at);
                            hitch_cursor = 0;
                            // Phase 4b: a new run just started — give it a fresh
                            // background watch (the old run's samples are gone).
                            // The game exe is the watched process ViceBench
                            // monitors (`config.target_exe`); ViceBench's own exe
                            // and its helper processes are excluded inside the
                            // sampler (see `crate::background_load`).
                            bg_watch = Some(BackgroundWatch::new(
                                app.config.target_exe.clone(),
                                self_exe.clone(),
                            ));
                        }
                        if hitch_cursor < run.hitches.len() {
                            hitches.extend_from_slice(&run.hitches[hitch_cursor..]);
                            hitch_cursor = run.hitches.len();
                        }
                    }
                    None => {
                        run_identity = None;
                        hitch_cursor = 0;
                        // Phase 4b: no run active — drop the watch so the next
                        // run starts with a clean sampler.
                        bg_watch = None;
                    }
                }
            }

            // A verified checkpoint's settle window just expired — start the
            // measured run on its own (auto-confirm) BEFORE this tick's emit, so
            // the countdown banner is replaced by the run in the same batch and
            // the wire never shows a stale "starting in 0s". A no-op unless the
            // gate is still armed (a confirm/cancel in between disarms it).
            {
                let mut app = app.lock().unwrap_or_else(|e| {
                    warn_poisoned();
                    e.into_inner()
                });
                if app.checkpoint_settle_due() {
                    app.settle_complete_start();
                }
            }

            if last_emit.elapsed() >= emit_every {
                last_emit = Instant::now();

                let app = app.lock().unwrap_or_else(|e| {
                    warn_poisoned();
                    e.into_inner()
                });
                for row in &samples {
                    latest = Some(*row);
                }

                // Message slot → one-shot toast on change. Reset the dedup
                // whenever the slot is empty: the slot expires after 6 s, and
                // without this reset a later message carrying the SAME text
                // would be suppressed forever (the dedup would still remember
                // the first one). Resetting on empty means each fresh message
                // toasts once, and the same message still isn't re-toasted on
                // every 100 ms emit while it sits in the slot.
                let toast = match &app.message {
                    Some((text, kind, _)) => {
                        if last_toast.as_deref() == Some(text.as_str()) {
                            None
                        } else {
                            last_toast = Some(text.clone());
                            Some(Toast {
                                text: text.clone(),
                                kind: *kind,
                            })
                        }
                    }
                    None => {
                        last_toast = None;
                        None
                    }
                };

                let finished_run_id = app
                    .last_finished_run
                    .as_ref()
                    .map(|r| r.id.clone())
                    .filter(|_| app.active_run.is_none());

                let payload = Telemetry {
                    attached: app.monitor.is_attached(),
                    run: app.active_run.as_ref().map(|run| {
                        let (low_1pct_fps, low_0_1pct_fps) = run.low_pcts();
                        RunStatus {
                            scene_name: run.scene_name.clone(),
                            scene_starting_checkpoint: run.scene_starting_checkpoint.clone(),
                            scene_requires_mods: run.scene_requires_mods.clone(),
                            elapsed_s: run.elapsed().as_secs_f64(),
                            target_s: run.target_duration.as_secs_f64(),
                            progress: run.progress(),
                            sample_count: run.samples.len(),
                            hitch_count: run.hitches.len(),
                            low_1pct_fps,
                            low_0_1pct_fps,
                        }
                    }),
                    latest,
                    new_samples: std::mem::take(&mut samples),
                    new_hitches: std::mem::take(&mut hitches),
                    recording: RecordingStatus {
                        active: app.input.is_recording(),
                        elapsed_s: app.input.recording_elapsed().as_secs_f32() as f64,
                        event_count: app.input.recorded_event_count(),
                    },
                    playing: app.input.is_playing(),
                    pending: app
                        .pending_macro
                        .as_ref()
                        .map(crate::commands::pending_summary),
                    toast,
                    onboarding: app.onboarding_visible().then(|| OnboardingState {
                        steps: app.onboarding_steps(),
                        next_tab: app.onboarding_next_tab().map(str::to_string),
                    }),
                    finished_run_id,
                    checkpoint_pending: app.checkpoint_confirm_pending,
                    auto_apply: app.scene_state_auto_apply_result.as_ref().map(|r| match r {
                        Ok(()) => AutoApply {
                            applied: true,
                            error: None,
                        },
                        Err(reason) => AutoApply {
                            applied: false,
                            error: Some(reason.clone()),
                        },
                    }),
                    checkpoint_settle_remaining_s: app
                        .checkpoint_confirm_pending
                        .then(|| {
                            app.checkpoint_settle_until
                                .map(|t| t.saturating_duration_since(Instant::now()).as_secs_f64())
                        })
                        .flatten(),
                    creator_relaunch: app.pending_creator_run.as_ref().map(|p| p.phase),
                    creator_relaunch_cold_launch: app
                        .pending_creator_run
                        .as_ref()
                        .is_some_and(|p| p.cold_launch),
                    suite: SuiteStatus {
                        active: app.suite_active,
                        remaining: app.suite_queue.len(),
                        total: app.suite_total,
                        current_scene: app
                            .suite_active
                            .then(|| {
                                app.selected_scene
                                    .and_then(|i| app.scenes.get(i))
                                    .map(|(_, m)| m.name.clone())
                            })
                            .flatten(),
                        suite_kind_label: app.suite_kind.as_ref().map(|k| k.status_label().to_string()),
                    },
                    graphics: graphics_config(&app.settings_values),
                    error_log_count: crate::error_log::count(),
                };
                drop(app);

                // Broadcast to every window — the main window drives the
                // tabs; the HUD overlay reads the same payload. A failed
                // emit blanks the UI until it recovers; log the transition
                // into failure only (a persistently failing emit would
                // otherwise log every tick).
                if let Err(e) = handle.emit("telemetry", &payload) {
                    if !emit_failed {
                        emit_failed = true;
                        crate::error_log::record(
                            crate::error_log::LogLevel::Error,
                            "telemetry",
                            format!(
                                "telemetry emit failed ({e}) — the UI is stale until it recovers"
                            ),
                        );
                    }
                } else {
                    emit_failed = false;
                }
            }

            // Housekeeping that doesn't need to reach the wire every tick:
            // pick up hotkey-driven recording start/stop, drain a HUD-toggle
            // hotkey press, expire the message slot, and lock in the
            // onboarding dismissal once all steps are done on their own.
            // `hud_toggle` carries the drain out past the lock so the event
            // can be emitted after it's released.
            let hud_toggle;
            let cam_waypoint_presses;
            let undo_cam_waypoint_presses;
            let cam_waypoint_leg_increase_presses;
            let cam_waypoint_leg_decrease_presses;
            let freecam_overlay_detail_toggle;
            {
                let mut app = app.lock().unwrap_or_else(|e| {
                    warn_poisoned();
                    e.into_inner()
                });
                app.poll_hotkey();
                // A HUD-toggle hotkey press can't create/close the overlay
                // window here — this thread has no message pump for WebView2
                // window creation — so flag it and let the frontend run the
                // same async command the Dashboard button uses. One drain =
                // one toggle, so a press pair inside one poll can't
                // double-fire the window.
                hud_toggle = app.input.take_hud_toggle();
                // Same reasoning for the camera-waypoint hotkey: adding a
                // waypoint is a blocking plugin round-trip (`get_position`),
                // which this thread shouldn't do while holding the app lock
                // (every other game-driving call already runs unlocked — see
                // `capture_position_inner`), so just count the presses here
                // and let the frontend call `add_cam_waypoint` once per press.
                cam_waypoint_presses = app.input.take_cam_waypoint_presses();
                // Same reasoning again for the undo-last-waypoint hotkey:
                // removing a stop re-renumbers every later one's `t_ms`,
                // which is plain in-memory work (no plugin round-trip), but
                // the frontend still owns running it so a dropped emit (no
                // window, bridge gone) surfaces the same way every other
                // hotkey-driven command's failure does.
                undo_cam_waypoint_presses = app.input.take_undo_cam_waypoint_presses();
                // Same reasoning again for the two leg-nudge hotkeys —
                // plain in-memory renumbering, no plugin round-trip, but
                // still run from the frontend for the same dropped-emit
                // visibility.
                cam_waypoint_leg_increase_presses =
                    app.input.take_cam_waypoint_leg_increase_presses();
                cam_waypoint_leg_decrease_presses =
                    app.input.take_cam_waypoint_leg_decrease_presses();
                // The overlay-detail toggle needs no frontend command at
                // all (see `take_freecam_overlay_detail_toggle`'s own doc
                // comment) — drained here purely so it can be emitted
                // below, same as every other hotkey.
                freecam_overlay_detail_toggle = app.input.take_freecam_overlay_detail_toggle();
                let expired = app
                    .message
                    .as_ref()
                    .is_some_and(|(_, _, at)| at.elapsed() >= Duration::from_secs(6));
                if expired {
                    app.message = None;
                }
                app.onboarding_tick();
            }
            if hud_toggle {
                // The frontend listens for this and calls `toggle_hud` — the
                // proven async path for creating/closing the overlay window.
                if let Err(e) = handle.emit("hud-toggle", ()) {
                    // The press is lost if the emit fails (no window to
                    // receive it, or the bridge is gone) — tell the person
                    // instead of swallowing the hotkey press silently.
                    let mut app = app.lock().unwrap_or_else(|e| {
                        warn_poisoned();
                        e.into_inner()
                    });
                    app.notify(
                        format!("Couldn't reach the app for the HUD hotkey: {e}"),
                        MessageKind::Warn,
                    );
                }
            }
            // One emit per press (not one emit carrying the count): the
            // frontend's handler is the existing single-waypoint
            // `add_cam_waypoint` call, so firing it once per press is
            // simpler than teaching it to loop over a count, and presses are
            // rare enough (a person tapping a key, not a tight loop) that the
            // extra emits cost nothing.
            for _ in 0..cam_waypoint_presses {
                if let Err(e) = handle.emit("cam-waypoint-hotkey", ()) {
                    let mut app = app.lock().unwrap_or_else(|e| {
                        warn_poisoned();
                        e.into_inner()
                    });
                    app.notify(
                        format!("Couldn't reach the app for the camera-waypoint hotkey: {e}"),
                        MessageKind::Warn,
                    );
                    break;
                }
            }
            // Same one-emit-per-press treatment for the undo hotkey — each
            // press undoes exactly one stop, so each lands its own event
            // rather than batching a count into one.
            for _ in 0..undo_cam_waypoint_presses {
                if let Err(e) = handle.emit("undo-cam-waypoint-hotkey", ()) {
                    let mut app = app.lock().unwrap_or_else(|e| {
                        warn_poisoned();
                        e.into_inner()
                    });
                    app.notify(
                        format!("Couldn't reach the app for the undo-waypoint hotkey: {e}"),
                        MessageKind::Warn,
                    );
                    break;
                }
            }
            // Same one-emit-per-press treatment for the two leg-nudge
            // hotkeys — each press nudges the duration by one step, so each
            // lands its own event.
            for _ in 0..cam_waypoint_leg_increase_presses {
                if let Err(e) = handle.emit("cam-waypoint-leg-increase-hotkey", ()) {
                    let mut app = app.lock().unwrap_or_else(|e| {
                        warn_poisoned();
                        e.into_inner()
                    });
                    app.notify(
                        format!("Couldn't reach the app for the leg-increase hotkey: {e}"),
                        MessageKind::Warn,
                    );
                    break;
                }
            }
            for _ in 0..cam_waypoint_leg_decrease_presses {
                if let Err(e) = handle.emit("cam-waypoint-leg-decrease-hotkey", ()) {
                    let mut app = app.lock().unwrap_or_else(|e| {
                        warn_poisoned();
                        e.into_inner()
                    });
                    app.notify(
                        format!("Couldn't reach the app for the leg-decrease hotkey: {e}"),
                        MessageKind::Warn,
                    );
                    break;
                }
            }
            // Unlike every hotkey above, a dropped emit here just means the
            // HUD stays in whichever tier it was already in — there's no
            // command whose effect could be silently lost, so (unlike the
            // others) this one doesn't notify on failure.
            if freecam_overlay_detail_toggle {
                let _ = handle.emit("freecam-overlay-detail-toggle", ());
            }

            std::thread::sleep(poll);
        }
    }) {
        crate::error_log::record(
            crate::error_log::LogLevel::Error,
            "telemetry",
            format!("telemetry thread failed to spawn ({e}) — live stats will be absent"),
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::sync::{Arc, Mutex};

    use serde_json::json;

    use super::{
        AutoApply, GraphicsConfig, OnboardingState, PendingSummary, RecordingStatus, RunStatus,
        SuiteStatus, Telemetry, Toast,
    };
    use crate::app::{CreatorRunPhase, MessageKind, OnboardingStep, StepFocus};
    use crate::input_macro::SceneState;
    use crate::metrics::{Hitch, Snapshot};

    /// One row of the sample stream, exactly as `Monitor::poll` emits it.
    fn snapshot(t_ms: u64, frame_ms: f64) -> Snapshot {
        Snapshot {
            t_ms,
            fps: 1000.0 / frame_ms,
            frame_ms,
            cpu_process_percent: 12.5,
            cpu_system_percent: 30.0,
            ram_process_mb: 512.0,
            ram_system_used_mb: 8192.0,
            vram_used_mb: 1024.0,
            vram_budget_mb: 1024.0,
            vram_valid: true,
            gpu: crate::gpu_telemetry::GpuTelemetry::default(),
        }
    }

    /// A batch with every field populated — the shape the frontend sees on a
    /// busy tick (run active, recording, toast, onboarding, suite, settle).
    fn full_payload() -> Telemetry {
        Telemetry {
            attached: true,
            run: Some(RunStatus {
                scene_name: "test scene".to_string(),
                scene_starting_checkpoint: "starting point".to_string(),
                scene_requires_mods: vec!["required mod".to_string()],
                elapsed_s: 3.0,
                target_s: 10.0,
                progress: 0.5,
                sample_count: 60,
                hitch_count: 1,
                low_1pct_fps: 58.0,
                low_0_1pct_fps: 52.0,
            }),
            latest: Some(snapshot(50, 16.0)),
            new_samples: vec![snapshot(0, 16.0), snapshot(50, 16.0)],
            new_hitches: vec![Hitch {
                t_ms: 100,
                frame_ms: 120.0,
                over_baseline_ms: 70.0,
            }],
            recording: RecordingStatus {
                active: true,
                elapsed_s: 2.5,
                event_count: 40,
            },
            playing: true,
            pending: Some(PendingSummary {
                duration_s: 5.0,
                event_count: 12,
                category: "test".to_string(),
                requires_mods: Vec::new(),
                starting_checkpoint: String::new(),
                scene_state: Some(SceneState {
                    vehicle_model_key: Some(9_007_199_254_740_993),
                    ..SceneState::default()
                }),
                waypoint_count: 0,
                cam_waypoint_count: 0,
                last_cam_waypoint_leg_ms: None,
                cam_waypoints: Vec::new(),
                waypoints: Vec::new(),
            }),
            toast: Some(Toast {
                text: "run saved".to_string(),
                kind: MessageKind::Info,
            }),
            onboarding: Some(OnboardingState {
                steps: vec![OnboardingStep {
                    label: "First step".to_string(),
                    done: false,
                    tab: "dashboard",
                    focus: Some(StepFocus {
                        card: "plugins",
                        row: None,
                    }),
                }],
                next_tab: Some("dashboard".to_string()),
            }),
            finished_run_id: Some("run-1".to_string()),
            checkpoint_pending: false,
            auto_apply: Some(AutoApply {
                applied: true,
                error: None,
            }),
            checkpoint_settle_remaining_s: Some(4.5),
            creator_relaunch: Some(CreatorRunPhase::WaitAttach),
            creator_relaunch_cold_launch: true,
            suite: SuiteStatus {
                active: true,
                remaining: 2,
                total: 3,
                current_scene: Some("test scene".to_string()),
                suite_kind_label: None,
            },
            graphics: GraphicsConfig {
                upscaler: Some("dlss".to_string()),
                upscaler_mode: Some("quality".to_string()),
                frame_generation: Some("2x".to_string()),
                frame_generator: Some("dlss".to_string()),
            },
            error_log_count: 7,
        }
    }

    /// The wire contract: every top-level field the frontend reads is present
    /// under its exact name, with the nested shapes it parses.
    #[test]
    fn a_full_batch_serializes_with_the_wire_field_names() {
        let json = serde_json::to_value(full_payload()).unwrap();

        assert_eq!(json["attached"], json!(true));
        assert_eq!(json["playing"], json!(true));
        assert_eq!(json["checkpoint_pending"], json!(false));
        assert_eq!(json["finished_run_id"], json!("run-1"));
        assert_eq!(json["checkpoint_settle_remaining_s"], json!(4.5));
        assert_eq!(json["creator_relaunch"], json!("WaitAttach"));

        let run = &json["run"];
        assert_eq!(run["scene_name"], json!("test scene"));
        assert_eq!(run["scene_starting_checkpoint"], json!("starting point"));
        assert_eq!(run["scene_requires_mods"], json!(["required mod"]));
        assert_eq!(run["elapsed_s"], json!(3.0));
        assert_eq!(run["target_s"], json!(10.0));
        assert_eq!(run["progress"], json!(0.5));
        assert_eq!(run["sample_count"], json!(60));
        assert_eq!(run["hitch_count"], json!(1));

        let latest = &json["latest"];
        assert_eq!(latest["t_ms"], json!(50));
        assert_eq!(latest["fps"], json!(62.5));
        assert_eq!(latest["frame_ms"], json!(16.0));
        assert_eq!(latest["cpu_process_percent"], json!(12.5));
        assert_eq!(latest["ram_process_mb"], json!(512.0));
        assert_eq!(latest["vram_used_mb"], json!(1024.0));

        let samples = json["new_samples"].as_array().unwrap();
        assert_eq!(samples.len(), 2);
        assert_eq!(samples[0]["t_ms"], json!(0));

        let hitches = json["new_hitches"].as_array().unwrap();
        assert_eq!(hitches.len(), 1);
        assert_eq!(hitches[0]["t_ms"], json!(100));
        assert_eq!(hitches[0]["frame_ms"], json!(120.0));
        assert_eq!(hitches[0]["over_baseline_ms"], json!(70.0));

        let recording = &json["recording"];
        assert_eq!(recording["active"], json!(true));
        assert_eq!(recording["elapsed_s"], json!(2.5));
        assert_eq!(recording["event_count"], json!(40));

        let pending = &json["pending"];
        assert_eq!(pending["duration_s"], json!(5.0));
        assert_eq!(pending["event_count"], json!(12));
        assert_eq!(pending["category"], json!("test"));

        let toast = &json["toast"];
        assert_eq!(toast["text"], json!("run saved"));
        assert_eq!(toast["kind"], json!("Info"));

        let onboarding = &json["onboarding"];
        let steps = onboarding["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0]["label"], json!("First step"));
        assert_eq!(steps[0]["done"], json!(false));
        assert_eq!(steps[0]["tab"], json!("dashboard"));
        assert_eq!(onboarding["next_tab"], json!("dashboard"));

        let suite = &json["suite"];
        assert_eq!(suite["active"], json!(true));
        assert_eq!(suite["remaining"], json!(2));
        assert_eq!(suite["total"], json!(3));
        assert_eq!(suite["current_scene"], json!("test scene"));

        let graphics = &json["graphics"];
        assert_eq!(graphics["upscaler"], json!("dlss"));
        assert_eq!(graphics["upscaler_mode"], json!("quality"));
        assert_eq!(graphics["frame_generation"], json!("2x"));
        assert_eq!(graphics["frame_generator"], json!("dlss"));

        assert_eq!(json["error_log_count"], json!(7));
    }

    /// An idle tick: everything absent serializes as `null` (never omitted),
    /// and the batch arrays are empty — the frontend's "nothing to redraw"
    /// shape.
    #[test]
    fn an_idle_batch_renders_absent_state_as_null() {
        let payload = Telemetry {
            attached: false,
            run: None,
            latest: None,
            new_samples: Vec::new(),
            new_hitches: Vec::new(),
            recording: RecordingStatus {
                active: false,
                elapsed_s: 0.0,
                event_count: 0,
            },
            playing: false,
            pending: None,
            toast: None,
            onboarding: None,
            finished_run_id: None,
            checkpoint_pending: false,
            auto_apply: None,
            checkpoint_settle_remaining_s: None,
            creator_relaunch: None,
            creator_relaunch_cold_launch: false,
            suite: SuiteStatus {
                active: false,
                remaining: 0,
                total: 0,
                current_scene: None,
                suite_kind_label: None,
            },
            graphics: GraphicsConfig {
                upscaler: None,
                upscaler_mode: None,
                frame_generation: None,
                frame_generator: None,
            },
            error_log_count: 0,
        };
        let json = serde_json::to_value(payload).unwrap();

        for key in [
            "run",
            "latest",
            "pending",
            "toast",
            "onboarding",
            "finished_run_id",
            "auto_apply",
            "checkpoint_settle_remaining_s",
            "creator_relaunch",
        ] {
            assert!(
                json[key].is_null(),
                "`{key}` must serialize as null, not be omitted"
            );
        }
        assert_eq!(json["new_samples"], json!([]));
        assert_eq!(json["new_hitches"], json!([]));
        assert!(json["suite"]["current_scene"].is_null());
        assert_eq!(json["attached"], json!(false));
        assert_eq!(json["creator_relaunch_cold_launch"], json!(false));
        assert_eq!(json["recording"]["active"], json!(false));
        // graphics is always present (the HUD's pills need it every tick), but
        // with no settings.ini overrides every key serializes as null — the
        // game's own defaults.
        for key in [
            "upscaler",
            "upscaler_mode",
            "frame_generation",
            "frame_generator",
        ] {
            assert!(
                json["graphics"][key].is_null(),
                "`graphics.{key}` must serialize as null, not be omitted"
            );
        }
    }

    /// The projection `spawn` writes for the scene-state auto-apply attempt:
    /// success carries no error, failure carries the reason — `None` on the
    /// Rust side means "nothing attempted" and stays absent entirely.
    #[test]
    fn auto_apply_projects_success_and_failure_shapes() {
        let ok = serde_json::to_value(AutoApply {
            applied: true,
            error: None,
        })
        .unwrap();
        assert_eq!(ok, json!({ "applied": true, "error": null }));

        let failed = serde_json::to_value(AutoApply {
            applied: false,
            error: Some("the companion plugin is not running".to_string()),
        })
        .unwrap();
        assert_eq!(
            failed,
            json!({ "applied": false, "error": "the companion plugin is not running" })
        );
    }

    /// The toast kind crosses the wire as the variant name the frontend
    /// switches on.
    #[test]
    fn toast_kind_serializes_as_the_variant_name() {
        for (kind, name) in [
            (MessageKind::Info, "Info"),
            (MessageKind::Warn, "Warn"),
            (MessageKind::Error, "Error"),
        ] {
            let toast = serde_json::to_value(Toast {
                text: "message".to_string(),
                kind,
            })
            .unwrap();
            assert_eq!(toast["kind"], json!(name));
        }
    }

    /// A pending recording's captured scene state rides along on the wire,
    /// and the 64-bit vehicle key stays exact: it crosses as a decimal string
    /// because a JavaScript number would round anything past 2^53.
    #[test]
    fn pending_scene_state_carries_the_vehicle_key_as_a_decimal_string() {
        let key: u64 = 9_007_199_254_740_993; // 2^53 + 1: past JS's exact-integer range.
        let payload = Telemetry {
            pending: Some(PendingSummary {
                duration_s: 1.0,
                event_count: 1,
                category: String::new(),
                requires_mods: Vec::new(),
                starting_checkpoint: String::new(),
                scene_state: Some(SceneState {
                    vehicle_model_key: Some(key),
                    ..SceneState::default()
                }),
                waypoint_count: 0,
                cam_waypoint_count: 0,
                last_cam_waypoint_leg_ms: None,
                cam_waypoints: Vec::new(),
                waypoints: Vec::new(),
            }),
            ..full_payload()
        };
        let json = serde_json::to_value(payload).unwrap();
        let on_wire = &json["pending"]["scene_state"]["vehicle_model_key"];
        assert_eq!(
            on_wire.as_str(),
            Some("9007199254740993"),
            "the key must cross the wire as a decimal string, not a number"
        );
        assert_eq!(on_wire.as_str().unwrap().parse::<u64>(), Ok(key));
    }

    /// The payload is cloned and emitted across thread boundaries, so it must
    /// stay `Clone + Send`, and a clone serializes identically.
    #[test]
    fn the_payload_is_clone_and_send() {
        fn assert_clone<T: Clone>() {}
        fn assert_send<T: Send>() {}
        assert_clone::<Telemetry>();
        assert_send::<Telemetry>();

        let payload = full_payload();
        let clone = payload.clone();
        assert_eq!(
            serde_json::to_value(payload).unwrap(),
            serde_json::to_value(clone).unwrap()
        );
    }

    /// Poison recovery: every lock site in [`super::spawn`] wraps its `lock()`
    /// in `unwrap_or_else(|e| e.into_inner())` so a panic in another thread
    /// can't take the telemetry thread down with it. The sites live inside the
    /// pump loop, which needs a live `AppHandle` and can't run in a unit test —
    /// but the recovery idiom itself can, and this locks in what it must
    /// guarantee: a poisoned lock still yields the guarded state, every later
    /// `lock()` still reports `Err` (poison is sticky — that's why each site
    /// carries its own recovery), and recovery never panics.
    #[test]
    fn a_poisoned_state_lock_recovers_without_panicking() {
        struct Guarded {
            ticks: u32,
        }
        let state = Arc::new(Mutex::new(Guarded { ticks: 7 }));

        let poisoner = {
            let state = Arc::clone(&state);
            std::thread::spawn(move || {
                let mut guard = state.lock().unwrap();
                guard.ticks += 1;
                panic!("simulated panic while holding the lock");
            })
        };
        assert!(
            poisoner.join().is_err(),
            "the panicking thread must have poisoned the lock"
        );

        // The same recovery `spawn` applies at every lock site: take the inner
        // state and keep going — no panic, and the guarded value survived.
        let recovered = state.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(recovered.ticks, 8);
        drop(recovered);

        // Poison is sticky: a plain `lock()` still fails afterward, so a single
        // recovery elsewhere wouldn't be enough — each site must recover on its
        // own, which is exactly what the `unwrap_or_else` wrapper does.
        assert!(state.lock().is_err());
        let again = state.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(again.ticks, 8);
    }
}
