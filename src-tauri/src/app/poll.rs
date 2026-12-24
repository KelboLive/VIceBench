//! The poll half of `App`: the telemetry tick's locked phases (monitor poll
//! extract/commit, hotkey drain) and the plugin overlay toggle, split
//! out of `app.rs` so the god-struct's `impl App` is one file per concern.

use super::*;

impl App {
    /// Toggles the plugin's in-game position readout flag and hands back the
    /// plugin folder so the caller can do the (blocking) round-trip OFF the
    /// state lock — holding the lock across it would freeze telemetry (H1).
    /// Best-effort: a failure there just means the checkbox and the game's
    /// actual state disagree until the next toggle, not a reason to block
    /// anything else.
    pub fn set_plugin_overlay(&mut self, on: bool) -> Option<PathBuf> {
        self.plugin_overlay_on = on;
        self.config.vicehook_plugin_dir.clone()
    }

    /// Locked half of [`Self::poll_monitor`]: polls the monitor, surfaces the
    /// PresentMon/VRAM one-shot warnings, and extracts whatever relaunch-
    /// lifecycle I/O is due this tick ([`Self::take_swap_recovery_sites`] /
    /// [`Self::take_relaunch_transition`]) WITHOUT performing it — that's real
    /// file I/O or a process spawn, so the caller does it UNLOCKED (see
    /// [`relaunch::apply_swap_recovery`] / [`relaunch::apply_relaunch_transition`])
    /// and commits the result via [`Self::poll_monitor_commit`]. Split out so
    /// the telemetry thread (see `crate::telemetry`) can release the global
    /// lock across that unlocked window; [`Self::poll_monitor`] itself just
    /// calls this, then the unlocked step, then the commit, back to back, for
    /// direct `App`-level callers (tests — there's no `Mutex` in sight there,
    /// so there's no lock to hold open in the first place).
    pub fn poll_monitor_extract(&mut self) -> PollExtract {
        let rows = self.monitor.poll();
        self.follow_settings_file(false);
        // A PresentMon child that died mid-run is handled by the monitor
        // itself (one supervised restart, then a fallback to window-caption
        // timing — see `Monitor::handle_presentmon_death`) so the run doesn't
        // silently end with no frame data. Surface whichever happened once,
        // so a telemetry-source change mid-run is never a mystery later.
        match self.monitor.take_presentmon_recovery() {
            Some(metrics::PresentMonRecovery::Restarted) => {
                self.notify(
                    "PresentMon exited unexpectedly — it was restarted automatically and \
                     high-resolution frame timing has resumed (a few samples were lost in the gap).",
                    MessageKind::Warn,
                );
            }
            Some(metrics::PresentMonRecovery::FellBackToCaption) => {
                self.notify(
                    "PresentMon exited unexpectedly and couldn't be restarted — frame timing has \
                     fallen back to window-caption polling for the rest of this run.",
                    MessageKind::Warn,
                );
            }
            Some(metrics::PresentMonRecovery::Silent) => {
                self.notify(
                    "PresentMon is running but isn't reporting any frames, so the frame rate comes \
                     from the game's window title instead. It's less detailed. Running VIceBench as \
                     administrator usually fixes this.",
                    MessageKind::Warn,
                );
            }
            None => {}
        }
        // A VRAM monitor that failed to open makes every sample carry a
        // silent 0.0 — surface it once, while it's still actionable (pick a
        // working adapter in App settings), instead of the dashboard showing
        // a plausible-looking 0 and runs persisting misleading VRAM stats.
        if self.monitor.take_vram_unavailable() {
            self.notify(
                "VRAM monitoring is unavailable — VRAM figures will read 0 until a working \
                 adapter is picked in App settings.",
                MessageKind::Warn,
            );
        }
        // The caption source's window handle went stale (the game recreated
        // its window) — the frame-timing gap must be surfaced once instead of
        // the run silently ending with no caption data (M4). Re-sync is retried
        // each tick until the new window is found.
        if self.monitor.take_caption_window_recovered() {
            self.notify(
                "The game's window was recreated — caption frame timing paused for a moment \
                 and will re-sync automatically.",
                MessageKind::Warn,
            );
        }
        let swap_sites = self.take_swap_recovery_sites();
        let transition = self.take_relaunch_transition();
        PollExtract {
            rows,
            swap_sites,
            transition,
        }
    }

