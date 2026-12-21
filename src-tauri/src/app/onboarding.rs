use super::*;

impl App {
    /// The steps, each with its done-flag and the tab id a click should jump
    /// to, in the order the user meets them: the startup scan confirms the game
    /// folder first (a prerequisite for the plugin install, which needs the
    /// folder found), then the two manual App-settings steps, then the scene and
    /// the benchmark. The plugin step is done once BOTH companion plugins are
    /// installed (the dirs are set on successful install in
    /// `commands/settings.rs`) — checkpoint auto-apply needs the vicehook
    /// plugin, vehicle capture/spawn needs the Kerosene addon. The game step
    /// reads the cached startup scan ([`App::game_scan`]) plus the live monitor
    /// attach — both cheap field reads, so the 20 Hz telemetry tick never does
    /// filesystem probing here.
    pub fn onboarding_steps(&self) -> Vec<OnboardingStep> {
        let layer = self
            .config
            .active_runner()
            .map(|r| r.display_name())
            .unwrap_or("the game");
        // The App-settings deep-link the two folder steps land on: the Paths
        // card, with the layer in effect's folder row when one is known —
        // `None` (card-only) when none is, the same fallback the SetupHint's
        // jump uses. The frontend maps the runner id to its focus row via
        // `layerRow`, so built-ins land on their dedicated rows and runtime
        // layers on their `layer:<id>` row.
        let folder_row: Option<&'static str> =
            self.config.active_runner().map(|r| r.descriptor().id);
        let folder_focus = || {
            Some(StepFocus {
                card: "paths",
                row: folder_row,
            })
        };
        vec![
            OnboardingStep {
                // Done once the bounded scan has located the game exe on disk
                // (cached at startup / refreshed on a runner pick or save), or
                // the game process is running right now. For the two larp
                // layers the scan's hit IS the layer root, so this collapses
                // into "layer root found" for them. First in the list because
                // the plugin install below needs the folder found.
                label: "Find the game folder".to_string(),
                done: self.game_scan.is_some() || self.monitor.is_attached(),
                tab: "app",
                focus: folder_focus(),
            },
            OnboardingStep {
                label: format!("Point VIceBench at your {layer} folder"),
                done: self.config.active_root().is_some(),
                tab: "app",
                focus: folder_focus(),
            },
            OnboardingStep {
                label: "Install both companion plugins".to_string(),
                done: self.config.vicehook_plugin_dir.is_some()
                    && self.config.kerosene_addon_dir.is_some(),
                tab: "app",
                // Card-only: the plugins card has no per-plugin focus rows the
                // step needs (both installs are one click away).
                focus: Some(StepFocus {
                    card: "plugins",
                    row: None,
                }),
            },
            OnboardingStep {
                label: "Record or install the first scene".to_string(),
                done: !self.scenes.is_empty(),
                tab: "scenes",
                // Whole-tab destination — no card deep-link.
                focus: None,
            },
            OnboardingStep {
                label: "Run the first benchmark".to_string(),
                done: !self.history.is_empty(),
                tab: "dashboard",
                focus: None,
            },
        ]
    }

    /// Whether the banner has anything to show — the frontend checks this
    /// first so it never renders an empty strip once setup is done.
    pub fn onboarding_visible(&self) -> bool {
        !self.config.onboarding_dismissed
    }

    /// The tab the banner's "Next step" should jump to: the first
    /// unfinished step, if any.
    pub fn onboarding_next_tab(&self) -> Option<&'static str> {
        self.onboarding_steps()
            .iter()
            .find(|s| !s.done)
            .map(|s| s.tab)
    }

    /// Locks in a permanent dismissal the moment all steps are done, so the
    /// banner never flickers back on later (e.g. if history were ever
    /// cleared). Called by the telemetry thread each tick. Suppressed once
    /// [`Self::reopen_onboarding`] has brought the banner back this session —
    /// the person who asked for it keeps it until they ✕ it again, instead of
    /// it flashing back on and off every tick while all steps are done.
    pub fn onboarding_tick(&mut self) {
        if !self.config.onboarding_dismissed
            && !self.onboarding_reopened
            && self.onboarding_steps().iter().all(|s| s.done)
        {
            self.config.onboarding_dismissed = true;
            if let Err(e) = self.config.save() {
                self.notify(e, MessageKind::Error);
            }
        }
    }

    /// The banner's ✕: hide it for good.
    pub fn dismiss_onboarding(&mut self) {
        self.config.onboarding_dismissed = true;
        if let Err(e) = self.config.save() {
            self.notify(e, MessageKind::Error);
        }
    }

    /// The re-open affordance: undo a dismissal so the banner comes back.
    /// Mirrors [`Self::dismiss_onboarding`], plus the runtime-only
    /// `onboarding_reopened` flag that keeps the tick from re-hiding it
    /// immediately while all steps are done (see [`Self::onboarding_tick`]).
    pub fn reopen_onboarding(&mut self) {
        self.config.onboarding_dismissed = false;
        self.onboarding_reopened = true;
        if let Err(e) = self.config.save() {
            self.notify(e, MessageKind::Error);
        }
    }
}
