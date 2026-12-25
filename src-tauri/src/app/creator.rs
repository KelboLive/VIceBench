//! The creator/relaunch half of `App`: the scene-layer relaunch lifecycle
//! (wait-for-close -> apply + relaunch -> wait-for-attach -> run ->
//! restore) and the one-shot startup crash recovery, split out of
//! `app.rs` so the god-struct's `impl App` is one file per concern.

use super::*;

/// How long a launched game gets to come up. Launchers can have an update to
/// do first.
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(5 * 60);

impl App {
    // ── Scene-layer relaunch ──────────────────────────────────────────────
    //
    // A scene dictates the layer it was recorded on (see
    // [`crate::input_macro::Macro::layer`]). When that layer isn't the one in
    // effect — or the scene carries the creator's captured settings picture —
    // the run is 1:1: ViceBench launches that layer itself (applying the
    // picture when present), watches its own process, then restores the
    // runner's own settings and the watcher the moment the game exits — never
    // keeping the creator's values or leaving the watcher pointed elsewhere.
    // The lifecycle is driven from [`App::poll_monitor`] (the telemetry loop's
    // 20 Hz tick): wait for the game to close, apply + relaunch, wait for
    // attach, start the run, and restore on exit. See [`PendingCreatorRun`] /
    // [`CreatorRunPhase`].

    /// Locked, cheap: decides whether a relaunch-lifecycle phase transition is
    /// due this tick, and if so takes `pending_creator_run` (and whatever else
    /// the unlocked step needs) out of `self` so the caller can do the slow
    /// I/O — [`relaunch::apply_relaunch_transition`]'s data-root copy / settings
    /// swap / process spawn, `capture_effective`'s settings-in-effect read, or
    /// the restore-on-exit's remove/rename — with the global lock RELEASED.
    /// `None` when nothing is due this tick (still attached in
    /// `WaitGameClose`, not yet attached in `WaitAttach`, no restore armed yet
    /// in `Running`, or no relaunch pending at all) — `pending_creator_run` is
    /// left untouched then. Sets `relaunch_transition_in_flight` so
    /// `start_benchmark`'s re-entry guard still refuses a second run while the
    /// record is briefly absent for the unlocked step; the matching
    /// [`Self::commit_relaunch_outcome`] clears it and puts a result back.
    pub fn take_relaunch_transition(&mut self) -> Option<relaunch::RelaunchTransition> {
        let phase = self.pending_creator_run.as_ref()?.phase;
        let attached = self.monitor.is_attached();
        let transition = match phase {
            CreatorRunPhase::WaitGameClose => {
                if attached {
                    return None; // still running; wait for the user to close it
                }
                let pending = self.pending_creator_run.take()?;
                let PendingCreatorRun {
                    scene,
                    runner,
                    root,
                    creator,
                    cold_launch,
                    ..
                } = pending;
                // Whether the watcher must be pointed at the scene's layer is
                // decided HERE, not at Start: the pick may have changed while
                // the game was closing, and the watcher follows the pick.
                let watcher_switch = self.config.active_runner() != Some(runner);
                let start_args = self.config.start_args(runner);
                relaunch::RelaunchTransition::Relaunch {
                    start_args,
                    scene,
                    runner,
                    root,
                    creator,
                    watcher_switch,
                    settings_ini_override: self.config.settings_ini_override.clone(),
                    cold_launch,
                }
            }
            CreatorRunPhase::WaitAttach => {
                if !attached {
                    let pending = self.pending_creator_run.as_ref()?;
                    // Up once and gone again, or never coming up at all.
                    // Until then it's a slow launch, not an exit.
                    let gave_up = pending
                        .launched_at
                        .is_some_and(|at| at.elapsed() > LAUNCH_TIMEOUT);
                    if !pending.restore_armed && !gave_up {
                        return None;
                    }
                    return self.game_went_away();
                }
                // It's up: from here on, it closing is an exit.
                if let Some(pending) = self.pending_creator_run.as_mut() {
                    pending.restore_armed = true;
                }
                // A cold boot (nothing was attached when this relaunch was
                // armed) gets a longer settle window before the run actually
                // starts — a relaunch into an already-warm engine doesn't need
                // it. Armed on the first tick attach is seen, so the window is
                // measured from attach, not from Start.
                if let Some(pending) = self.pending_creator_run.as_mut()
                    && pending.cold_launch
                {
                    let settle = self.config.cold_launch_settle();
                    let until = *pending
                        .cold_launch_settle_until
                        .get_or_insert_with(|| Instant::now() + settle);
                    if Instant::now() < until {
                        return None;
                    }
                }
                let pending = self.pending_creator_run.as_mut()?;
                let weather = self.pending_matrix_weather.clone();
                if !pending.setup_done && (pending.scene.needs_setup() || weather.is_some()) {
                    pending.phase = CreatorRunPhase::SettingUp;
                    let scene = pending.scene.clone();
                    let mut apply = self.prepare_setup(Some(&scene), weather.as_deref());
                    if let Some(apply) = &mut apply {
                        apply.wait_for_game = true;
                    }
                    self.stash_setup(apply);
                    return None;
                }
                let pending = self.pending_creator_run.take()?;
                relaunch::RelaunchTransition::CompleteStart { pending }
            }
            CreatorRunPhase::SettingUp => {
                if attached {
                    return None; // waiting for the gate
                }
                self.drop_setup();
                return self.game_went_away();
            }
            CreatorRunPhase::Running => {
                if attached
                    || !self
                        .pending_creator_run
                        .as_ref()
                        .is_some_and(|p| p.restore_armed)
                {
                    return None;
                }
                // The game exited: restore the runner's settings and the watcher.
                let pending = self.pending_creator_run.take()?;
                relaunch::RelaunchTransition::Restore { pending }
            }
        };
        self.relaunch_transition_in_flight = true;
        Some(transition)
    }

