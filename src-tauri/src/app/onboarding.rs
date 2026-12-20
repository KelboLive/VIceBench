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
            .unwrap_or("'coming soon'");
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
            },
            OnboardingStep {
                label: format!("Point VIceBench at your {layer} folder"),
                done: self.config.active_root().is_some(),
                tab: "app",
            },
            OnboardingStep {
                label: "Install both companion plugins".to_string(),
                done: self.config.vicehook_plugin_dir.is_some()
                    && self.config.kerosene_addon_dir.is_some(),
                tab: "app",
            },
            OnboardingStep {
                label: "Record or install the first scene".to_string(),
                done: !self.scenes.is_empty(),
                tab: "scenes",
            },
            OnboardingStep {
                label: "Run the first benchmark".to_string(),
                done: !self.history.is_empty(),
                tab: "dashboard",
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
    /// cleared). Called by the telemetry thread each tick.
    pub fn onboarding_tick(&mut self) {
        if !self.config.onboarding_dismissed && self.onboarding_steps().iter().all(|s| s.done) {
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
}
