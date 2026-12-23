//! The creator/relaunch half of `App`: the scene-layer relaunch lifecycle
//! (wait-for-close -> apply + relaunch -> wait-for-attach -> run ->
//! restore) and the one-shot startup crash recovery, split out of
//! `app.rs` so the god-struct's `impl App` is one file per concern.

use super::*;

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
                relaunch::RelaunchTransition::Relaunch {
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
                    // Not up yet (slow launch, or a failed one) — never treated
                    // as "the game exited": restore only arms after the first
                    // attach.
                    return None;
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
                let pending = self.pending_creator_run.take()?;
                relaunch::RelaunchTransition::CompleteStart { pending }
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
            }
            relaunch::RelaunchOutcome::CompleteStartReady {
                pending,
                effective_settings,
            } => {
                self.finish_complete_layer_start(pending, effective_settings);
            }
            relaunch::RelaunchOutcome::Restored { pending, warn } => {
                // Same "last write wins" message-slot behavior the old
                // monolithic `poll_creator_relaunch` had: a restore failure's
                // warn/error is overwritten by the unconditional "Run ended"
                // below — the slot is one-shot by design (see the module
                // docs), not a log; `notify` still durably logs non-Info
                // messages either way.
                if let Some((text, kind)) = warn {
                    self.notify(text, kind);
                }
                if pending.watcher_switched {
                    self.restore_watcher();
                }
                let detail = if pending.creator.is_some() {
                    if pending.runner.descriptor().launch.data_root {
                        "the temporary settings copy was removed."
                    } else {
                        "your settings.ini was restored."
                    }
                } else {
                    "the layer in effect was restored."
                };
                self.notify(format!("Run ended — {detail}"), MessageKind::Info);
            }
        }
    }

    /// The locked second half of [`relaunch::RelaunchOutcome::CompleteStartReady`]:
    /// replays the scene (spawning the playback thread — not slow I/O, so this
    /// stays locked, same as every other Start path) and, on success, builds
    /// the active run from the settings-in-effect [`relaunch::apply_relaunch_transition`]
    /// already captured unlocked. On a playback failure the pending record
    /// stays (restore armed) so the runner's settings and the watcher still
    /// come back when the game exits — mirrors the old `complete_layer_start`
    /// exactly, just fed a pre-computed `effective_settings` instead of
    /// capturing it here under the lock.
    fn finish_complete_layer_start(
        &mut self,
        pending: PendingCreatorRun,
        effective_settings: Result<EffectiveSettings, String>,
    ) {
        let PendingCreatorRun {
            scene,
            runner,
            root,
            creator,
            applied_ini,
            data_root,
            watcher_switched,
            cold_launch,
            ..
        } = pending;

        // Replay the scene now that the relaunched game is detected — the
        // benchmark measures the scripted drive, not idle gameplay. The window
        // is still loading (the process only just came up), so the handle is
        // usually None here; these layers take focus on launch and the pre-roll
        // gives the window a moment to settle before the first event.
        let pid = self.monitor.pid();
        let hwnd = pid.and_then(crate::window_util::find_window_for_pid);
        let target_duration = self.config.benchmark_duration();
        let loop_for = self
            .config
            .loop_scene_to_fill_duration
            .then_some(target_duration);
        if let Err(e) = self
            .input
            .play(scene.clone(), self.config.pre_roll(), loop_for, hwnd)
        {
            // Playback couldn't start, but the game is already running. Don't
            // measure a run that would never receive any input; keep the
            // pending record (restore armed) so the runner's settings and the
            // watcher still come back when the game exits.
            self.notify(
                format!("Could not start playback: {e:#}"),
                MessageKind::Error,
            );
            self.pending_creator_run = Some(PendingCreatorRun {
                scene,
                runner,
                root,
                creator,
                phase: CreatorRunPhase::Running,
                applied_ini,
                data_root,
                restore_armed: true,
                watcher_switched,
                cold_launch,
                // Done its job — settle already elapsed to reach this point,
                // and `Running` never re-checks it.
                cold_launch_settle_until: None,
            });
            return;
        }

        let effective_settings = match effective_settings {
            Ok(eff) => Some(eff),
            Err(e) => {
                self.notify(
                    format!("Could not capture the settings in effect for reproducibility: {e:#}"),
                    MessageKind::Warn,
                );
                None
            }
        };

        self.active_run = Some(ActiveRun {
            scene_name: scene.name.clone(),
            scene_starting_checkpoint: scene.starting_checkpoint.clone(),
            scene_requires_mods: scene.requires_mods.clone(),
            scene_macro_hash: scene.content_hash(),
            scene_fingerprint: scene.scene_fingerprint(),
            runner: Some(runner),
            effective_settings,
            ran_with_creator_settings: creator.is_some(),
            matrix_weather: self.pending_matrix_weather.take(),
            background_stats: None,
            collector_staging: self.create_collector_staging(),
            started_at: Instant::now(),
            target_duration,
            samples: Vec::new(),
            hitches: Vec::new(),
            cached_low_pcts: (0.0, 0.0),
            cached_low_pcts_at: 0,
            hitch_detector: metrics::HitchDetector::new(
                self.config.hitch_floor_ms,
                self.config.hitch_multiplier,
            ),
        });

        // Keep the pending record (Running phase, restore armed) so the exit
        // hook restores the runner's settings and the watcher when the game
        // exits.
        let ran_with_creator = creator.is_some();
        self.pending_creator_run = Some(PendingCreatorRun {
            scene,
            runner,
            root,
            creator,
            phase: CreatorRunPhase::Running,
            applied_ini,
            data_root,
            restore_armed: true,
            watcher_switched,
            cold_launch,
            cold_launch_settle_until: None,
        });
        self.notify(
            if ran_with_creator {
                "Benchmark started (creator's settings applied)."
            } else {
                "Benchmark started."
            },
            MessageKind::Info,
        );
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

    /// Escape hatch for a scene-layer relaunch that hasn't produced a run yet —
    /// the manual counterpart of [`App::cancel_suite`]'s relaunch handling.
    /// Without it, a relaunch that never attaches (a failed or abandoned
    /// launch) wedges the app: the settings stay swapped, the watcher stays
    /// switched, Start stays refused, and the only escape is a restart.
    /// WaitGameClose hasn't applied anything yet, so the record is simply
    /// dropped and nothing changes; WaitAttach keeps the record so the
    /// runner's settings and the watcher still come back when the game exits
    /// (or immediately, on the next poll, if it never attaches), with the run
    /// start suppressed. The game itself is never closed by ViceBench.
    pub fn cancel_relaunch(&mut self) {
        match self.pending_creator_run.as_ref().map(|p| p.phase) {
            Some(CreatorRunPhase::WaitGameClose) => {
                self.pending_creator_run = None;
                self.notify(
                    "Relaunch cancelled — the game is still running; nothing was changed.",
                    MessageKind::Info,
                );
            }
            Some(CreatorRunPhase::WaitAttach) => {
                if let Some(p) = self.pending_creator_run.as_mut() {
                    p.phase = CreatorRunPhase::Running;
                    p.restore_armed = true;
                }
                self.notify(
                    "Relaunch cancelled — the run won't start; your settings come back when the game exits.",
                    MessageKind::Info,
                );
            }
            _ => {
                self.notify("No relaunch in progress.", MessageKind::Warn);
            }
        }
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
        Some(
            LayerId::all()
                .into_iter()
                .filter_map(|runner| {
                    self.settings_ini_for(runner)
                        .map(|ini| relaunch::SwapRecoverySite { runner, ini })
                })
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