    /// The game closed before the run it was launched for could start. Puts
    /// back what was changed, if anything was.
    fn game_went_away(&mut self) -> Option<relaunch::RelaunchTransition> {
        let pending = self.pending_creator_run.take()?;
        if pending.has_to_restore() {
            self.relaunch_transition_in_flight = true;
            return Some(relaunch::RelaunchTransition::Restore { pending });
        }
        self.explain_unstarted(&pending, "");
        self.advance_suite_if_active();
        None
    }

    fn explain_unstarted(&mut self, pending: &PendingCreatorRun, detail: &str) {
        let what = if pending.restore_armed {
            format!(
                "The game closed before \"{}\" could run.",
                pending.scene.name
            )
        } else {
            format!(
                "{} didn't come up in {} minutes, so \"{}\" didn't run.",
                pending.runner.display_name(),
                LAUNCH_TIMEOUT.as_secs() / 60,
                pending.scene.name
            )
        };
        self.notify(format!("{what}{detail}"), MessageKind::Error);
    }

    /// Calls off a run that hasn't started: nothing more happens to the game,
    /// and whatever was changed for it is put back when it closes.
    pub(crate) fn abandon_relaunch(&mut self) {
        let Some(pending) = self.pending_creator_run.as_mut() else {
            return;
        };
        match pending.phase {
            CreatorRunPhase::Running => {}
            // Nothing was changed yet, or there's nothing to put back.
            CreatorRunPhase::WaitGameClose => self.pending_creator_run = None,
            _ if !pending.has_to_restore() => self.pending_creator_run = None,
            _ => {
                pending.phase = CreatorRunPhase::Running;
                pending.restore_armed = true;
                pending.explained = true;
            }
        }
    }

