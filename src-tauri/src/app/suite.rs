use super::*;

use crate::input_macro;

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

    /// Queues a settings sweep — the selected scene replayed once per value
    /// of one `Now`/`Reset` setting — as one tracked suite. Each entry
    /// carries the setting's key and that pass's value, applied live
    /// (through the same path the Game Settings UI uses for an immediate
    /// change — see [`Self::apply_sweep_setting`]) right before the run
    /// starts; unlike the run matrix there is no checkpoint/teleport step,
    /// since a sweep varies a setting, not a game-world position.
    ///
    /// `values` comes pre-validated by the caller (the `queue_settings_sweep`
    /// command), which has already gated on busy/suite-active/checkpoint-in-
    /// flight, confirmed the scene exists, and confirmed the setting key
    /// exists in the registry and is `Now`/`Reset` (never `Start`), like the
    /// run matrix's own command-side gates. An empty `values` is a no-op that
    /// says why, mirroring [`Self::queue_matrix_suite`].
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
    /// carries both: the setting's value is applied live (same as
    /// [`Self::queue_settings_sweep`]) and the weather is applied frozen
    /// through the checkpoint path (same as [`Self::queue_matrix_suite`]) —
    /// `advance_suite_if_active` already applies a sweep value before a
    /// weather override for any entry carrying both, so no new apply logic is
    /// needed here, just an entry that carries both.
    ///
    /// `entries` comes from
    /// [`crate::run_matrix::generate_weather_settings_matrix`]; an empty
    /// matrix is a no-op that says why, mirroring [`Self::queue_matrix_suite`]
    /// and [`Self::queue_settings_sweep`]. The caller (the
    /// `queue_weather_settings_matrix` command) has already gated on
    /// busy/active-suite/checkpoint-in-flight, a plugin folder and a captured
    /// scene state (needed for weather), a configured runner, and the setting
    /// key being `Now`/`Reset` with every value one of its choices (needed for
    /// the live apply) — the same gates `queue_matrix_suite_inner` and
    /// `queue_settings_sweep_inner` each check on their own axis.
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

    /// Applies one sweep pass's setting value live — the same path the Game
    /// Settings UI uses for an immediate change
    /// ([`crate::commands::set_setting_pending_inner`] +
    /// [`crate::commands::save_settings_inner`]): stage the token in the
    /// pending map and write it to settings.ini. Refuses (rather than
    /// silently skipping) a key the registry doesn't know, a token that
    /// isn't one of its choices, or a `Start`-only setting — the queue
    /// command already checked these at QUEUE time, so a refusal here means
    /// something changed (a registry override, say) between queueing and
    /// this pass running.
    fn apply_sweep_setting(&mut self, key: &str, token: &str) -> Result<(), String> {
        let runner = self
            .config
            .active_runner()
            .ok_or_else(|| "no runner configured".to_string())?;
        let path = self
            .settings_path
            .clone()
            .ok_or_else(|| "no settings.ini found".to_string())?;
        let settings = settings_ini::ini_settings(runner);
        let setting = settings
            .iter()
            .find(|s| s.key == key)
            .ok_or_else(|| format!("\"{key}\" isn't a setting this layer ships"))?;
        if !matches!(
            setting.when,
            settings_ini::When::Now | settings_ini::When::Reset
        ) {
            return Err(format!(
                "\"{key}\" needs a relaunch to apply — not a valid sweep setting"
            ));
        }
        if !setting.choices.iter().any(|c| c.text == token) {
            return Err(format!("\"{token}\" isn't one of {key}'s choices"));
        }
        // From what's saved, not from what's being edited: changes nobody has
        // saved yet stay where they are.
        let mut values = self.settings_values.clone();
        let original = values.insert(key.to_string(), token.to_string());
        settings_ini::save(runner, &path, &values).map_err(|e| format!("{e:#}"))?;
        self.sweep_original
            .get_or_insert_with(|| (key.to_string(), original));
        self.settings_values = values;
        self.settings_pending
            .insert(key.to_string(), token.to_string());
        Ok(())
    }

    /// Every way a suite can end goes through here. Puts back the setting a
    /// sweep was changing.
    fn end_suite(&mut self) {
        self.suite_queue.clear();
        self.suite_active = false;
        self.suite_total = 0;
        self.suite_kind = None;
        self.suite_waiting = false;
        self.suite_advance_due = false;
        self.pending_matrix_weather = None;
        let Some((key, original)) = self.sweep_original.take() else {
            return;
        };
        for values in [&mut self.settings_values, &mut self.settings_pending] {
            match &original {
                Some(value) => values.insert(key.clone(), value.clone()),
                None => values.remove(&key),
            };
        }
        let (Some(runner), Some(path)) = (self.config.active_runner(), &self.settings_path) else {
            return;
        };
        if let Err(e) = settings_ini::save(runner, path, &self.settings_values) {
            self.notify(
                format!("Couldn't put {key} back to what it was before the sweep: {e:#}"),
                MessageKind::Error,
            );
        }
    }

    /// [`Self::advance_suite_if_active`] once the last scene's replay has let
    /// go of the keys.
    pub(super) fn advance_suite_if_due(&mut self) {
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
        self.notify(format!("{what} cancelled."), MessageKind::Info);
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
                    self.suite_waiting = true;
                    self.notify(
                        format!("Close the game: \"{name}\" is next and needs different settings. The rest runs by itself."),
                        MessageKind::Warn,
                    );
                }
                return;
            }
        }
        self.suite_waiting = false;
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
                    format!("Settings sweep complete — every \"{key}\" value recorded in History."),
                    MessageKind::Info,
                ),
                Some(SuiteKind::WeatherSettingsMatrix(key)) => self.notify(
                    format!(
                        "Weather × \"{key}\" matrix complete — every weather/value pass recorded in History."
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

        // A sweep entry carries a (setting key, value) pair: apply it live,
        // right now, with no checkpoint/teleport step — a sweep varies a
        // setting, not a game-world position. A failure here (the setting
        // vanished from the registry, the token stopped being valid) skips
        // just this pass rather than aborting the whole sweep, the same way
        // a deleted scene is skipped above.
        if let Some((key, value)) = entry.sweep_setting.clone()
            && let Err(e) = self.apply_sweep_setting(&key, &value)
        {
            self.notify(
                format!(
                    "Sweep pass for \"{name}\" skipped — couldn't apply {key}=\"{value}\": {e}"
                ),
                MessageKind::Warn,
            );
            self.advance_suite_if_active(); // recurse to try the next pass
            return;
        }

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
            let can_apply = self.config.vicehook_plugin_dir.is_some()
                && self
                    .scenes
                    .get(i)
                    .is_some_and(|(_, m)| m.scene_state.is_some());
            if !can_apply {
                self.notify(
                    format!(
                        "Matrix pass for \"{name}\" skipped — needs the companion plugin and a captured scene state to apply \"{weather}\"."
                    ),
                    MessageKind::Warn,
                );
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
