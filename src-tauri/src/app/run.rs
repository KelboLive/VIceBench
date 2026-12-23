//! The run half of `App`: starting and stopping benchmarks (including the
//! scene-layer run arming) and publishing the run-save outcome, split
//! out of `app.rs` so the god-struct's `impl App` is one file per concern.

use super::*;

impl App {
    /// Phase 5: create the collector staging metrics directory for a run that
    /// is about to start. A third-party probe writes `metrics/*.jsonl` here
    /// while the run is in flight, because the final run folder doesn't exist
    /// until save. Best-effort: a failure to create it means the run proceeds
    /// without collector support (a warning, not a failed start), so the
    /// benchmark itself is never blocked by the collector side-channel.
    pub(crate) fn create_collector_staging(&mut self) -> Option<PathBuf> {
        let temp_key = format!(
            "{}_staging",
            chrono::Local::now().format("%Y-%m-%d_%H%M%S%.f")
        );
        let dir = crate::collector::staging_metrics_dir(&self.config.output_dir_abs(), &temp_key);
        match std::fs::create_dir_all(&dir) {
            Ok(()) => Some(dir),
            Err(e) => {
                self.notify(
                    format!("Could not create the collector metrics directory: {e}"),
                    MessageKind::Warn,
                );
                None
            }
        }
    }