    /// Locked: applies the outcome [`relaunch::apply_relaunch_transition`]
    /// (run UNLOCKED, in between) handed back — sets the new pending
    /// record/phase, updates the watcher, starts the run when the relaunched
    /// game just attached, and notifies. Clears
    /// `relaunch_transition_in_flight`. Mirrors [`Self::checkpoint_finish`]'s
    /// role for the checkpoint round-trip.
    pub fn commit_relaunch_outcome(&mut self, outcome: relaunch::RelaunchOutcome) {
        self.relaunch_transition_in_flight = false;
        match outcome {
            relaunch::RelaunchOutcome::Relaunched {
                pending,
                watcher_switch,
            } => {
                // Point the watcher at the scene layer's exe + caption marker
                // for the run (only when it differs from the active pick), so
                // attach/detach and frame timing track the layer actually
                // being benchmarked.
                if watcher_switch {
                    self.monitor
                        .set_exe_name(pending.runner.default_target_exe());
                    self.monitor
                        .set_caption_marker(pending.runner.caption_marker());
                }
                let scene_name = pending.scene.name.clone();
                let runner = pending.runner;
                let cold_launch = pending.cold_launch;
                self.pending_creator_run = Some(pending);
                self.notify(
                    if cold_launch {
                        format!(
                            "Launching {} for \"{}\" — the run starts as soon as the game is detected.",
                            runner.display_name(),
                            scene_name
                        )
                    } else {
                        format!(
                            "Relaunching {} for \"{}\" — the run starts as soon as the game is detected.",
                            runner.display_name(),
                            scene_name
                        )
                    },
                    MessageKind::Info,
                );
            }
            relaunch::RelaunchOutcome::RelaunchFailed {
                message,
                watcher_switch,
            } => {
                // Whatever was applied before the failure was already undone
                // unlocked (see `relaunch::apply_relaunch_transition`); only
                // the watcher — an `App`-owned field — is this caller's job,
                // and only if it was actually switched before the failure.
                if watcher_switch {
                    self.restore_watcher();
                }
                self.notify(message, MessageKind::Error);
                self.fail_suite_if_start_failed();
            }
            relaunch::RelaunchOutcome::CompleteStartReady {
                pending,
                effective_settings,
            } => {
                self.finish_complete_layer_start(pending, effective_settings);
            }
            relaunch::RelaunchOutcome::Restored { pending, warn } => {
                if pending.watcher_switched {
                    self.restore_watcher();
                }
                let detail = if warn.is_some() {
                    ""
                } else if pending.creator.is_none() {
                    " VIceBench is watching your own layer again."
                } else if pending.data_root.is_some() {
                    " The temporary copy of your settings is gone."
                } else {
                    " Your own settings are back."
                };
                match warn {
                    // There's one place for messages, and this one matters
                    // more than how the run ended.
                    Some((text, kind)) => self.notify(text, kind),
                    None if pending.explained => {
                        self.notify(format!("The game closed.{detail}"), MessageKind::Info)
                    }
                    None => self.explain_unstarted(&pending, detail),
                }
                // A suite waiting for this session to end, or whose game went
                // away before its scene could start, carries on. One that's
                // still measuring notices the game is gone by itself.
                if self.active_run.is_none() {
                    self.advance_suite_if_active();
                }
            }
        }
    }

    /// The locked second half of [`relaunch::RelaunchOutcome::CompleteStartReady`]:
    /// starts the run in the game that just came up. The record stays while
    /// there's something to put back when the game closes, whether the run
    /// started or not.
    fn finish_complete_layer_start(
        &mut self,
        mut pending: PendingCreatorRun,
        effective_settings: Result<EffectiveSettings, String>,
    ) {
        let started = self.begin_run(
            pending.scene.clone(),
            Some(pending.runner),
            Some(effective_settings),
            pending.creator.is_some() && self.sweep_pass.is_none(),
        );
        if pending.has_to_restore() {
            pending.phase = CreatorRunPhase::Running;
            pending.restore_armed = true;
            pending.explained = true;
            self.pending_creator_run = Some(pending);
        }
        if !started {
            self.fail_suite_if_start_failed();
        }
    }

    /// Convenience, fully-synchronous wrapper around
    /// [`Self::take_relaunch_transition`] / [`relaunch::apply_relaunch_transition`]
    /// / [`Self::commit_relaunch_outcome`] — exactly equivalent to calling the
    /// three in order with nothing else touching `self` in between, which is
    /// what direct `App`-level tests (no `Mutex` in sight, so there's no lock
    /// to hold) do implicitly by calling this. The telemetry thread (the only
    /// place a real `Mutex<App>` is involved) does NOT call this — it calls
    /// the three steps itself with the lock released across the middle one,
    /// which is the actual fix (see `crate::telemetry`). Test-only: the only
    /// callers are direct `App`-level tests.
    #[cfg(test)]
    pub fn poll_creator_relaunch(&mut self) {
        if let Some(transition) = self.take_relaunch_transition() {
            let outcome = relaunch::apply_relaunch_transition(transition);
            self.commit_relaunch_outcome(outcome);
        }
    }

