use super::*;

use crate::input_macro;

/// How long the game gets to close by itself before the person is asked to do
/// it.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(45);

impl App {
    /// Starts the reference scenes back to back as one tracked suite — so a
    /// full standardized performance profile is a single click instead of
    /// three manual Start/wait/Start cycles. A scene joins the suite when it
    /// is flagged `reference` (saved from a template or installed from the
    /// reference pack) or when its name matches a template exactly (scenes
    /// recorded before the flag existed), so a reference scene still runs even
    /// if it was renamed. Template order comes first, then any other reference
    /// scenes. Does nothing (and says why) if no reference scene is recorded
    /// yet. The `queue_reference_suite` command gates this at QUEUE time (it
    /// refuses mid-run/mid-preview, since the advance path bypasses the Start
    /// gate); between scenes the suite still advances normally.
    pub fn queue_reference_suite(&mut self) {
        let mut queue = std::collections::VecDeque::new();
        // Canonical templates first, in their documented order. Queue the NAME
        // (not the index) so the queue survives a refresh_scenes re-sort.
        for tpl in crate::scene_templates::SCENE_TEMPLATES {
            if self.scenes.iter().any(|(_, m)| m.name == tpl.name) {
                queue.push_back(SuiteEntry::plain(tpl.name));
            }
        }
        // Then any other reference scenes — a renamed one the exact-name pass
        // above missed. List order (newest first), skipping names already queued.
        for (_, m) in &self.scenes {
            if m.reference && !queue.iter().any(|e| e.scene_name == m.name) {
                queue.push_back(SuiteEntry::plain(m.name.clone()));
            }
        }
        if queue.is_empty() {
            self.notify(
                "Can't start the reference suite — no reference scenes recorded yet. Record one from a template on the Scenes tab, or install the reference scene pack.",
                MessageKind::Warn,
            );
            return;
        }
        self.suite_total = queue.len();
        self.suite_queue = queue;
        self.suite_active = true;
        self.suite_kind = Some(SuiteKind::Reference);
        self.advance_suite_if_active();
    }

    /// Queues a session's repetitions of its pinned scene back to back as one
    /// tracked suite — the "Run N×" button on the A/B tab. The arm comes from
    /// `active_ab` (each run is tagged at start), so no per-entry arm state is
    /// needed; the suite just replays the pinned scene N times. `suite_total`
    /// is set so the wire's "scene X of Y" reads right, and the
    /// `SuiteKind::AbTest` session id marks this as an A/B suite so the
    /// completion line is the session's verdict rather than the
    /// reference-suite line.
    pub fn queue_ab_suite(&mut self, test: &crate::ab_test::AbTest) {
        let mut queue = std::collections::VecDeque::new();
        for _ in 0..test.repetitions {
            queue.push_back(SuiteEntry::plain(test.scene_name.clone()));
        }
        self.suite_total = queue.len();
        self.suite_queue = queue;
        self.suite_active = true;
        self.suite_kind = Some(SuiteKind::AbTest(test.id.clone()));
        self.advance_suite_if_active();
    }

    /// Queues a run matrix — the selected scene replayed across a set of
    /// weather conditions and repetitions (VIrage-style passes) — as one
    /// tracked suite. Each entry carries its weather, which the advance path
    /// applies (frozen) through the checkpoint path before the run starts, so
    /// one click yields a full benchmark matrix of varied conditions.
    ///
    /// `entries` comes from [`crate::run_matrix::generate_matrix`]; an empty
    /// matrix is a no-op that says why (the caller gates on a non-empty matrix
    /// at QUEUE time, like the reference suite gates on having scenes). The
    /// caller (the `queue_matrix_suite` command) has already gated on a busy
    /// run / active suite / a scene with a captured state and a plugin folder,
    /// since applying weather needs both. `SuiteKind::Matrix` marks this so
    /// the completion line reads "Run matrix complete" rather than the
    /// reference-suite line.
    pub fn queue_matrix_suite(&mut self, entries: Vec<crate::run_matrix::MatrixEntry>) {
        if entries.is_empty() {
            self.notify(
                "Can't start the run matrix — no weather conditions or repetitions to queue.",
                MessageKind::Warn,
            );
            return;
        }
        let mut queue = std::collections::VecDeque::new();
        for entry in entries {
            queue.push_back(SuiteEntry::matrix(entry.scene_name, entry.weather));
        }
        self.suite_total = queue.len();
        self.suite_queue = queue;
        self.suite_active = true;
        self.suite_kind = Some(SuiteKind::Matrix);
        self.advance_suite_if_active();
    }

