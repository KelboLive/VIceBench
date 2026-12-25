//! The keys VIceBench listens for while another window has the focus.
//!
//! What's heard here is kept out of recordings: a key that stands for something
//! isn't part of the scene, neither going down nor coming up again.

use std::{
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use rdev::{EventType, Key};

use super::codec::{key_from_name, key_name};
use crate::app_config::AppConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hotkey {
    /// Starts and stops recording.
    Record,
    /// Opens the in-game menu. The plugin listens for it itself; here it only
    /// stops a recording, so the menu's own keys can't get in after it.
    GameMenu,
    /// Shows and hides the overlay window.
    Overlay,
    /// Adds a stop to the camera route.
    AddStop,
    UndoStop,
    /// Makes the way to the last stop take longer, or shorter.
    LongerLeg,
    ShorterLeg,
    /// The overlay's camera tile, small or with everything.
    OverlayDetail,
}

impl Hotkey {
    /// In the order they're asked: of two on one key, the first has it.
    pub const ALL: [Self; 8] = [
        Self::Record,
        Self::GameMenu,
        Self::Overlay,
        Self::AddStop,
        Self::UndoStop,
        Self::LongerLeg,
        Self::ShorterLeg,
        Self::OverlayDetail,
    ];

    fn what(self) -> &'static str {
        match self {
            Self::Record => "recording hotkey",
            Self::GameMenu => "in-game menu key",
            Self::Overlay => "HUD hotkey",
            Self::AddStop => "camera-waypoint hotkey",
            Self::UndoStop => "undo-waypoint hotkey",
            Self::LongerLeg => "leg-increase hotkey",
            Self::ShorterLeg => "leg-decrease hotkey",
            Self::OverlayDetail => "overlay-detail hotkey",
        }
    }

    /// The key picked for it in the app's settings.
    fn picked(self, config: &AppConfig) -> Option<&str> {
        match self {
            Self::Record => &config.recording_hotkey,
            Self::GameMenu => &config.game_menu_hotkey,
            Self::Overlay => &config.hud_hotkey,
            Self::AddStop => &config.cam_waypoint_hotkey,
            Self::UndoStop => &config.undo_cam_waypoint_hotkey,
            Self::LongerLeg => &config.cam_waypoint_leg_increase_hotkey,
            Self::ShorterLeg => &config.cam_waypoint_leg_decrease_hotkey,
            Self::OverlayDetail => &config.freecam_overlay_detail_hotkey,
        }
        .as_deref()
    }

    /// Holding it down goes on doing it, a step at a time. The others would
    /// only undo themselves, or do it twice.
    fn repeats(self) -> bool {
        matches!(self, Self::LongerLeg | Self::ShorterLeg)
    }
}

/// Which key each is on, and how often it was pressed since that was last asked.
#[derive(Default)]
pub struct Hotkeys {
    keys: Mutex<[Option<Key>; Hotkey::ALL.len()]>,
    presses: [AtomicU64; Hotkey::ALL.len()],
}

impl Hotkeys {
    /// Puts `hotkey` on the key called `name`, or on none. The settings can be
    /// edited by hand: a name that isn't one turns it off and says so.
    pub fn set(&self, hotkey: Hotkey, name: Option<&str>) -> Option<String> {
        let name = name.map(str::trim).filter(|name| !name.is_empty());
        let key = name
            // The plugin has to know the menu's key as well.
            .filter(|name| {
                hotkey != Hotkey::GameMenu || crate::hud_bridge::virtual_key(name).is_some()
            })
            .and_then(key_from_name);
        self.keys.lock().unwrap_or_else(PoisonError::into_inner)[hotkey as usize] = key;
        let name = name.filter(|_| key.is_none())?;
        Some(if hotkey == Hotkey::GameMenu {
            format!("\"{name}\" can't open the in-game menu — pick another key, such as BackSlash.")
        } else {
            format!(
                "\"{name}\" isn't a key this app understands — the {} is off.",
                hotkey.what()
            )
        })
    }

    /// All of them as the settings have it, with what's wrong with any.
    pub fn follow(&self, config: &AppConfig) -> Vec<String> {
        Hotkey::ALL
            .into_iter()
            .filter_map(|hotkey| self.set(hotkey, hotkey.picked(config)))
            .collect()
    }

    /// What's on its key, for showing. `None` while it's off.
    pub fn label(&self, hotkey: Hotkey) -> Option<String> {
        self.keys.lock().unwrap_or_else(PoisonError::into_inner)[hotkey as usize]
            .map(|key| super::key_cap(&key_name(key)))
    }

    pub(super) fn count(&self, hotkey: Hotkey) {
        self.presses[hotkey as usize].fetch_add(1, Ordering::Relaxed);
    }

    /// How often it was pressed since the last call.
    pub fn take(&self, hotkey: Hotkey) -> u64 {
        self.presses[hotkey as usize].swap(0, Ordering::Relaxed)
    }

    fn on(&self, key: Key) -> Option<Hotkey> {
        let keys = self.keys.lock().unwrap_or_else(PoisonError::into_inner);
        Hotkey::ALL
            .into_iter()
            .find(|hotkey| keys[*hotkey as usize] == Some(key))
    }
}

