//! The run half of `App`: starting and stopping benchmarks (including the
//! scene-layer run arming) and publishing the run-save outcome, split
//! out of `app.rs` so the god-struct's `impl App` is one file per concern.

use super::*;

use crate::checkpoint::CheckpointApply;

/// What a run without a scene is called in History.
const FREE_DRIVE: &str = "Free Drive";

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

    /// What Start runs: the selected scene, or with none selected, whatever the
    /// person does themselves.
    fn scene_to_run(&self) -> input_macro::Macro {
        match self.selected_scene.and_then(|i| self.scenes.get(i)) {
            Some((_, scene)) => scene.clone(),
            None => input_macro::Macro {
                name: FREE_DRIVE.to_string(),
                ..Default::default()
            },
        }
    }

    pub fn start_benchmark(&mut self) {
        self.follow_settings_file(true);
        let scene = self.scene_to_run();

        // A run already being set up owns the settings file and the game.
        if self.relaunching() {
            self.notify(
                "The game is still being launched for the last run. Let that finish, or cancel it, before starting another one.",
                MessageKind::Warn,
            );
            return;
        }
        if !self.ab_allows(&scene) {
            return;
        }

        // The session VIceBench launched for an earlier run is still open.
        if self.pending_creator_run.is_some() {
            if self.session_fits(&scene) {
                let pending = self.pending_creator_run.as_mut().expect("checked above");
                pending.scene = scene;
                // The settings in effect are read again and the run starts.
                pending.phase = CreatorRunPhase::WaitAttach;
                pending.cold_launch = false;
                pending.setup_done = true;
                pending.explained = false;
            } else {
                self.notify(
                    "The game is still running with another scene's settings. Close it first: yours come back when it exits.",
                    MessageKind::Warn,
                );
            }
            return;
        }

        let active = self.config.active_runner();
        let picture = self.borrowed_settings(&scene);
        let layer = scene.layer().or(active);
        let relaunch = picture.is_some() || layer != active;
        if !relaunch && self.monitor.is_attached() {
            // The settings in effect are captured fresh, not from the cached
            // ones, so a hand-edited settings.ini is recorded as it is.
            let settings = active.map(|r| {
                settings_ini::capture_effective(
                    r,
                    self.config.resolve_settings_ini_path().as_deref(),
                    self.config.active_root(),
                )
                .map_err(|e| format!("they can't be read ({e:#})"))
            });
            let settings = if self.settings_saved_in_game {
                Some(Err("you saved some while the game was open, and it only reads them when it starts. Restart it to measure them".to_string()))
            } else {
                settings
            };
            self.begin_run(scene, active, settings, false);
            return;
        }

        let Some(layer) = layer else {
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
            let (message, kind) = if self.sweep_pass.is_some() {
                (
                    format!(
                        "Testing a setting starts the game again for every value, and VIceBench can't: point it at your {name} folder in App settings."
                    ),
                    MessageKind::Error,
                )
            } else if relaunch {
                (
                    format!(
                        "\"{}\" was recorded on {name}, which isn't set up here. Point VIceBench at your {name} folder in App settings to run it.",
                        scene.name
                    ),
                    MessageKind::Error,
                )
            } else {
                (
                    format!(
                        "The game isn't running, and VIceBench can't launch it: point it at your {name} folder in App settings."
                    ),
                    MessageKind::Warn,
                )
            };
            self.notify(message, kind);
            return;
        };
        // A relaunch leaves the A/B session's pinned environment, so it's
        // refused rather than silently unfair.
        if relaunch && self.active_ab.is_some() {
            self.notify(
                "This scene would restart the game with other settings than your test uses. Stop the test first, under Tests.",
                MessageKind::Error,
            );
            return;
        }
        self.begin_layer_run(scene, layer, root, picture);
    }

    /// The settings a run of `scene` borrows from whoever made it: only for a
    /// scene that came from someone else, only on its own layer (settings map
    /// 1:1 onto the same layer only), and not when they're what's in effect
    /// anyway. In a sweep it's the pass's value instead, always in a game
    /// started for it: a warm one next to fresh ones isn't a comparison.
    fn borrowed_settings(
        &self,
        scene: &input_macro::Macro,
    ) -> Option<input_macro::CreatorSettings> {
        if self.sweep_pass.is_some() {
            return self.sweep_pass.clone();
        }
        if !scene.imported {
            return None;
        }
        let picture = scene
            .creator_settings
            .clone()
            .filter(|c| Some(c.runner) == scene.layer())?;
        let root = self.config.root_for(picture.runner);
        let ini = self
            .config
            .settings_ini_override
            .clone()
            .or_else(|| root.and_then(|r| picture.runner.resolve_settings_ini(r)));
        let mine = settings_ini::capture_effective(picture.runner, ini.as_deref(), root).ok();
        let same = mine.is_some_and(|mine| {
            picture
                .values
                .iter()
                .all(|(key, value)| mine.values.get(key).is_none_or(|v| v == value))
        });
        (!same).then_some(picture)
    }

    /// Keeps up with changes made to the settings file elsewhere: in the
    /// game's own menu, a launcher, an editor. Edits nobody has saved yet stay.
    /// Looks at most once a second, unless `now`.
    pub(crate) fn follow_settings_file(&mut self, now: bool) {
        let recently = self
            .settings_looked_at
            .is_some_and(|at| at.elapsed() < Duration::from_secs(1));
        if (recently && !now) || self.settings_borrowed() {
            return;
        }
        self.settings_looked_at = Some(Instant::now());
        let (Some(runner), Some(path)) = (self.config.active_runner(), self.settings_path.clone())
        else {
            return;
        };
        let written = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let seen = Some((path.clone(), written));
        if self.settings_seen == seen {
            return;
        }
        // In the middle of being written, perhaps. It's looked at again.
        let Ok(fresh) = settings_ini::load(runner, &path) else {
            return;
        };
        self.settings_seen = seen;
        if fresh == self.settings_values {
            return;
        }
        let was = std::mem::replace(&mut self.settings_values, fresh);
        let keys: std::collections::BTreeSet<String> = was
            .keys()
            .chain(self.settings_values.keys())
            .cloned()
            .collect();
        for key in keys {
            if self.settings_pending.get(&key) == was.get(&key) {
                match self.settings_values.get(&key).cloned() {
                    Some(value) => self.settings_pending.insert(key, value),
                    None => self.settings_pending.remove(&key),
                };
            }
        }
        self.settings_changed = true;
    }

    /// Whether the settings file holds another run's settings right now. What's
    /// written to it then is lost when the person's own come back.
    pub(crate) fn settings_borrowed(&self) -> bool {
        self.relaunch_transition_in_flight
            || self
                .pending_creator_run
                .as_ref()
                .is_some_and(|p| p.applied_ini.is_some() && p.applied_ini == self.settings_path)
    }

    /// Whether the game session VIceBench launched earlier will do for
    /// `scene`: still open, the same layer, and the same settings.
    pub(super) fn session_fits(&self, scene: &input_macro::Macro) -> bool {
        let Some(session) = &self.pending_creator_run else {
            return false;
        };
        let layer = scene.layer().or(self.config.active_runner());
        let settings = match (self.borrowed_settings(scene), &session.creator) {
            (None, None) => true,
            (Some(wanted), Some(have)) => wanted.values == have.values,
            // The borrowed ones are already in the file: told apart from a
            // scene that wants your own only by what it asked for.
            (None, Some(have)) => {
                scene.imported
                    && scene
                        .creator_settings
                        .as_ref()
                        .is_some_and(|c| c.values == have.values)
            }
            (Some(_), None) => false,
        };
        self.monitor.is_attached() && layer == Some(session.runner) && settings
    }

    /// Starts the selected scene's run, doing first things first: the game has
    /// to be up, on the right layer and with the right settings, before the
    /// scene can be put in place in it. Returns the setting up to do, for the
    /// caller to carry out off the lock, when the game is ready for that now.
    /// Otherwise the start is on its way or has said why it isn't.
    pub fn begin_start(&mut self, weather: Option<&str>) -> Option<CheckpointApply> {
        let scene = self.scene_to_run();
        if (weather.is_some() || scene.needs_setup()) && self.game_ready_for(&scene) {
            return self.checkpoint_prepare_with_weather(weather);
        }
        // An "in position?" that's still waiting was about the scene before. (One
        // for a game that's being launched goes with that launch.)
        if self.checkpoint_confirm_pending && self.pending_creator_run.is_none() {
            self.drop_setup();
        }
        self.start_benchmark();
        None
    }

    fn game_ready_for(&self, scene: &input_macro::Macro) -> bool {
        if self.pending_creator_run.is_some() || self.relaunching() {
            return !self.relaunching() && self.session_fits(scene);
        }
        let active = self.config.active_runner();
        self.monitor.is_attached()
            && self.borrowed_settings(scene).is_none()
            && (scene.layer().is_none() || scene.layer() == active)
    }

    /// Performs the scene in the game and starts measuring. `false`, having
    /// said why, when it can't.
    pub(super) fn begin_run(
        &mut self,
        scene: input_macro::Macro,
        runner: Option<LayerId>,
        settings: Option<Result<EffectiveSettings, String>>,
        ran_with_creator_settings: bool,
    ) -> bool {
        let window = self
            .monitor
            .pid()
            .and_then(crate::window_util::find_window_for_pid);
        let target_duration = self.config.benchmark_duration();
        let repeat = self.config.loop_scene_to_fill_duration;
        let lead_in = self.config.pre_roll();
        if let Err(e) = self.input.perform(
            &scene,
            lead_in,
            repeat.then_some(target_duration),
            window,
            self.config.freecam_ease,
        ) {
            self.notify(format!("The run couldn't start: {e:#}"), MessageKind::Error);
            return false;
        }
        let (effective_settings, unrecorded) = match settings {
            Some(Ok(settings)) => (Some(settings), None),
            Some(Err(why)) => (None, Some(why)),
            None => (None, None),
        };
        // From the file this run is using, which isn't always the person's.
        let settings_snapshot = effective_settings
            .as_ref()
            .and_then(|used| used.settings_ini_path.as_deref())
            .zip(runner)
            .and_then(|(ini, runner)| settings_ini::load(runner, ini.as_ref()).ok())
            .unwrap_or_else(|| self.settings_values.clone());
        // A probe needs somewhere to write its metrics while the run is in
        // flight: the run's own folder doesn't exist until it's saved.
        let collector_staging = self.create_collector_staging();
        let now = Instant::now();
        // Nobody drives the same way twice: a free drive is only ever
        // comparable with itself, whatever its name says.
        let (hash, fingerprint) = if scene.name == FREE_DRIVE && scene.events.is_empty() {
            let once = format!("free-drive-{}", uuid::Uuid::new_v4());
            (once.clone(), once)
        } else {
            (scene.content_hash(), scene.scene_fingerprint())
        };
        // A scene that only stands somewhere has nothing to end with.
        let moves = !scene.events.is_empty()
            || !scene.cam_waypoints.is_empty()
            || !scene.waypoints.is_empty();
        self.active_run = Some(ActiveRun {
            scene_macro_hash: hash,
            scene_fingerprint: fingerprint,
            scene_name: scene.name,
            scene_starting_checkpoint: scene.starting_checkpoint,
            scene_requires_mods: scene.requires_mods,
            runner,
            effective_settings,
            ran_with_creator_settings,
            settings_snapshot,
            matrix_weather: self.pending_matrix_weather.take(),
            counts_for: self.pending_counts_for.take(),
            background_stats: None,
            collector_staging,
            started_at: now.checked_add(lead_in).unwrap_or(now),
            target_duration,
            samples: Vec::new(),
            hitches: Vec::new(),
            cached_low_pcts: (0.0, 0.0),
            cached_low_pcts_at: 0,
            hitch_detector: metrics::HitchDetector::new(
                self.config.hitch_floor_ms,
                self.config.hitch_multiplier,
            ),
            ends_with_scene: moves && !repeat,
            seen_attached: false,
            gone_since: None,
        });
        match unrecorded {
            Some(why) => self.notify(
                format!("Benchmark started, but not with a record of its settings: {why}."),
                MessageKind::Warn,
            ),
            None if ran_with_creator_settings => self.notify(
                "Benchmark started with the scene's own settings.",
                MessageKind::Info,
            ),
            None => self.notify("Benchmark started.", MessageKind::Info),
        }
        true
    }

    /// Whether an active A/B session lets this scene run. It pins one scene
    /// and, on the Settings axis, everything but the setting under test: any
    /// other start would make the comparison unfair and is refused. A drift
    /// that only casts doubt (hardware, driver, a Build session's settings) is
    /// said and let through, and the verdict checks it again.
    fn ab_allows(&mut self, scene: &input_macro::Macro) -> bool {
        if let Some(ab) = self.active_ab.clone() {
            match self.ab_store.load_result(&ab.test_id) {
                Ok(None) => {
                    // The session was deleted out from under us — drop the tag
                    // so the run proceeds unattributed instead of failing forever.
                    self.active_ab = None;
                    self.notify(
                        format!(
                            "The test {} was deleted, so this run doesn't count for it.",
                            ab.test_id
                        ),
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
                        format!("{e}. This run doesn't count for a test."),
                        MessageKind::Warn,
                    );
                }
                Ok(Some(test)) => {
                    if !test.arms.iter().any(|a| a.arm_id == ab.arm_id) {
                        self.active_ab = None;
                        self.notify(
                            format!("\"{}\" isn't part of the test {}, so this run doesn't count for it.", ab.arm_id, ab.test_id),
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
                                "Your test is in the scene \"{}\" (from \"{}\"). Start that one, or stop the test under Tests.",
                                test.scene_name, test.scene_starting_checkpoint
                            ),
                            MessageKind::Error,
                        );
                        return false;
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
                                            "Other settings changed since your test began, so it wouldn't be fair: {}. Change them back, or stop the test under Tests.",
                                            diff.join(", ")
                                        ),
                                        MessageKind::Error,
                                    );
                                    return false;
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
                                            "Settings changed since your test began: {}. The run counts, and the result says so.",
                                            diff.join(", ")
                                        ),
                                        MessageKind::Warn,
                                    );
                                }
                            }
                            AbAxis::Custom | AbAxis::Weather => {}
                        }
                        if self.hardware.cpu_name != test.hardware.cpu_name
                            || self.hardware.gpu_name != test.hardware.gpu_name
                        {
                            self.notify(
                                "Your test began on other hardware. The result says so.",
                                MessageKind::Warn,
                            );
                        }
                        let driver = (!self.driver_label.trim().is_empty())
                            .then(|| self.driver_label.trim().to_string());
                        if driver != test.driver_version {
                            self.notify(
                                "Your test began with another graphics driver. The result says so.",
                                MessageKind::Warn,
                            );
                        }
                    }
                }
            }
        }
        true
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

    /// Has the game launched for a run. Only arms it: the next relaunch tick
    /// ([`Self::take_relaunch_transition`]) does the work with the lock
    /// released, at once when the game is closed, or as soon as the person has
    /// closed it. VIceBench never closes it for them.
    fn begin_layer_run(
        &mut self,
        scene: input_macro::Macro,
        runner: LayerId,
        root: PathBuf,
        creator: Option<input_macro::CreatorSettings>,
    ) {
        let open = self.monitor.is_attached();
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
            // Decided at the relaunch: the pick can still change until then.
            watcher_switched: false,
            // Every pass of a sweep gets the same start.
            cold_launch: !open || self.sweep_pass.is_some(),
            cold_launch_settle_until: None,
            launched_at: None,
            setup_done: false,
            explained: false,
        });
        if open {
            let running = self.config.active_runner().unwrap_or(runner);
            self.notify(
                format!(
                    "Close {} — VIceBench will relaunch {} for \"{scene_name}\" as soon as it exits.",
                    running.display_name(),
                    runner.display_name(),
                ),
                MessageKind::Info,
            );
        }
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
            } else if !save {
                "Benchmark stopped. Nothing was saved.".to_string()
            } else if run.elapsed().is_zero() {
                "Benchmark stopped before it started measuring. Nothing was saved.".to_string()
            } else {
                "Benchmark stopped. No frames were captured, so nothing was saved.".to_string()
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
                run_root.map(|r| runner.launcher_config_path(r))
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
        let counts_for = run.counts_for.as_ref().or(self.active_ab.as_ref());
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
            settings_snapshot: run.settings_snapshot,
            effective_settings: run.effective_settings,
            ran_with_creator_settings: run.ran_with_creator_settings,
            launch_summary: None,
            ab_test_id: counts_for.map(|ab| ab.test_id.clone()),
            arm_id: counts_for.map(|ab| ab.arm_id.clone()),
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
            // How it went is the app's to say: it has the runs to compare it with.
            Ok(_) => {
                self.last_finished_run = Some(record);
                if let Some((records, failed)) = history {
                    self.publish_history(records, failed);
                }
            }
            Err(e) => self.notify(format!("Couldn't save the run: {e:#}"), MessageKind::Error),
        }
        // A saved run can be quicker than its replay is at letting go of the
        // keys, so this may have to wait for the next tick.
        self.suite_advance_due = self.suite_active && self.active_run.is_none();
        self.advance_suite_if_due();
    }
}
