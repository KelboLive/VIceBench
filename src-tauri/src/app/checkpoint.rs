use super::*;

use std::time::Instant;

use crate::checkpoint::{CheckpointApply, resolve_checkpoint_vehicle, resolve_checkpoint_weapon};

impl App {
    /// Arms the settle window for the auto-confirm path (the global
    /// "auto-confirm checkpoint" toggle in App Settings): the gate stays armed
    /// and the telemetry thread expires the window into a start. A no-op when
    /// the toggle is off — the manual gate waits for a click.
    fn arm_auto_confirm_settle(&mut self) {
        if self.config.auto_confirm_checkpoint {
            self.checkpoint_settle_until = Some(Instant::now() + self.config.checkpoint_settle());
        }
    }

    /// Arms the "in position?" gate and returns whatever plugin I/O the start
    /// needs, or `None` when there's nothing to attempt (no captured scene
    /// state, or no plugin folder/vehicle to act on). With auto-confirm on,
    /// both nothing-to-attempt paths arm the settle window instead of waiting
    /// on a click. Runs under the lock; the caller does the blocking round-trip
    /// via [`crate::checkpoint::apply_checkpoint`] and then
    /// [`Self::checkpoint_finish`], so the lock is free while the game is set up.
    pub fn checkpoint_prepare(&mut self) -> Option<CheckpointApply> {
        self.checkpoint_prepare_with_weather(None)
    }

    /// [`Self::checkpoint_prepare`] with an optional run-matrix weather
    /// override: when `weather` is `Some`, the cloned scene state's weather is
    /// patched to it (frozen, so it can't drift mid-run) before the apply — the
    /// matrix's only difference from a plain checkpoint. Everything downstream
    /// (vehicle/weapon resolution, the off-lock apply, the settle window) is
    /// identical, so a matrix pass reuses the whole checkpoint path and just
    /// swaps the weather. The suite's advance path calls this for matrix
    /// entries; every other start path calls [`Self::checkpoint_prepare`].
    pub fn checkpoint_prepare_with_weather(
        &mut self,
        weather: Option<&str>,
    ) -> Option<CheckpointApply> {
        let scene = self
            .selected_scene
            .and_then(|i| self.scenes.get(i))
            .map(|(_, m)| m.clone());
        self.prepare_setup(scene.as_ref(), weather)
    }

    /// Keeps the heights measured for a flight, in the scene and on disk, so
    /// every later run flies the same path without measuring again.
    pub(crate) fn keep_heights(&mut self, name: &str, stops: &[crate::input_macro::CamWaypoint]) {
        let update = |scene: &mut crate::input_macro::Macro| {
            scene.cam_waypoints = stops.to_vec();
            scene.content_hash_cache = Default::default();
            scene.fingerprint_cache = Default::default();
        };
        if let Some(pending) = &mut self.pending_creator_run
            && pending.scene.name == name
        {
            update(&mut pending.scene);
        }
        let dir = self.config.scenes_dir_abs();
        let Some((_, scene)) = self.scenes.iter_mut().find(|(_, m)| m.name == name) else {
            return;
        };
        update(scene);
        if let Err(e) = scene.save(&dir) {
            self.notify(
                format!(
                    "The heights for \"{name}\" couldn't be saved, so they'll be measured again next time: {e:#}"
                ),
                MessageKind::Warn,
            );
        }
    }

    /// Hands a prepared setup to the telemetry thread, which carries it out off
    /// the lock. It counts as in flight from now on, so a Confirm before the
    /// thread gets to it can't start a run the teleport would land in.
    pub(super) fn stash_setup(&mut self, apply: Option<CheckpointApply>) {
        if let Some(apply) = &apply {
            self.mark_checkpoint_apply_in_flight(apply.epoch);
        }
        self.pending_checkpoint_apply = apply;
    }

    /// Calls off a setup, wherever it has got to. One that's being carried out
    /// right now finishes, and its result is dropped.
    pub(crate) fn drop_setup(&mut self) {
        self.checkpoint_gen += 1;
        if self.pending_checkpoint_apply.take().is_some() {
            self.checkpoint_apply_in_flight = false;
            self.checkpoint_apply_epoch = None;
        }
        self.checkpoint_settle_until = None;
        self.checkpoint_confirm_pending = false;
    }