    /// Queues a user-built run queue — an ordered list of (scene, repetition
    /// count) pairs picked from the Scenes/History list in the queue-builder
    /// UI — as one tracked suite, so an unattended overnight regression sweep
    /// (or any hand-picked back-to-back run) is a single click instead of one
    /// manual Start/wait/Start cycle per scene. Each entry repeats its scene
    /// `repetitions` times, back to back, in the order given. `SuiteKind::Custom`
    /// marks this so the completion line reads "Run queue complete" rather
    /// than the reference-suite line. The caller (`queue_custom_suite` command)
    /// has already gated on busy/suite-active/checkpoint-in-flight and
    /// validated every scene exists and every repetition count is at least 1,
    /// like the matrix suite's own command-side gates.
    pub fn queue_custom_suite(&mut self, entries: Vec<(String, usize)>) {
        let mut queue = std::collections::VecDeque::new();
        for (scene_name, repetitions) in entries {
            for _ in 0..repetitions {
                queue.push_back(SuiteEntry::plain(scene_name.clone()));
            }
        }
        self.suite_total = queue.len();
        self.suite_queue = queue;
        self.suite_active = true;
        self.suite_kind = Some(SuiteKind::Custom);
        self.advance_suite_if_active();
    }

    /// Queues a settings sweep — the selected scene replayed once per value of
    /// one setting — as one tracked suite. The layers read settings.ini when
    /// they start and not again, so every pass launches the game afresh with
    /// its value and closes it after (see [`Self::sweep_picture`]).
    ///
    /// `values` comes pre-validated by the caller (the `queue_settings_sweep`
    /// command). An empty `values` is a no-op that says why, mirroring
    /// [`Self::queue_matrix_suite`].
    pub fn queue_settings_sweep(
        &mut self,
        scene_name: String,
        setting_key: String,
        values: Vec<String>,
    ) {
        if values.is_empty() {
            self.notify(
                "Can't start the settings sweep — no values to sweep across.",
                MessageKind::Warn,
            );
            return;
        }
        let mut queue = std::collections::VecDeque::new();
        for value in values {
            queue.push_back(SuiteEntry::sweep(
                scene_name.clone(),
                setting_key.clone(),
                value,
            ));
        }
        self.suite_total = queue.len();
        self.suite_queue = queue;
        self.suite_active = true;
        self.suite_kind = Some(SuiteKind::Sweep(setting_key));
        self.advance_suite_if_active();
    }

    /// Queues a weather × settings matrix — the selected scene replayed under
    /// every (weather, setting value) pair — as one tracked suite. Each entry
    /// carries both: the value the way [`Self::queue_settings_sweep`] does, and
    /// the weather the way [`Self::queue_matrix_suite`] does.
    ///
    /// `entries` comes from
    /// [`crate::run_matrix::generate_weather_settings_matrix`]; an empty
    /// matrix is a no-op that says why.
    pub fn queue_weather_settings_matrix(
        &mut self,
        entries: Vec<crate::run_matrix::WeatherSettingsEntry>,
        setting_key: String,
    ) {
        if entries.is_empty() {
            self.notify(
                "Can't start the weather × settings matrix — no weather conditions, values, or repetitions to queue.",
                MessageKind::Warn,
            );
            return;
        }
        let mut queue = std::collections::VecDeque::new();
        for entry in entries {
            queue.push_back(SuiteEntry::weather_sweep(
                entry.scene_name,
                entry.weather,
                setting_key.clone(),
                entry.value,
            ));
        }
        self.suite_total = queue.len();
        self.suite_queue = queue;
        self.suite_active = true;
        self.suite_kind = Some(SuiteKind::WeatherSettingsMatrix(setting_key));
        self.advance_suite_if_active();
    }

