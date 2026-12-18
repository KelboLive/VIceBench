use super::*;

impl App {
    /// The three steps, each with its done-flag and the tab id a click
    /// should jump to.
    pub fn onboarding_steps(&self) -> Vec<OnboardingStep> {
        let layer = self
            .config
            .active_runner()
            .map(|r| r.display_name())
            .unwrap_or("'coming soon'");
        vec![
            OnboardingStep {
                label: format!("Point VIceBench at your {layer} folder"),
                done: self.config.active_root().is_some(),
                tab: "app",
            },
            OnboardingStep {
                label: "Record or install a scene".to_string(),
                done: !self.scenes.is_empty(),
                tab: "scenes",
            },
            OnboardingStep {
                label: "Run a benchmark".to_string(),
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

    /// Locks in a permanent dismissal the moment all three steps are done,
    /// so the banner never flickers back on later (e.g. if history were
    /// ever cleared). Called by the telemetry thread each tick.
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
