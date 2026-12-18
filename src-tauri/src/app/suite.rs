use super::*;

use crate::input_macro;

impl App {
    /// Starts all three `scene_templates::SCENE_TEMPLATES` scenes back to
    /// back, by exact saved name, as one tracked suite — so a full
    /// standardized performance profile is a single click instead of
    /// three manual Start/wait/Start cycles. Does nothing (and says why)
    /// if any of the three hasn't been recorded yet. The
    /// `queue_reference_suite` command gates this at QUEUE time (it refuses
    /// mid-run/mid-preview, since the advance path bypasses the Start gate);
    /// between scenes the suite still advances normally.
    pub fn queue_reference_suite(&mut self) {
        let mut queue = std::collections::VecDeque::new();
        for tpl in crate::scene_templates::SCENE_TEMPLATES {
            // Check that the scene exists, but queue the name (not the index)
            // so the queue survives a refresh_scenes re-sort.
            if !self.scenes.iter().any(|(_, m)| m.name == tpl.name) {
                self.notify(
                    format!(
                        "Can't start the reference suite — no saved scene named \"{}\" yet.",
                        tpl.name
                    ),
                    MessageKind::Warn,
                );
                return;
            }
            queue.push_back(tpl.name.to_string());
        }
        self.suite_queue = queue;
        self.suite_active = true;
        self.advance_suite_if_active();
    }

    /// Fully aborts an in-progress suite: clears the remaining queue and
    /// discards whatever scene is currently running, rather than saving
    /// a run the person no longer wants. Distinct from the ordinary Stop
    /// button, which ends only the current scene and — mid-suite — lets
    /// the suite continue to the next one.
    pub fn cancel_suite(&mut self) {
        self.suite_queue.clear();
        self.suite_active = false;
        self.checkpoint_confirm_pending = false;
        self.checkpoint_settle_until = None;
        if self.active_run.is_some() {
            self.stop_benchmark(false);
        }
        self.notify("Reference suite cancelled.", MessageKind::Info);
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
        let Some(name) = self.suite_queue.pop_front() else {
            self.suite_active = false;
            self.notify(
                "Reference suite complete — all three scenes recorded in History.",
                MessageKind::Info,
            );
            return;
        };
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
        let needs_checkpoint = self
            .scenes
            .get(i)
            .is_some_and(|(_, m)| !m.starting_checkpoint.trim().is_empty());
        if needs_checkpoint {
            // Split path (B-1): arm the gate and stash the plugin I/O as a
            // plan; the telemetry thread applies it with the lock released.
            let apply = self.checkpoint_prepare();
            // Mark the upcoming unlocked teleport as in-flight right away —
            // same guard the manual Start path sets under its own lock — so a
            // Confirm landing during the stash window (before the telemetry
            // thread picks the plan up) is refused instead of starting a
            // benchmark the teleport would then corrupt mid-run.
            if let Some(apply) = &apply {
                self.mark_checkpoint_apply_in_flight(apply.epoch);
            }
            self.pending_checkpoint_apply = apply;
            return;
        }
        self.start_benchmark();
        self.fail_suite_if_start_failed();
    }

    /// Call right after a Start that might be mid-suite — clears the
    /// queue if it didn't actually produce a run, so a suite doesn't spin
    /// through its remaining scenes pointlessly after e.g. the game
    /// process disappeared partway through.
    pub fn fail_suite_if_start_failed(&mut self) {
        if self.suite_active && self.active_run.is_none() {
            self.suite_queue.clear();
            self.suite_active = false;
        }
    }

    /// Copies any bundled reference scenes (see
    /// `reference-scenes/README.md`) into the user's own scenes folder,
    /// alongside whatever they've already recorded themselves — the two
    /// are meant to coexist, not replace one another.
    pub fn install_reference_pack(&mut self) {
        // Two places a bundled pack could live: next to the running exe
        // (the convention for a packaged release — see
        // `reference_scenes_dir_abs`) or, for anyone running straight
        // from a repo checkout via `cargo run`, `reference-scenes` at
        // the repo root pointed to by the layer's folder in App settings.
        // The exe-relative one wins if both happen to exist.
        let exe_relative = self.config.reference_scenes_dir_abs();
        let repo_relative = self
            .config
            .active_root()
            .map(|root| root.join(&self.config.reference_scenes_dir));
        let pack_dir = if exe_relative.is_dir() {
            exe_relative
        } else if let Some(repo_dir) = repo_relative.filter(|d| d.is_dir()) {
            repo_dir
        } else {
            exe_relative
        };
        match crate::scene_templates::install_reference_pack(
            &pack_dir,
            &self.config.scenes_dir_abs(),
        ) {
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
}