    /// What a sweep pass changes in settings.ini: the one value. Everything
    /// else in the file stays as it is. The queue command has checked the key
    /// and the value, so a refusal here means the settings list changed since.
    fn sweep_picture(
        &self,
        key: &str,
        token: &str,
    ) -> Result<input_macro::CreatorSettings, String> {
        let runner = self
            .config
            .active_runner()
            .ok_or_else(|| "no layer is picked".to_string())?;
        let settings = settings_ini::ini_settings(runner);
        let setting = settings
            .iter()
            .find(|s| s.key == key)
            .ok_or_else(|| format!("{} doesn't have it", runner.display_name()))?;
        if !setting.choices.iter().any(|c| c.text == token) {
            return Err(format!("\"{token}\" isn't one of its choices"));
        }
        Ok(input_macro::CreatorSettings {
            runner,
            values: [(key.to_string(), token.to_string())].into(),
            registry: crate::run_record::RegistrySource {
                kind: crate::run_record::RegistryKind::Vendored,
                source_url: None,
                fetched_at: None,
            },
            captured_at: String::new(),
        })
    }

    /// Every way a suite can end goes through here.
    fn end_suite(&mut self) {
        self.suite_queue.clear();
        self.suite_active = false;
        self.suite_total = 0;
        self.suite_kind = None;
        self.suite_waiting = false;
        self.suite_close_by = None;
        self.suite_advance_due = false;
        self.pending_matrix_weather = None;
        self.sweep_pass = None;
    }

