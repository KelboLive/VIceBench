//! The cache-refresh half of `App`: the message slot and the scene/history/
//! A-B-test/watch/game-scan refreshes, split out of `app.rs` so the
//! god-struct's `impl App` is one file per concern.

use super::*;

impl App {
    pub fn notify(&mut self, text: impl Into<String>, kind: MessageKind) {
        let text = text.into();
        // Every non-Info message also lands in the error log: the toast is
        // ephemeral (the telemetry thread expires the slot after a few
        // seconds), the log is durable. Info confirmations are not logged —
        // only things that went wrong or are degraded.
        match kind {
            MessageKind::Warn => {
                crate::error_log::record_said(crate::error_log::LogLevel::Warn, "app", &text);
            }
            MessageKind::Error => {
                crate::error_log::record_said(crate::error_log::LogLevel::Error, "app", &text);
            }
            MessageKind::Info => {}
        }
        self.message = Some((text, kind, Instant::now()));
    }

    /// Stamps a just-stopped recording with the currently selected
    /// template's name/category/requires and its reference-scene flag, if one
    /// is selected — called right after both `stop_recording()` paths (manual
    /// button and hotkey) produce a `pending_macro`. Everything it sets stays
    /// editable before the scene is actually saved; the flag is what lets the
    /// reference suite run the scene even if its name is edited afterwards.
    pub fn apply_selected_template(&mut self) {
        let Some(template) = self
            .selected_template
            .and_then(|i| crate::scene_templates::SCENE_TEMPLATES.get(i))
        else {
            return;
        };
        // Only stamp the name when the user hasn't typed one — a name entered
        // before stopping is the user's, and must not be clobbered by the
        // template's. (Category/requires are still stamped; those aren't
        // user-typed fields.)
        if self.recording_name.trim().is_empty() {
            self.recording_name = template.name.to_string();
        }
        if let Some(pending) = &mut self.pending_macro {
            pending.category = template.category.to_string();
            pending.requires_mods = template.requires.iter().map(|s| s.to_string()).collect();
            // Marking the pending scene a reference scene here is what lets the
            // suite run it even if the name gets edited before saving (the flag
            // rides through `save_scene_inner`, which only rewrites
            // name/category/checkpoint/requires). See `Macro::reference`.
            pending.reference = true;
        }
    }

    pub fn refresh_scenes(&mut self) {
        self.scenes = input_macro::Macro::list(&self.config.scenes_dir_abs());
    }

    /// [`Self::refresh_scenes`] plus selection repair: the list is ordered
    /// newest-first, so a newly saved/imported scene lands at the top and
    /// shifts every existing index down by one — a stale `selected_scene`
    /// would silently point at a DIFFERENT scene. Re-resolve the selection by
    /// file path (which save/import leave untouched for existing scenes) so
    /// the highlight stays on the same scene. Use this wherever the refresh
    /// can ADD scenes; use plain [`Self::refresh_scenes`] where the set can
    /// only shrink or reorder in place (delete repairs its own selection,
    /// rename keeps the index valid because `created_at` doesn't move).
    pub fn refresh_scenes_preserving_selection(&mut self) {
        self.publish_scenes(input_macro::Macro::list(&self.config.scenes_dir_abs()));
    }

    /// The same with a list that was read off the lock.
    pub fn publish_scenes(&mut self, scenes: Vec<(PathBuf, input_macro::Macro)>) {
        let selected = self
            .selected_scene
            .and_then(|i| self.scenes.get(i).map(|(p, _)| p.clone()));
        self.scenes = scenes;
        self.selected_scene =
            selected.and_then(|p| self.scenes.iter().position(|(sp, _)| sp == &p));
    }