    /// Locked half 2 of [`Self::poll_monitor`]: applies the (unlocked) swap-
    /// recovery and relaunch-transition results — in that order, matching the
    /// original monolithic `poll_monitor`'s call order exactly, since a
    /// relaunch transition can start a run this same tick's rows must still
    /// reach — then ingests the rows into whatever `active_run` is current
    /// and auto-stops it when the target duration is reached.
    pub fn poll_monitor_commit(
        &mut self,
        rows: Vec<Snapshot>,
        swap_results: Option<Vec<relaunch::SwapRecoveryResult>>,
        relaunch_outcome: Option<relaunch::RelaunchOutcome>,
    ) -> Option<PendingRunSave> {
        if let Some(results) = swap_results {
            self.commit_swap_recovery(results);
        }
        if let Some(outcome) = relaunch_outcome {
            self.commit_relaunch_outcome(outcome);
        }
        self.advance_suite_if_due();
        let attached = self.monitor.is_attached();
        if !attached {
            self.settings_saved_in_game = false; // it reads them next time
        }
        let performing = self.input.is_playing();
        let run = self.active_run.as_mut()?;
        run.ingest(rows);
        // Before the time that's up: a scene that broke off, or a game that
        // crashed, on the last tick is still not a finished run.
        if self.input.playback_failed() {
            let why = self.input.playback_error().unwrap_or_default();
            self.stop_benchmark(false);
            self.notify(format!("The run was stopped. {why}"), MessageKind::Error);
            return None;
        }
        if run.game_gone(attached) {
            let name = run.scene_name.clone();
            self.stop_benchmark(false);
            self.notify(
                format!("The game closed during \"{name}\", so that run wasn't saved."),
                MessageKind::Error,
            );
            return None;
        }
        let run = self.active_run.as_ref()?;
        if run.is_finished() || (run.ends_with_scene && !performing) {
            return self.stop_benchmark(true);
        }
        None
    }

    /// Polls the monitor once and feeds whatever it produced into the
    /// active run (auto-stopping it when the target duration is reached).
    /// Returns the rows this poll produced, so the telemetry thread can
    /// stream them to the frontend even while no run is active, plus — when
    /// the auto-stop finished a run — the [`PendingRunSave`] the caller
    /// completes OFF the lock and publishes via [`App::publish_run_save`].
    ///
    /// A fully-synchronous convenience wrapper around
    /// [`Self::poll_monitor_extract`] / the relaunch module's unlocked apply
    /// functions / [`Self::poll_monitor_commit`] — see
    /// [`Self::poll_creator_relaunch`]'s doc comment for why that's safe to do
    /// here (direct `App`-level callers) but not in the telemetry thread.
    /// Test-only: production telemetry calls the split extract/commit steps
    /// with the lock released across the middle one.
    pub fn poll_monitor(&mut self) -> (Vec<Snapshot>, Option<PendingRunSave>) {
        let PollExtract {
            rows,
            swap_sites,
            transition,
        } = self.poll_monitor_extract();
        let swap_results = swap_sites.map(relaunch::apply_swap_recovery);
        let relaunch_outcome = transition.map(relaunch::apply_relaunch_transition);
        let pending = self.poll_monitor_commit(rows.clone(), swap_results, relaunch_outcome);
        (rows, pending)
    }

    /// Picks up a recording the global hotkey (rather than the Scenes
    /// tab's own button) just started or stopped, since that can happen
    /// at any moment while the window isn't even focused.
    pub fn poll_hotkey(&mut self) {
        if self.input.take_hotkey_started() {
            self.notify("Recording started (hotkey).", MessageKind::Info);
        }
        if self.input.take_hotkey_blocked() {
            self.notify(
                "Finish or discard the pending scene before starting a new recording (hotkey).",
                MessageKind::Warn,
            );
        }
        if self.input.take_hotkey_blocked_playback() {
            self.notify(
                "A benchmark or replay is running — let it finish before recording (hotkey).",
                MessageKind::Warn,
            );
        }
        if let Some(macro_) = self.input.take_hotkey_stop() {
            if macro_.events.is_empty() {
                self.notify(
                    "Recording stopped (hotkey) — no input was captured.",
                    MessageKind::Warn,
                );
            } else {
                // Compile the raw recording into a replayable route (same
                // options as the button path — see `stop_recording_inner`).
                let opts = input_macro::CompileOptions {
                    max_gap_ms: (self.config.mid_recording_idle_trim_s.max(0.0) * 1000.0) as u64,
                    speed_scale: 1.0,
                };
                let mut macro_ = input_macro::compile(&macro_, &opts);
                // Auto-stamp the starting position from the position sampler's
                // first waypoint — same as the button path (see `stop_recording_inner`),
                // a no-op when no plugin dir is set.
                macro_.stamp_starting_position();
                self.pending_macro = Some(macro_);
                self.apply_selected_template();
                self.notify(
                    "Recording stopped (hotkey) — name and save it on the Scenes tab.",
                    MessageKind::Info,
                );
            }
        }
        // The drain above (or an empty stop) is the point where the block
        // stops being a hotkey-stop guard and becomes the pending-scene guard.
        self.input.set_recording_blocked(
            self.pending_macro.is_some() || self.input.has_pending_hotkey_stop(),
        );
    }
}