    /// What a message about a suite being over ends with while the game is
    /// still open with settings that aren't the person's own.
    fn settings_come_back(&self) -> &'static str {
        if self
            .pending_creator_run
            .as_ref()
            .is_some_and(|p| p.applied_ini.is_some())
        {
            " Your own settings come back when you close the game."
        } else {
            ""
        }
    }

    /// Asks the game VIceBench launched to close, for the next scene of the
    /// suite to start in a fresh one.
    fn close_for_next(&mut self, name: &str) {
        self.suite_waiting = true;
        let asked = self
            .monitor
            .pid()
            .and_then(crate::window_util::find_window_for_pid)
            .is_some_and(crate::window_util::ask_to_close);
        if asked {
            self.suite_close_by = Some(Instant::now() + CLOSE_TIMEOUT);
            self.notify(
                format!("Closing the game. \"{name}\" is next and starts it again with its own settings."),
                MessageKind::Info,
            );
        } else {
            self.ask_person_to_close(name);
        }
    }

    fn ask_person_to_close(&mut self, name: &str) {
        self.suite_close_by = None;
        self.notify(
            format!("Close the game: \"{name}\" is next and needs different settings. The rest runs by itself."),
            MessageKind::Warn,
        );
    }

    /// [`Self::advance_suite_if_active`] once the last scene's replay has let
    /// go of the keys.
    pub(super) fn advance_suite_if_due(&mut self) {
        if self.suite_close_by.is_some_and(|by| Instant::now() >= by) {
            let next = self.suite_queue.front().map(|e| e.scene_name.clone());
            if let Some(name) = next.filter(|_| self.monitor.is_attached()) {
                self.ask_person_to_close(&name);
            }
            self.suite_close_by = None;
        }
        if self.suite_advance_due && self.active_run.is_none() && !self.input.is_playing() {
            self.suite_advance_due = false;
            self.advance_suite_if_active();
        }
    }

    /// Fully aborts an in-progress suite: clears the remaining queue and
    /// discards whatever scene is currently running, rather than saving
    /// a run the person no longer wants. Distinct from the ordinary Stop
    /// button, which ends only the current scene and — mid-suite — lets
    /// the suite continue to the next one.
    pub fn cancel_suite(&mut self) {
        let what = self
            .suite_kind
            .as_ref()
            .map_or("Suite", SuiteKind::status_label);
        self.end_suite();
        self.drop_setup();
        if self.active_run.is_some() {
            self.stop_benchmark(false);
        }
        self.abandon_relaunch();
        self.notify(
            format!("{what} cancelled.{}", self.settings_come_back()),
            MessageKind::Info,
        );
    }

    /// Advances to the next queued scene, if any — but doesn't start it
    /// blind. If that scene declares a starting checkpoint, this arms the
    /// same confirmation gate a manual Start uses (`checkpoint_confirm_pending`)
    /// instead of replaying its input from wherever the previous scene
    /// left you: between scenes is exactly when you need a moment to
    /// reposition in Kerosene before the next recording plays back.
    pub(super) fn advance_suite_if_active(&mut self) {
        if !self.suite_active {
            return;
        }
        // A sweep pass brings its value along the way an imported scene brings
        // its settings: the layers only read them when they start.
        while let Some((name, (key, value))) = self
            .suite_queue
            .front()
            .and_then(|next| Some((next.scene_name.clone(), next.sweep_setting.clone()?)))
        {
            match self.sweep_picture(&key, &value) {
                Ok(picture) => {
                    self.sweep_pass = Some(picture);
                    break;
                }
                Err(e) => {
                    self.suite_queue.pop_front();
                    self.notify(
                        format!("Sweep pass for \"{name}\" skipped: couldn't set {key} to \"{value}\", {e}."),
                        MessageKind::Warn,
                    );
                }
            }
        }
        // The game is open with settings (or a layer) the next scene can't
        // use. It carries on once the game has closed and they're put back.
        if self.pending_creator_run.is_some()
            && let Some(next) = self.suite_queue.front()
        {
            let name = next.scene_name.clone();
            let fits = self
                .scenes
                .iter()
                .find(|(_, m)| m.name == name)
                .is_none_or(|(_, scene)| self.session_fits(scene));
            if !fits {
                if !self.suite_waiting && self.monitor.is_attached() {
                    self.close_for_next(&name);
                }
                return;
            }
        }
        self.suite_waiting = false;
        self.suite_close_by = None;
        let Some(entry) = self.suite_queue.pop_front() else {
            let kind = self.suite_kind.take();
            self.end_suite();
            // An A/B suite ends with the session's verdict rather than the
            // reference-suite line: compute it from the runs tagged with the
            // session and notify its summary. When the verdict isn't ready
            // instead of pretending a call exists. A run matrix / custom
            // queue ends with its own completion line; a plain reference
            // suite (or no kind recorded) falls back to the reference line.
            match kind {
                Some(SuiteKind::AbTest(test_id)) => self.notify_ab_suite_verdict(&test_id),
                Some(SuiteKind::Matrix) => self.notify(
                    "Run matrix complete — every pass recorded in History.",
                    MessageKind::Info,
                ),
                Some(SuiteKind::Custom) => self.notify(
                    "Run queue complete — every queued run recorded in History.",
                    MessageKind::Info,
                ),
                Some(SuiteKind::Sweep(key)) => self.notify(
                    format!(
                        "Settings sweep complete — every \"{key}\" value recorded in History.{}",
                        self.settings_come_back()
                    ),
                    MessageKind::Info,
                ),
                Some(SuiteKind::WeatherSettingsMatrix(key)) => self.notify(
                    format!(
                        "Weather × \"{key}\" matrix complete — every weather/value pass recorded in History.{}",
                        self.settings_come_back()
                    ),
                    MessageKind::Info,
                ),
                Some(SuiteKind::Reference) | None => self.notify(
                    "Reference suite complete — all reference scenes recorded in History.",
                    MessageKind::Info,
                ),
            }
            return;
        };
        let name = entry.scene_name.clone();
        // Resolve the name to the current index (the list may have re-sorted
        // since the suite was queued). If the scene was deleted mid-suite,
        // skip it and try the next one.
        let Some(i) = self.scenes.iter().position(|(_, m)| m.name == name) else {
            self.notify(
                format!("Scene \"{name}\" was deleted mid-suite — skipping."),
                MessageKind::Warn,
            );
            self.advance_suite_if_active(); // recurse to try the next scene
            return;
        };
        self.selected_scene = Some(i);
        // Reset the staged weather for every entry; the weather branch below
        // re-stages it when this entry actually carries one. Without this, a
        // skipped weather pass (deleted scene / can't-apply) would leave a
        // stale value for `start_benchmark` to pick up on an unrelated later
        // pass.
        self.pending_matrix_weather = None;

        // A matrix entry carries a weather override: apply it (frozen) through
        // the checkpoint path before the run, so each pass runs under its own
        // conditions. The weather is applied as part of the scene-state replay
        // (which teleports to the captured position), so it needs the companion
        // plugin folder AND a captured scene state — without either the
        // conditions can't be set, so skip the entry rather than run it
        // unvaried and mislabel the run.
        if let Some(weather) = entry.weather.as_deref() {
            // Stage the weather for `start_benchmark` to stamp onto the
            // `ActiveRun` (and from there the `RunRecord`) once this pass
            // actually starts — the same hand-off `active_ab` does for
            // `ab_test_id`/`arm_id`, just staged here since the checkpoint
            // apply/teleport below happens before Start is called.
            self.pending_matrix_weather = Some(weather.to_string());
            let has_state = self
                .scenes
                .get(i)
                .is_some_and(|(_, m)| m.scene_state.is_some());
            let missing = if self.config.vicehook_plugin_dir.is_none() {
                Some(crate::plugin_install::needs_plugin(
                    &format!("Skipped a weather run of \"{name}\": changing the weather"),
                    crate::plugin_install::VICEBENCH_PLUGIN,
                ))
            } else if !has_state {
                Some(format!(
                    "Skipped a weather run of \"{name}\": the scene was saved without where it starts."
                ))
            } else {
                None
            };
            if let Some(why) = missing {
                self.notify(why, MessageKind::Warn);
                self.advance_suite_if_active(); // recurse to try the next pass
                return;
            }
        }
        let apply = self.begin_start(entry.weather.as_deref());
        self.stash_setup(apply);
        if !self.checkpoint_confirm_pending {
            self.fail_suite_if_start_failed();
        }
    }

    /// Call right after a Start that might be mid-suite — clears the
    /// queue if it didn't actually produce a run, so a suite doesn't spin
    /// through its remaining scenes pointlessly after e.g. the game
    /// process disappeared partway through.
    pub fn fail_suite_if_start_failed(&mut self) {
        // A start that has to launch the game first is on its way, not failed.
        if self.suite_active && self.active_run.is_none() && !self.relaunching() {
            self.end_suite();
        }
    }

    /// The completion line for an A/B suite: computes the session's verdict
    /// from the runs tagged with it and notifies its summary. Ready means no
    /// delta is still `InsufficientData` (every arm has enough runs for a
    /// noise-band call); otherwise the notify says how many runs are still
    /// missing. A missing/corrupt session falls back to a plain completion
    /// line — the runs are saved either way.
    ///
    /// Arm-aware progression: when arms are still short and the active tag
    /// points at this session, the tag moves to the first arm (declaration
    /// order) that needs runs, so the next "Run N×" click is already tagged
    /// with the right option — between arms the user only changes the
    /// environment and restarts the game. A cleared tag or another session's
    /// tag is left alone.
    fn notify_ab_suite_verdict(&mut self, test_id: &str) {
        let test = match self.ab_store.load_result(test_id) {
            Ok(Some(test)) => test,
            Ok(None) => {
                self.notify(
                    format!("A/B suite complete — session {test_id} no longer exists; the runs are saved in History."),
                    MessageKind::Warn,
                );
                return;
            }
            Err(e) => {
                self.notify(
                    format!("A/B suite complete — couldn't read the session ({e:#}); the runs are saved in History."),
                    MessageKind::Warn,
                );
                return;
            }
        };
        let verdict = crate::ab_test::compute_verdict(&test, &self.history);
        if verdict
            .deltas
            .iter()
            .any(|d| d.call == crate::ab_test::VerdictCall::InsufficientData)
        {
            let short: Vec<&crate::ab_test::ArmSummary> = verdict
                .arms
                .iter()
                .filter(|a| a.below_repetitions)
                .collect();
            let missing: Vec<String> = short
                .iter()
                .map(|a| format!("{} ({}/{})", a.label, a.run_count, test.repetitions))
                .collect();
            // Move the active tag to the first arm still short of runs, so the
            // user's next "Run N×" click is already tagged with the right
            // option. Only when the tag points at THIS session — a cleared tag
            // or another session's tag is left alone.
            let mut guidance = String::new();
            if let Some(ab) = self.active_ab.as_mut().filter(|ab| ab.test_id == test.id)
                && let Some(first) = short.first()
            {
                let moved = ab.arm_id != first.arm_id;
                ab.arm_id = first.arm_id.clone();
                guidance = if moved {
                    format!(
                        " Next option tagged: {} — change the environment, restart the game, and Run N× again.",
                        first.label
                    )
                } else {
                    format!(
                        " Option {} stays tagged — finish its runs with Run N×.",
                        first.label
                    )
                };
            }
            self.notify(
                format!(
                    "A/B suite complete — not enough runs for a call yet ({}). The verdict will fill in as you collect the rest.{guidance}",
                    missing.join(", ")
                ),
                MessageKind::Warn,
            );
            return;
        }
        self.notify(verdict.summary, MessageKind::Info);
    }

    /// Where a bundled reference-scene pack would live, if it exists: next
    /// to the running exe (the convention for a packaged release — see
    /// `reference_scenes_dir_abs`) or, for anyone running straight from a
    /// repo checkout via `cargo run`, `reference-scenes` at the repo root
    /// pointed to by the layer's folder in App settings. The exe-relative
    /// one wins if both happen to exist. Falls back to the exe-relative
    /// path when neither exists, so the install call reports "no pack"
    /// rather than guessing. Shared by `commands::install_reference_pack_inner`
    /// and the suite's auto-install (see `queue_reference_suite_inner`).
    pub fn reference_pack_dir(&self) -> PathBuf {
        let exe_relative = self.config.reference_scenes_dir_abs();
        let repo_relative = self
            .config
            .active_root()
            .map(|root| root.join(&self.config.reference_scenes_dir));
        if exe_relative.is_dir() {
            exe_relative
        } else if let Some(repo_dir) = repo_relative.filter(|d| d.is_dir()) {
            repo_dir
        } else {
            exe_relative
        }
    }

    /// Where a bundled route pack would live, if it exists — the same
    /// exe-relative-first / repo-relative-fallback resolution as
    /// [`Self::reference_pack_dir`], for the route files in `route-pack/`
    /// (see `route-pack/README.md`). Falls back to the exe-relative path when
    /// neither exists, so the install call reports "no pack" rather than
    /// guessing. Shared by `commands::install_route_pack_inner`.
    pub fn route_pack_dir(&self) -> PathBuf {
        let exe_relative = self.config.route_pack_dir_abs();
        let repo_relative = self
            .config
            .active_root()
            .map(|root| root.join(&self.config.route_pack_dir));
        if exe_relative.is_dir() {
            exe_relative
        } else if let Some(repo_dir) = repo_relative.filter(|d| d.is_dir()) {
            repo_dir
        } else {
            exe_relative
        }
    }

    /// Applies the outcome of a `scene_templates::install_reference_pack`
    /// call (the file copy itself runs UNLOCKED — see
    /// `commands::install_reference_pack_inner`): refreshes the scene list
    /// when something was installed, and notifies the outcome either way.
    /// Split out of the former `install_reference_pack` so the file I/O can
    /// run off the lock, the same split `queue_reference_suite_inner`'s
    /// auto-install already uses.
    pub fn apply_reference_pack_install(&mut self, result: anyhow::Result<(usize, Vec<String>)>) {
        match result {
            Ok((0, skipped)) if skipped.is_empty() => {
                self.notify(
                    "No reference scenes are bundled with this build yet — see reference-scenes/README.md to add some.",
                    MessageKind::Info,
                );
            }
            Ok((installed, skipped)) => {
                self.scenes = input_macro::Macro::list(&self.config.scenes_dir_abs());
                let msg = if skipped.is_empty() {
                    format!("Installed {installed} reference scene(s).")
                } else {
                    format!(
                        "Installed {installed} reference scene(s); kept your own version of: {}.",
                        skipped.join(", ")
                    )
                };
                self.notify(msg, MessageKind::Info);
            }
            Err(e) => self.notify(
                format!("Couldn't install the reference scene pack: {e:#}"),
                MessageKind::Error,
            ),
        }
    }

    /// Applies the outcome of a `route_pack::install_route_pack` call (the file
    /// copy itself runs UNLOCKED — see `commands::install_route_pack_inner`):
    /// refreshes the scene list when something was installed, and notifies the
    /// outcome either way. Mirrors [`Self::apply_reference_pack_install`], but
    /// the wording is about routes (paths for the closed-loop drive), not
    /// reference benchmark scenes.
    pub fn apply_route_pack_install(&mut self, result: anyhow::Result<(usize, Vec<String>)>) {
        match result {
            Ok((0, skipped)) if skipped.is_empty() => {
                self.notify(
                    "No routes are bundled with this build yet — see route-pack/README.md to add some.",
                    MessageKind::Info,
                );
            }
            Ok((installed, skipped)) => {
                self.scenes = input_macro::Macro::list(&self.config.scenes_dir_abs());
                let msg = if skipped.is_empty() {
                    format!("Installed {installed} route(s).")
                } else {
                    format!(
                        "Installed {installed} route(s); kept your own version of: {}.",
                        skipped.join(", ")
                    )
                };
                self.notify(msg, MessageKind::Info);
            }
            Err(e) => self.notify(
                format!("Couldn't install the route pack: {e:#}"),
                MessageKind::Error,
            ),
        }
    }
}