/// What to make of something typed or clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Heard {
    Pressed(Hotkey),
    /// Belongs to a hotkey, but isn't another press of it.
    Nothing,
    /// Not ours. It may be part of a recording.
    Other,
}

/// Windows says a key goes down again and again while it's held: the first
/// time after up to a second, then much faster.
const HELD: Duration = Duration::from_millis(1200);

/// The hotkeys that are down, and when that was last heard. A key's release can
/// go missing, on the lock screen for one: after a while it's a press again.
#[derive(Default)]
pub(super) struct Listener(Vec<(Key, Instant)>);

impl Listener {
    pub fn hear(&mut self, hotkeys: &Hotkeys, event: EventType, now: Instant) -> Heard {
        match event {
            EventType::KeyPress(key) => {
                let Some(hotkey) = hotkeys.on(key) else {
                    return Heard::Other;
                };
                let held = match self.0.iter_mut().find(|(down, _)| *down == key) {
                    Some((_, heard)) => {
                        now.saturating_duration_since(std::mem::replace(heard, now)) < HELD
                    }
                    None => {
                        self.0.push((key, now));
                        false
                    }
                };
                if held && !hotkey.repeats() {
                    Heard::Nothing
                } else {
                    Heard::Pressed(hotkey)
                }
            }
            EventType::KeyRelease(key) => {
                let before = self.0.len();
                self.0.retain(|(down, _)| *down != key);
                if self.0.len() < before {
                    Heard::Nothing
                } else {
                    Heard::Other
                }
            }
            _ => Heard::Other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_is_no_key_turns_it_off_and_says_so() {
        let hotkeys = Hotkeys::default();
        for hotkey in Hotkey::ALL {
            assert_eq!(hotkeys.set(hotkey, Some("F9")), None);
            assert_eq!(hotkeys.label(hotkey).as_deref(), Some("F9"));
            assert!(
                hotkeys
                    .set(hotkey, Some("DefinitelyNotAKey"))
                    .is_some_and(|why| why.contains("DefinitelyNotAKey"))
            );
            assert_eq!(hotkeys.label(hotkey), None);
            // Turned off on purpose: nothing to say.
            for off in [None, Some(""), Some("   ")] {
                assert_eq!(hotkeys.set(hotkey, off), None);
                assert_eq!(hotkeys.label(hotkey), None);
            }
        }
    }

    #[test]
    fn the_settings_say_which_key_is_which() {
        let hotkeys = Hotkeys::default();
        let config = AppConfig {
            cam_waypoint_hotkey: Some("F8".into()),
            undo_cam_waypoint_hotkey: Some("Nonsense".into()),
            hud_hotkey: None,
            ..AppConfig::default()
        };
        let wrong = hotkeys.follow(&config);
        assert_eq!(wrong.len(), 1, "{wrong:?}");
        assert_eq!(hotkeys.label(Hotkey::AddStop).as_deref(), Some("F8"));
        assert_eq!(hotkeys.label(Hotkey::UndoStop), None);
        assert_eq!(hotkeys.label(Hotkey::Overlay), None);
        assert_eq!(hotkeys.label(Hotkey::Record).as_deref(), Some("/"));
    }

    #[test]
    fn presses_are_counted_until_asked() {
        let hotkeys = Hotkeys::default();
        assert_eq!(hotkeys.take(Hotkey::AddStop), 0);
        for _ in 0..3 {
            hotkeys.count(Hotkey::AddStop);
        }
        assert_eq!(hotkeys.take(Hotkey::UndoStop), 0);
        assert_eq!(hotkeys.take(Hotkey::AddStop), 3);
        assert_eq!(hotkeys.take(Hotkey::AddStop), 0);
    }

    #[test]
    fn holding_a_hotkey_is_one_press_and_letting_go_is_not_recorded() {
        let hotkeys = Hotkeys::default();
        hotkeys.set(Hotkey::Record, Some("F10"));
        hotkeys.set(Hotkey::LongerLeg, Some("PageUp"));
        let mut listener = Listener::default();
        let start = Instant::now();
        let mut hear =
            |event, ms| listener.hear(&hotkeys, event, start + Duration::from_millis(ms));
        let (press, release) = (
            EventType::KeyPress(Key::F10),
            EventType::KeyRelease(Key::F10),
        );
        assert_eq!(hear(press, 0), Heard::Pressed(Hotkey::Record));
        for ms in [500, 530, 560, 1700] {
            assert_eq!(hear(press, ms), Heard::Nothing);
        }
        // Another key meanwhile is the game's.
        assert_eq!(hear(EventType::KeyPress(Key::KeyW), 1750), Heard::Other);
        assert_eq!(hear(release, 1800), Heard::Nothing);
        assert_eq!(hear(EventType::KeyRelease(Key::KeyW), 1810), Heard::Other);
        assert_eq!(hear(press, 1820), Heard::Pressed(Hotkey::Record));
        // Its release never came.
        assert_eq!(hear(press, 9000), Heard::Pressed(Hotkey::Record));

        let longer = EventType::KeyPress(Key::PageUp);
        assert_eq!(hear(longer, 9100), Heard::Pressed(Hotkey::LongerLeg));
        assert_eq!(hear(longer, 9600), Heard::Pressed(Hotkey::LongerLeg));
    }
}