    /// Arms the gate for `scene`'s captured start.
    pub(super) fn prepare_setup(
        &mut self,
        scene: Option<&crate::input_macro::Macro>,
        weather: Option<&str>,
    ) -> Option<CheckpointApply> {
        self.checkpoint_confirm_pending = true;
        self.scene_state_auto_apply_result = None;
        // A fresh attempt supersedes any settle window a previous one armed.
        self.checkpoint_settle_until = None;
        // Start a fresh checkpoint epoch and carry it inside the apply, so a
        // cancel landing during the unlocked plugin round-trip can invalidate
        // it (see `checkpoint_finish`). Bumping here (not just on cancel) also
        // makes a double-Start keep only the latest attempt's outcome: the
        // superseded attempt carries the OLD epoch, which no longer matches.
        self.checkpoint_gen += 1;
        let survey = scene
            .filter(|m| m.needs_heights())
            .map(|m| (m.name.clone(), m.cam_waypoints.clone()));
        let mut state = match scene.and_then(|m| m.scene_state.clone()) {
            Some(state) => state,
            // No captured state at all — nothing to attempt.
            None => {
                self.arm_auto_confirm_settle();
                return None;
            }
        };
        // A run-matrix weather override: patch the cloned state's weather
        // (frozen so the game's own cycle can't drift it mid-run) before the
        // apply. Pure in-memory — the saved scene on disk is untouched, so the
        // override only affects this one pass.
        if let Some(weather) = weather {
            state.weather = weather.to_string();
            state.weather_frozen = true;
        }
        let vicehook_dir = self.config.vicehook_plugin_dir.clone();
        let addon_dir = self.config.kerosene_addon_dir.clone();

        // Resolve the scene's vehicle and pair it with the addon folder (see
        // `resolve_checkpoint_vehicle`); the result feeds the apply below.
        let (vehicle, vehicle_unavailable) = resolve_checkpoint_vehicle(&state, addon_dir);

        // Resolve the scene's weapon to its verified hash (see
        // `resolve_checkpoint_weapon`). A captured hash wins over an authored
        // name; a name-only scene gets the catalog's hash written into the
        // cloned state's `weapon_hash` so the bare-plugin scene-state step gives
        // it unchanged. An unresolvable name (or a unique variant) records a
        // reason instead, so `apply_checkpoint` reports it rather than silently
        // equipping nothing.
        let (weapon_hash, weapon_unavailable) = resolve_checkpoint_weapon(&state);
        state.weapon_hash = weapon_hash;

        // Nothing to attempt at all: no plugin folder, no vehicle, no weapon,
        // and no vehicle/weapon problem to report. (A scene that declares an
        // unspawnable vehicle or an unarmable weapon still returns `Some` so
        // `apply_checkpoint` surfaces the explicit warning rather than silently
        // skipping it.) With auto-confirm on, the settle window runs and the
        // telemetry thread starts the run on its own — the same convergence the
        // failed-apply path in `checkpoint_finish` uses.
        if vicehook_dir.is_none()
            && vehicle.is_none()
            && vehicle_unavailable.is_none()
            && weapon_unavailable.is_none()
        {
            self.scene_state_auto_apply_result = Some(Err(crate::plugin_install::needs_plugin(
                "putting the scene in place",
                crate::plugin_install::VICEBENCH_PLUGIN,
            )));
            self.arm_auto_confirm_settle();
            return None;
        }
        Some(CheckpointApply {
            epoch: self.checkpoint_gen,
            vicehook_dir,
            scene_state: state,
            vehicle,
            vehicle_unavailable,
            weapon_unavailable,
            wait_for_game: false,
            survey,
        })
    }

    /// The honest half of the location-promotion rule: true exactly when the
    /// MOST RECENT checkpoint apply's outcome was a verified landing (see
    /// [`crate::checkpoint::apply_checkpoint`]'s `verify_scene_landed`).
    /// Checked alongside "did this confirm go through the manual gate" (the
    /// other half, true by construction at every call site that isn't the
    /// auto-confirm settle path) by [`Self::promote_selected_scene_location`].
    fn last_checkpoint_landed(&self) -> bool {
        matches!(self.scene_state_auto_apply_result, Some(Ok(())))
    }

    /// The manual-confirm half of the promotion rule (see
    /// `crate::location_confirmations`'s module docs for the full two-condition
    /// rule): promotes the selected scene's catalog location to Confirmed when
    /// BOTH (1) its most recent checkpoint apply landed-verified (checked here)
    /// and (2) this call is reached from the manual "in position?" gate, not
    /// the auto-confirm settle path (true for every caller of this method —
    /// [`Self::settle_complete_start`], the auto-confirm path, never calls it).
    /// A no-op when the scene has no captured state, no `location_catalog_id`,
    /// or the apply didn't land; a persistence failure is swallowed into a
    /// toast rather than failing the start it rides along with — a benchmark
    /// that already started successfully shouldn't be reported as failed over
    /// a promotion-store write.
    pub(crate) fn promote_selected_scene_location(&mut self) {
        if !self.last_checkpoint_landed() {
            return;
        }
        let Some(source_id) = self
            .selected_scene
            .and_then(|i| self.scenes.get(i))
            .and_then(|(_, m)| m.scene_state.as_ref())
            .and_then(|s| s.location_catalog_id.clone())
        else {
            return;
        };
        if self.location_confirmations.is_confirmed(&source_id) {
            return;
        }
        let confirmed_at = chrono::Local::now().to_rfc3339();
        if let Err(e) = self
            .location_confirmations
            .confirm(&source_id, confirmed_at)
        {
            self.notify(
                format!("Landed, but couldn't save the location's Confirmed status: {e}"),
                MessageKind::Warn,
            );
        }
    }