    pub fn start_benchmark(&mut self) {
        let Some((_, scene)) = self.selected_scene.and_then(|i| self.scenes.get(i)) else {
            self.notify(
                "Pick a scene first (Scenes tab) — it's the scripted drive the benchmark replays.",
                MessageKind::Warn,
            );
            return;
        };
        // Own the scene up front: the A/B fairness block below notifies (which
        // needs `&mut self`) while reading the scene's fields, and a live borrow
        // of `self.scenes` would conflict with that. One extra clone per start
        // is nothing next to the benchmark itself.
        let scene = scene.clone();

        // A scene-layer relaunch already in flight owns the settings file (or
        // the throwaway copy) and the watcher; starting another run now would
        // measure under the wrong label. Let it finish (close the game) first.
        if self.pending_creator_run.is_some() || self.relaunch_transition_in_flight {
            self.notify(
                "A scene-layer relaunch is still in flight — close the game (or let the run finish) before starting another one.",
                MessageKind::Warn,
            );
            return;
        }

        let active = self.config.active_runner();
        // The layer this scene was recorded on (the scene dictates the layer):
        // `created_on` when present, else the picture's layer for legacy
        // scenes, else `None` (no signal — run against the layer in effect).
        let scene_layer = scene.layer();
        // The picture only applies when it was captured on the scene's own
        // layer — settings map 1:1 onto the same layer only (see
        // [`crate::input_macro::CreatorSettings`]).
        let picture =
            scene_layer.and_then(|l| scene.creator_settings.clone().filter(|c| c.runner == l));
        // Relaunch when the scene names a layer other than the one in effect,
        // or carries a picture for the layer in effect (the creator flow).
        let relaunch = scene_layer.is_some() && (picture.is_some() || scene_layer != active);

        if relaunch {
            let layer = scene_layer.expect("relaunch implies a scene layer");
            let Some(root) = self.resolve_layer_root(layer) else {
                let name = layer.display_name();
                self.notify(
                    format!(
                        "Scene \"{}\" was recorded on {}, which isn't set up here — point ViceBench at your {} folder in App settings → Paths to run it.",
                        scene.name, name, name
                    ),
                    MessageKind::Error,
                );
                return;
            };
            // A relaunch leaves the A/B session's pinned environment (and, for
            // a picture run, the pinned settings), so it's refused rather than
            // silently unfair.
            if self.active_ab.is_some() {
                self.notify(
                    "A/B session pins the environment for a fair comparison — a scene-layer relaunch would change it mid-session. Stop the A/B session first.",
                    MessageKind::Error,
                );
                return;
            }
            self.begin_layer_run(scene, layer, root, picture, active != Some(layer));
            return;
        }

        // No relaunch (the scene's layer matches the one in effect): when
        // nothing is attached, launch it ourselves instead of asking the user
        // to — the same `begin_layer_run` machinery the layer-mismatch path
        // above uses, which already launches straight through when nothing
        // was running (no close-prompt). Only a genuinely unresolvable active
        // layer (fresh install, nothing configured/autodetectable) falls
        // through to the warning below.
        if !self.monitor.is_attached() {
            let Some(layer) = active else {
                self.notify(
                    format!(
                        "No process named \"{}\" found yet. Launch the game first.",
                        self.config.target_exe
                    ),
                    MessageKind::Warn,
                );
                return;
            };
            let Some(root) = self.resolve_layer_root(layer) else {
                let name = layer.display_name();
                self.notify(
                    format!(
                        "No process named \"{}\" found yet, and {} isn't set up here — point ViceBench at your {} folder in App settings → Paths to launch it automatically.",
                        self.config.target_exe, name, name
                    ),
                    MessageKind::Warn,
                );
                return;
            };
            // `relaunch` being false and `scene_layer` matching (or being
            // unset) means `picture` is always `None` here (see `relaunch`'s
            // definition above) — nothing to apply, just launch the layer in
            // effect with its own settings.
            self.begin_layer_run(scene, layer, root, None, false);
            return;
        }

        // A/B fairness enforcement. This check lives HERE — not in the Start
        // command — so every start path is covered identically: the manual
        // Start, the checkpoint Confirm gate, the settle auto-start, and the
        // suite's between-scenes advance. A session pins one scene; anything
        // that would make the comparison unfair blocks the start (scene
        // mismatch, Settings-axis settings drift outside the target setting),
        // while warn-level drift (hardware, driver, Build-axis settings) is
        // flagged but allowed through — the verdict re-checks it anyway.
        if let Some(ab) = self.active_ab.clone() {
            match self.ab_store.load_result(&ab.test_id) {
                Ok(None) => {
                    // The session was deleted out from under us — drop the tag
                    // so the run proceeds unattributed instead of failing forever.
                    self.active_ab = None;
                    self.notify(
                        format!("A/B session {} no longer exists — its tag was cleared; this run won't be attributed.", ab.test_id),
                        MessageKind::Warn,
                    );
                }
                Err(e) => {
                    // The session exists but its ab.json is unreadable/corrupt.
                    // Same graceful drop as a deletion (the run proceeds
                    // unattributed), but the toast says what's actually wrong
                    // instead of claiming the session is gone.
                    self.active_ab = None;
                    self.notify(
                        format!("{e} — its tag was cleared; this run won't be attributed."),
                        MessageKind::Warn,
                    );
                }
                Ok(Some(test)) => {
                    if !test.arms.iter().any(|a| a.arm_id == ab.arm_id) {
                        self.active_ab = None;
                        self.notify(
                            format!("Arm \"{}\" isn't part of A/B session {} — its tag was cleared; this run won't be attributed.", ab.arm_id, ab.test_id),
                            MessageKind::Warn,
                        );
                    } else if scene.name != test.scene_name
                        || !run_record::scene_identities_match(
                            &scene.content_hash(),
                            &scene.scene_fingerprint(),
                            &test.scene_macro_hash,
                            &test.scene_fingerprint,
                        )
                        || scene.starting_checkpoint != test.scene_starting_checkpoint
                    {
                        self.notify(
                            format!(
                                "A/B session pins the scene \"{}\" (starting checkpoint \"{}\"). Start that scene to keep the comparison fair — this one doesn't match.",
                                test.scene_name, test.scene_starting_checkpoint
                            ),
                            MessageKind::Error,
                        );
                        return;
                    } else {
                        match test.axis {
                            AbAxis::Settings => {
                                let diff = ab_test::settings_diff(
                                    &self.settings_values,
                                    &test.settings_snapshot,
                                    test.target_setting.as_deref(),
                                );
                                if !diff.is_empty() {
                                    self.notify(
                                        format!(
                                            "A/B session pins the settings — these differ outside the target setting: {}. Keep them pinned for a fair comparison.",
                                            diff.join(", ")
                                        ),
                                        MessageKind::Error,
                                    );
                                    return;
                                }
                            }
                            AbAxis::Build => {
                                let diff = ab_test::settings_diff(
                                    &self.settings_values,
                                    &test.settings_snapshot,
                                    None,
                                );
                                if !diff.is_empty() {
                                    self.notify(
                                        format!(
                                            "Build-axis A/B: settings drifted since the session was created ({}). The run is recorded, but the verdict flags it.",
                                            diff.join(", ")
                                        ),
                                        MessageKind::Warn,
                                    );
                                }
                            }
                            AbAxis::Custom => {}
                        }
                        if self.hardware.cpu_name != test.hardware.cpu_name
                            || self.hardware.gpu_name != test.hardware.gpu_name
                        {
                            self.notify("A/B session: hardware differs from the machine the session was created on — the verdict flags this run.", MessageKind::Warn);
                        }
                        let driver = (!self.driver_label.trim().is_empty())
                            .then(|| self.driver_label.trim().to_string());
                        if driver != test.driver_version {
                            self.notify("A/B session: driver version differs from the one the session was created with — the verdict flags this run.", MessageKind::Warn);
                        }
                    }
                }
            }
        }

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
            // The player thread couldn't be spawned: report it and don't
            // start a run that would never receive any input.
            self.notify(
                format!("Could not start playback: {e:#}"),
                MessageKind::Error,
            );
            return;
        }
        // Capture the settings in effect at START (not stop), so a mid-run
        // settings save can't misattribute the run's reproducibility record.
        // A fresh resolve (small I/O, like the scene hash above) rather than
        // the cached path, so a hand-edited settings.ini is captured as-is.
        let runner = self.config.active_runner();
        let effective_settings = match runner {
            Some(r) => {
                let ini_path = self.config.resolve_settings_ini_path();
                let runner_root = self.config.active_root().map(|p| p.to_path_buf());
                let captured =
                    settings_ini::capture_effective(r, ini_path.as_deref(), runner_root.as_deref());
                match captured {
                    Ok(eff) => Some(eff),
                    Err(e) => {
                        self.notify(
                            format!("Could not capture the settings in effect for reproducibility: {e:#}"),
                            MessageKind::Warn,
                        );
                        None
                    }
                }
            }
            None => None,
        };
        // Phase 5: create the collector staging metrics directory so a
        // third-party probe has a known place to write `metrics/*.jsonl` while
        // the run is in flight (the final run folder doesn't exist until save).
        let collector_staging = self.create_collector_staging();
        self.active_run = Some(ActiveRun {
            scene_name: scene.name.clone(),
            scene_starting_checkpoint: scene.starting_checkpoint.clone(),
            scene_requires_mods: scene.requires_mods.clone(),
            scene_macro_hash: scene.content_hash(),
            scene_fingerprint: scene.scene_fingerprint(),
            runner,
            effective_settings,
            ran_with_creator_settings: false,
            matrix_weather: self.pending_matrix_weather.take(),
            background_stats: None,
            collector_staging,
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
        self.notify("Benchmark started.", MessageKind::Info);
    }

    /// Resolves the scene layer's install folder, giving it one auto-detect try
    /// when it's still unset (so a freshly-installed layer just works instead of
    /// demanding a browse). `None` when the layer isn't installed / its root is
    /// unset — the caller refuses the run and points the person at App settings
    /// → Paths.
    fn resolve_layer_root(&mut self, layer: LayerId) -> Option<PathBuf> {
        if let Some(root) = self.config.root_for(layer) {
            return Some(root.to_path_buf());
        }
        let found = layer.autodetect_root()?;
        self.config.set_root(layer, found.clone());
        // Best-effort persist: the root is in memory for this run either way,
        // but a failed save means the find won't stick across restarts.
        if let Err(e) = self.config.save() {
            self.notify(
                format!(
                    "Found {}'s folder at {} but couldn't save it: {e}",
                    layer.display_name(),
                    found.display()
                ),
                MessageKind::Warn,
            );
        }
        Some(found)
    }

    /// Begins a scene-layer run: arms the `WaitGameClose` phase and returns —
    /// cheap and lock-safe either way. If a game is still running, the person
    /// is asked to close it (ViceBench never closes it itself); if it's
    /// already closed, the phase is armed silently and the very next relaunch
    /// tick ([`Self::take_relaunch_transition`] / [`relaunch`]) sees
    /// `WaitGameClose` with nothing to wait for and proceeds straight to the
    /// apply + relaunch, UNLOCKED — same as the "ask to close it, then it
    /// exits" path converges on. This used to call straight into
    /// `apply_and_relaunch` here when the game was already closed, which ran
    /// the data-root copy / settings swap and the process spawn synchronously
    /// inside whatever lock hold reached `start_benchmark` (H-Critical of the
    /// relaunch-lock audit); unifying both cases onto the poll-driven path
    /// means `start_benchmark` itself never does slow I/O. `watcher_switch` is
    /// true when the scene's layer differs from the active pick, so the
    /// process watcher must be pointed at the scene layer's exe + caption
    /// marker for the run and restored afterwards — decided fresh at the
    /// actual relaunch (the pick may change while this phase waits), so it's
    /// not threaded through here.
    fn begin_layer_run(
        &mut self,
        scene: input_macro::Macro,
        runner: LayerId,
        root: PathBuf,
        creator: Option<input_macro::CreatorSettings>,
        _watcher_switch: bool,
    ) {
        let currently_attached = self.monitor.is_attached();
        // Only needed for the "still running" notify below; grabbed before
        // `scene` moves into the pending record so that doesn't need a full
        // clone (it can carry a long recorded-input list).
        let scene_name = scene.name.clone();
        self.pending_creator_run = Some(PendingCreatorRun {
            scene,
            runner,
            root,
            creator,
            phase: CreatorRunPhase::WaitGameClose,
            applied_ini: None,
            data_root: None,
            restore_armed: false,
            // Not switched yet — the relaunch (driven from poll) decides and
            // records it, since the pick may still change while this waits.
            watcher_switched: false,
            cold_launch: !currently_attached,
            cold_launch_settle_until: None,
        });
        if currently_attached {
            // A game is running: ask the user to close it; the relaunch
            // happens once it's gone. The running game is the layer in
            // effect (that's what the watcher points at), which may differ
            // from the scene's.
            let running = self.config.active_runner().unwrap_or(runner);
            self.notify(
                format!(
                    "Close {} — ViceBench will relaunch {} for \"{}\" as soon as it exits.",
                    running.display_name(),
                    runner.display_name(),
                    scene_name
                ),
                MessageKind::Info,
            );
        }
        // Already closed: silent — the relaunch tick's own "Relaunching..."
        // notify (see `commit_relaunch_outcome`) is the one true toast, same
        // as it already was for the "game exits" path.
    }

    /// Ends the active run. With `save`, the heavy completion work (build
    /// probe, launch summary, file writes) is split off: this locked phase
    /// takes the run and snapshots everything the unlocked save needs,
    /// returning a [`PendingRunSave`] the caller finishes OFF the lock and
    /// publishes via [`App::publish_run_save`]. Without `save` (or with no
    /// frame data) there is nothing to persist, so it notifies and advances the
    /// suite right here and returns `None`.
    pub fn stop_benchmark(&mut self, save: bool) -> Option<PendingRunSave> {
        self.input.stop_playback();
        let run = self.active_run.take()?;
        // A creator-settings run ends with the game process exiting, which
        // drives the restore in [`App::poll_monitor`]; a manual stop here
        // still has the game running, so the restore record must stay armed
        // until that exit. Nothing to undo on the stop itself.
        if !save || run.samples.is_empty() {
            // Phase 5: nothing will be saved, so the collector staging dir has
            // no run folder to merge into — remove it (the `<temp-key>` dir,
            // matching `merge_staging_metrics`'s cleanup) best-effort so it
            // doesn't orphan. A stopped-without-save run is a designed-for,
            // common flow (e.g. "PresentMon ran but no frame-time column"), so
            // this is not a rare edge case.
            if let Some(staging) = run.collector_staging.as_deref() {
                let _ = std::fs::remove_dir_all(staging.parent().unwrap_or(staging));
            }
            let message = if run.samples.is_empty() && self.monitor.frame_time_column_missing() {
                "Benchmark stopped (not saved) — PresentMon ran, but its output didn't include a frame-time column \
                 this version understands. Check the PresentMon command template in App settings."
                    .to_string()
            } else {
                "Benchmark stopped (not saved — no frame data was captured).".to_string()
            };
            self.notify(message, MessageKind::Warn);
            self.advance_suite_if_active();
            return None;
        }

        // Phase 1 (locked): snapshot everything the unlocked save needs. The
        // probe, config reads, and file writes all happen in
        // `PendingRunSave::save` with the lock released. `Stats::compute`
        // derives VRAM availability per-sample, so a run measured with the
        // monitor down (or with failing polls) never persists its 0.0 VRAM
        // fields as if they were real readings.
        let stats = Stats::compute(&run.samples, &run.hitches);
        // The layer this run was started under — the run's own captured
        // runner, NOT the active pick. A scene-layer relaunch (see
        // `begin_layer_run`) runs the scene's layer without changing the pick,
        // so the pick can differ from the layer actually benchmarked; every
        // launcher-derived field below must follow the run, or the record's
        // build probe and launch summary get misattributed to the wrong layer.
        let run_runner = run.runner.or_else(|| self.config.active_runner());
        let run_root = run_runner.and_then(|r| self.config.root_for(r));
        // A layer whose settings come from a `launcher-config.json` (the
        // LauncherConfigJson layout — today only VODKA) writes that config to
        // fold into the record; the other layouts have no equivalent — their
        // launch config IS the resolved `settings.ini`, so fall back to
        // summarizing that file instead. Such a layer falls back too when that
        // config is missing or holds no recognizable launch options (its
        // settings path itself comes from that config, so it usually stays
        // `None` then). Keyed on the descriptor's layout, not layer identity,
        // so a new layer with the same shape folds its config without a new arm.
        let launcher_config_path = match run_runner {
            Some(runner)
                if runner.descriptor().settings_layout
                    == crate::runner::SettingsLayout::LauncherConfigJson =>
            {
                run_root.map(|r| r.join(crate::runner::contracts::LAUNCHER_CONFIG_JSON))
            }
            _ => None,
        };
        // Phase 4b: background-load contamination. The telemetry thread's
        // sampler accumulated `background_stats` while the run was active (see
        // `crate::telemetry`); stamp the run with them and derive the
        // `contaminated` flag from the threshold. No samples — a very short run,
        // or the sampler never fired — means no evidence of contamination, which
        // is the safe default (a clean flag, not a guessed one). `contaminated`
        // is derived through a borrow so `run` stays whole for the record's
        // other fields; the stats themselves move into the record below.
        let contaminated = run
            .background_stats
            .as_ref()
            .is_some_and(crate::background_load::is_contaminated);
        let low_pct_history =
            run_record::low_pct_over_time(&run.samples, run_record::LOW_PCT_BUCKET_MS);
        let record = RunRecord {
            id: run_record::make_run_id(&run.scene_name),
            scene_name: run.scene_name.clone(),
            scene_starting_checkpoint: run.scene_starting_checkpoint.clone(),
            scene_requires_mods: run.scene_requires_mods.clone(),
            scene_macro_hash: run.scene_macro_hash.clone(),
            scene_fingerprint: run.scene_fingerprint.clone(),
            runner: run.runner,
            started_at: chrono::Local::now().to_rfc3339(),
            duration_s: run.elapsed().as_secs_f64(),
            frame_source: self.monitor.frame_source_kind(),
            target_exe: self.config.target_exe.clone(),
            // Filled in by `PendingRunSave::save` (unlocked): both the probe
            // and the launch summary do blocking I/O.
            build: BuildIdentity {
                git_describe: None,
                git_commit: None,
                git_dirty: false,
                exe_blake3: None,
                exe_size_bytes: None,
                exe_modified: None,
                label: None,
            },
            driver_version: (!self.driver_label.trim().is_empty())
                .then(|| self.driver_label.trim().to_string()),
            hardware: self.hardware.clone(),
            settings_snapshot: self.settings_values.clone(),
            effective_settings: run.effective_settings,
            ran_with_creator_settings: run.ran_with_creator_settings,
            launch_summary: None,
            ab_test_id: self.active_ab.as_ref().map(|ab| ab.test_id.clone()),
            arm_id: self.active_ab.as_ref().map(|ab| ab.arm_id.clone()),
            matrix_weather: run.matrix_weather.clone(),
            contaminated,
            background_stats: run.background_stats,
            stats,
            low_pct_history,
        };

        Some(PendingRunSave {
            record,
            samples: run.samples,
            hitches: run.hitches,
            launcher_config_path,
            launcher_runner: run_runner,
            launcher_root: run_root.map(|p| p.to_path_buf()),
            probe_exe: self.monitor.exe_path(),
            build_label: (!self.build_label.trim().is_empty())
                .then(|| self.build_label.trim().to_string()),
            collector_staging: run.collector_staging,
            store: self.run_store.clone(),
        })
    }

    /// Phase 3 of the run save (locked): publish the outcome of the unlocked
    /// save — the toast, the "last finished run" the Dashboard/HUD read, and
    /// the refreshed History — then advance the suite if one is still driving.
    /// `history` is the post-save rescan the caller did OFF the lock (the
    /// rescan is O(every saved run) and grows unboundedly, so it must not run
    /// under this lock — same split as `delete_run_inner`); `Some` iff the save
    /// succeeded. The A/B verdict in the suite advance reads the cached
    /// History, so the rescan must land before the advance — both happen here,
    /// in this one hold, in order. The suite only advances when nothing else
    /// took the run slot during the unlocked save; a manual Start that slipped
    /// in would otherwise get a second scene started on top of it.
    pub fn publish_run_save(
        &mut self,
        record: RunRecord,
        result: Result<PathBuf, String>,
        history: Option<(Vec<RunRecord>, usize)>,
    ) {
        match result {
            Ok(dir) => {
                self.notify(format!("Run saved to {}", dir.display()), MessageKind::Info);
                self.last_finished_run = Some(record);
                if let Some((records, failed)) = history {
                    self.publish_history(records, failed);
                }
            }
            Err(e) => self.notify(format!("Couldn't save the run: {e:#}"), MessageKind::Error),
        }
        if self.active_run.is_none() && !self.input.is_playing() {
            self.advance_suite_if_active();
        }
    }
}