    /// Takes one scene that was just saved into the list. The others stay as they
    /// are: a recording is megabytes, and reading them all again takes a while.
    /// The selection stays on its scene, as in
    /// [`Self::refresh_scenes_preserving_selection`].
    pub fn scene_saved(&mut self, path: PathBuf) {
        let Ok(scene) = input_macro::Macro::load(&path) else {
            return self.refresh_scenes_preserving_selection();
        };
        let selected = self
            .selected_scene
            .and_then(|i| self.scenes.get(i).map(|(at, _)| at.clone()));
        let scenes = &mut self.scenes;
        let same = |a: &PathBuf| a.as_os_str().eq_ignore_ascii_case(&path);
        match scenes.iter().position(|(at, _)| same(at)) {
            Some(i) => scenes[i].1 = scene,
            None => scenes.push((path, scene)),
        }
        input_macro::Macro::newest_first(scenes);
        self.selected_scene =
            selected.and_then(|at| self.scenes.iter().position(|(other, _)| *other == at));
    }

    /// Where runs, tests and watches are kept: all in the output folder.
    pub fn open_stores(&mut self) {
        let dir = self.config.output_dir_abs();
        self.ab_store = AbTestStore::new(dir.join("ab-tests"));
        self.watch_store = WatchStore::new(dir.join("watches"));
        self.run_store = RunStore::new(dir);
    }

    pub fn refresh_history(&mut self) {
        let (records, failed) = self.run_store.list_with_failures();
        self.publish_history(records, failed);
    }

    /// Re-reads the `ab-tests` folder and replaces the cached `ab_tests`/
    /// `ab_tests_unreadable` — call after anything that adds or removes an
    /// A/B session (`create_ab_test_inner`, `delete_ab_test_inner`). Nothing
    /// else changes the on-disk set, so no other command needs to call this.
    pub fn refresh_ab_tests(&mut self) {
        let (tests, failed) = self.ab_store.list_with_failures();
        self.ab_tests = tests;
        self.ab_tests_unreadable = failed;
    }

    /// Re-reads the `watches` folder and replaces the cached `watches`/
    /// `watches_unreadable` — call after anything that adds or removes a
    /// watch (`set_baseline_inner`, `delete_baseline_inner`). Nothing else
    /// changes the on-disk set, so no other command needs to call this.
    pub fn refresh_watches(&mut self) {
        let (watches, failed) = self.watch_store.list_with_failures();
        self.watches = watches;
        self.watches_unreadable = failed;
    }

    /// Re-runs the bounded game scan and replaces the cached result — call
    /// after anything that changes the layer in effect or its roots (a runner
    /// pick, a settings save), so the onboarding "game found" step stays
    /// truthful. This is the cache-only half of [`crate::game_scan::scan`]:
    /// it does NOT write newly-found roots back into the config (that is the
    /// startup [`crate::game_scan::startup_scan`]'s job), so a root the person
    /// deliberately cleared is never silently re-filled behind their back.
    /// Bounded probing only — never called on the telemetry tick.
    pub fn refresh_game_scan(&mut self) {
        self.game_scan = game_scan::scan(&self.config);
    }

    /// Points everything that depends on the layer in effect at it: the program
    /// to watch, how its window title reads, and the settings file, whose
    /// contents [`Self::follow_settings_file`] picks up.
    pub fn follow_layer(&mut self) {
        let was = self.config.target_exe.clone();
        self.config.sync_target_exe_to_runner();
        if self.config.target_exe != was {
            self.monitor.set_exe_name(self.config.target_exe.clone());
        }
        if let Some(layer) = self.config.active_runner() {
            self.monitor.set_caption_marker(layer.caption_marker());
        }
        self.settings_path = self.config.resolve_settings_ini_path();
        self.refresh_game_scan();
        crate::plugin_install::follow_layer(self);
    }

    pub fn set_history(&mut self, records: Vec<RunRecord>) {
        self.history = Arc::new(records);
        self.history_rev += 1;
    }

    /// Publish a history snapshot that was read from disk. Split out of
    /// [`Self::refresh_history`] so a caller that does the rescan OFF the
    /// shared-state lock — e.g. `delete_run_inner`, whose rescan is
    /// O(every saved run) and grows unboundedly — can re-lock only to assign,
    /// instead of holding the lock across the whole read.
    pub fn publish_history(&mut self, records: Vec<RunRecord>, failed: usize) {
        self.set_history(records);
        if failed > 0 {
            self.notify(
                format!(
                    "{failed} saved run(s) couldn't be read (a corrupt run.json) and are missing from History."
                ),
                MessageKind::Warn,
            );
        }
    }
}