    /// Calls off a run whose game is still being launched or set up, and the
    /// suite it's part of. Without this, a launch that never comes up would
    /// leave the settings swapped and Start refused. The game itself is left
    /// alone.
    pub fn cancel_relaunch(&mut self) {
        let Some(pending) = self
            .pending_creator_run
            .as_ref()
            .filter(|p| p.phase != CreatorRunPhase::Running)
        else {
            self.notify("No relaunch in progress.", MessageKind::Warn);
            return;
        };
        let restores = pending.phase != CreatorRunPhase::WaitGameClose && pending.has_to_restore();
        self.drop_setup();
        if self.suite_active {
            self.cancel_suite();
        } else {
            self.abandon_relaunch();
        }
        self.notify(
            if restores {
                "Relaunch cancelled. Your settings come back when the game exits."
            } else {
                "Relaunch cancelled. Nothing was changed."
            },
            MessageKind::Info,
        );
    }

    /// Locked, cheap: decides whether the one-shot startup crash recovery
    /// (a previous run died between a settings swap and its restore, leaving a
    /// marker in flight) is due, and if so claims it (`startup_swap_recovered`,
    /// so it can never fire twice) and returns the per-layer settings.ini paths
    /// to check — the actual read/write ([`crate::settings_apply::recover_pending_swap`])
    /// is real file I/O, so the caller does it UNLOCKED via
    /// [`relaunch::apply_swap_recovery`] and commits the result via
    /// [`Self::commit_swap_recovery`]. Deferred while the game process is still
    /// live — restoring then would let the game overwrite the backup when it
    /// exits — and skipped while a creator-settings relaunch has its own swap
    /// in flight: that marker belongs to the live run, not to a crash.
    pub fn take_swap_recovery_sites(&mut self) -> Option<Vec<relaunch::SwapRecoverySite>> {
        if self.startup_swap_recovered
            || self.monitor.is_attached()
            || self
                .pending_creator_run
                .as_ref()
                .is_some_and(|p| p.applied_ini.is_some())
        {
            return None;
        }
        self.startup_swap_recovered = true;
        // The one set by hand is where a swap goes when there is one.
        let by_hand = self.config.settings_ini_override.clone().map(|ini| {
            let runner = self.config.active_runner().unwrap_or(LayerId::VODKA);
            relaunch::SwapRecoverySite { runner, ini }
        });
        Some(
            LayerId::all()
                .into_iter()
                .filter_map(|runner| {
                    self.settings_ini_for(runner)
                        .map(|ini| relaunch::SwapRecoverySite { runner, ini })
                })
                .chain(by_hand)
                .collect(),
        )
    }

    /// Locked: notifies the outcome of [`relaunch::apply_swap_recovery`] (run
    /// UNLOCKED) for each site [`Self::take_swap_recovery_sites`] handed out.
    pub fn commit_swap_recovery(&mut self, results: Vec<relaunch::SwapRecoveryResult>) {
        for result in results {
            match result.outcome {
                Ok(true) => self.notify(
                    format!(
                        "Restored {}'s settings.ini — a previous run didn't finish restoring it.",
                        result.runner.display_name()
                    ),
                    MessageKind::Warn,
                ),
                Ok(false) => {}
                Err(e) => self.notify(
                    format!(
                        "Couldn't restore {}'s settings.ini after an interrupted run: {e}",
                        result.runner.display_name()
                    ),
                    MessageKind::Error,
                ),
            }
        }
    }

    /// Points the process watcher back at the layer in effect (after a
    /// scene-layer run swapped it to the scene's layer). The watched exe name
    /// is the config's (synced to the layer in effect); the caption marker
    /// follows the active runner, mirroring [`App::new`].
    fn restore_watcher(&mut self) {
        let marker = self
            .config
            .active_runner()
            .map(|r| r.caption_marker())
            .unwrap_or(LayerId::VODKA.caption_marker());
        self.monitor.set_exe_name(self.config.target_exe.clone());
        self.monitor.set_caption_marker(marker);
    }

    /// The resolved `settings.ini` for `runner`, if its install root is set and
    /// the path resolves. Owned result so no borrow of `self` spans a notify.
    fn settings_ini_for(&self, runner: LayerId) -> Option<PathBuf> {
        let root = self.config.root_for(runner)?;
        runner.resolve_settings_ini(root)
    }
}