    /// Marks the unlocked round-trip for `epoch` as in flight. The epoch is
    /// remembered so a superseded older attempt finishing later cannot clear
    /// the newer attempt's in-flight marker (which would let Confirm start a
    /// benchmark while the newer teleport is still landing).
    pub fn mark_checkpoint_apply_in_flight(&mut self, epoch: u64) {
        self.checkpoint_apply_in_flight = true;
        self.checkpoint_apply_epoch = Some(epoch);
    }

    /// Records the outcome of the checkpoint plugin I/O. Only reached when
    /// [`Self::checkpoint_prepare`] returned `Some`, i.e. something was
    /// attempted. `epoch` is the one [`CheckpointApply`] carried through the
    /// unlocked round-trip: a Cancel (or a newer Start) landing in between has
    /// bumped [`Self::checkpoint_gen`] past it, so the result is stale — the
    /// user backed out or superseded this attempt, and nothing is recorded.
    pub fn checkpoint_finish(&mut self, epoch: u64, result: Result<(), String>) {
        // The unlocked round-trip is over either way, so clear the in-flight
        // marker first when this finish owns it — but only then: a stale
        // superseded attempt landing while a newer attempt still controls the
        // marker must not clear it and let Confirm slip in mid-teleport.
        // (`checkpoint_apply_epoch == None` is the direct-test/legacy path
        // where any finish clears the flag.)
        if self.checkpoint_apply_in_flight && self.checkpoint_apply_epoch.is_none_or(|e| e == epoch)
        {
            self.checkpoint_apply_in_flight = false;
            self.checkpoint_apply_epoch = None;
        }
        if epoch != self.checkpoint_gen {
            return;
        }
        // A verified landing auto-confirms: instead of leaving the manual
        // "in position?" gate armed for a click, arm a settle window. The world
        // streams in around the teleport during it and those samples are never
        // scored (no `active_run` exists yet), so post-teleport asset loading
        // can't skew the results; the telemetry thread then starts the measured
        // run on its own once the window expires. A failed apply normally leaves
        // the manual gate so the person can set the scene up by hand — unless
        // auto-confirm is on, in which case the settle window runs anyway and
        // the run starts on its own (the person opted into skipping the gate).
        // Captured before the move so `result` isn't borrowed after it's stored.
        let landed = matches!(result, Ok(()));
        self.scene_state_auto_apply_result = Some(result);
        if landed {
            self.checkpoint_settle_until = Some(Instant::now() + self.config.checkpoint_settle());
        } else {
            self.arm_auto_confirm_settle();
        }
    }

    /// True when a verified checkpoint's settle window has expired and the gate
    /// is still armed — i.e. the moment the auto-confirm path should start the
    /// measured run. The telemetry thread checks this each tick. False when no
    /// settle is pending, the gate was already confirmed/cancelled, or the
    /// window hasn't elapsed yet.
    pub fn checkpoint_settle_due(&self) -> bool {
        self.checkpoint_confirm_pending
            && self
                .checkpoint_settle_until
                .is_some_and(|t| Instant::now() >= t)
    }

    /// The auto-confirm half of a checkpointed Start, driven by the telemetry
    /// thread once the settle window expires: starts the measured run on its
    /// own, mirroring [`crate::commands::confirm_checkpoint`]'s start path
    /// (same re-entry guard, same suite bookkeeping). A no-op if the gate isn't
    /// armed or a benchmark/replay is already going, so a stale tick can never
    /// double-start.
    pub fn settle_complete_start(&mut self) {
        if !self.checkpoint_confirm_pending {
            return;
        }
        if self.active_run.is_some() || self.input.is_playing() || self.plugin_install_in_flight {
            // A plugin install is still writing off the lock; defer the auto-start
            // (the gate stays armed, so the next tick retries once it's done).
            return;
        }
        self.setup_complete_start();
    }

    /// The gate is done with, by hand or by itself: start the run. For a game
    /// that was launched for it, the relaunch lifecycle has the scene and takes
    /// it from here.
    pub(crate) fn setup_complete_start(&mut self) {
        self.checkpoint_settle_until = None;
        self.checkpoint_confirm_pending = false;
        match self.pending_creator_run.as_mut() {
            Some(pending) if pending.phase == CreatorRunPhase::SettingUp => {
                pending.phase = CreatorRunPhase::WaitAttach;
                pending.cold_launch = false;
                pending.setup_done = true;
            }
            _ => {
                self.start_benchmark();
                self.fail_suite_if_start_failed();
            }
        }
    }
}
