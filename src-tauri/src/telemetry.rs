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
    app::{App, MessageKind, OnboardingStep},
    checkpoint::apply_checkpoint,
    metrics::{Hitch, Snapshot},
    scene_templates::SCENE_TEMPLATES,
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
    /// Reference-suite progress.
    pub suite: SuiteStatus,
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
}

/// Spawns the telemetry thread. Polls every 50 ms (20 Hz, matching the
/// old egui loop), emits a batch every 100 ms.
pub fn spawn(handle: AppHandle, app: Arc<Mutex<App>>) {
    std::thread::spawn(move || {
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
            let (rows, pending_apply) = {
                let mut app = app.lock().unwrap_or_else(|e| {
                    warn_poisoned();
                    e.into_inner()
                });
                let rows = app.poll_monitor();
                // A suite auto-advance that just finished a scene may have
                // armed a checkpoint during poll_monitor's auto-stop; take
                // the plan out so the blocking round-trip runs unlocked.
                let apply = app.pending_checkpoint_apply.take();
                // Mark the upcoming unlocked teleport as in-flight so a Confirm
                // landing during the round-trip is refused instead of starting a
                // benchmark the teleport would then corrupt mid-run.
                if apply.is_some() {
                    app.checkpoint_apply_in_flight = true;
                }
                (rows, apply)
            };
            samples.extend(rows);

            // Phase 2 (UNLOCKED): the blocking plugin round-trip — same
            // three-phase split as `request_start_benchmark`, so up to ~33 s
            // of plugin I/O no longer freezes telemetry and every command
            // (B-1). Phase 3 (locked): record the outcome for the confirm row.
            if let Some(apply) = pending_apply {
                let result = apply_checkpoint(&apply);
                let mut app = app.lock().unwrap_or_else(|e| {
                    warn_poisoned();
                    e.into_inner()
                });
                // Only record if this attempt's epoch is still current — a
                // Cancel (or a newer Start) during the unlocked round-trip
                // bumped `checkpoint_gen` past the epoch the apply carries.
                app.checkpoint_finish(apply.epoch, result);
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
                            }
                        }
                    }
                }

                match &app.active_run {
                    Some(run) => {
                        if run_identity != Some(run.started_at) {
                            run_identity = Some(run.started_at);
                            hitch_cursor = 0;
                        }
                        if hitch_cursor < run.hitches.len() {
                            hitches.extend_from_slice(&run.hitches[hitch_cursor..]);
                            hitch_cursor = run.hitches.len();
                        }
                    }
                    None => {
                        run_identity = None;
                        hitch_cursor = 0;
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
                    run: app.active_run.as_ref().map(|run| RunStatus {
                        scene_name: run.scene_name.clone(),
                        scene_starting_checkpoint: run.scene_starting_checkpoint.clone(),
                        scene_requires_mods: run.scene_requires_mods.clone(),
                        elapsed_s: run.elapsed().as_secs_f64(),
                        target_s: run.target_duration.as_secs_f64(),
                        progress: run.progress(),
                        sample_count: run.samples.len(),
                        hitch_count: run.hitches.len(),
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
                    pending: app.pending_macro.as_ref().map(|m| PendingSummary {
                        duration_s: m.duration_ms as f64 / 1000.0,
                        event_count: m.events.len(),
                        category: m.category.clone(),
                        requires_mods: m.requires_mods.clone(),
                        starting_checkpoint: m.starting_checkpoint.clone(),
                        scene_state: m.scene_state.clone(),
                    }),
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
                    suite: SuiteStatus {
                        active: app.suite_active,
                        remaining: app.suite_queue.len(),
                        total: SCENE_TEMPLATES.len(),
                        current_scene: app
                            .suite_active
                            .then(|| {
                                app.selected_scene
                                    .and_then(|i| app.scenes.get(i))
                                    .map(|(_, m)| m.name.clone())
                            })
                            .flatten(),
                    },
                };
                drop(app);

                // Broadcast to every window — the main window drives the
                // tabs; the HUD overlay reads the same payload.
                let _ = handle.emit("telemetry", &payload);
            }

            // Housekeeping that doesn't need to reach the wire every tick:
            // pick up hotkey-driven recording start/stop, drain a HUD-toggle
            // hotkey press, expire the message slot, and lock in the
            // onboarding dismissal once all three steps are done on their own.
            // `hud_toggle` carries the drain out past the lock so the event
            // can be emitted after it's released.
            let hud_toggle;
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

            std::thread::sleep(poll);
        }
    });
}
