use rdev::{Button, EventType, Key};

use super::scene::MacroEventKind;

pub(crate) fn key_name(key: Key) -> String {
    format!("{key:?}")
}

fn button_name(button: Button) -> String {
    format!("{button:?}")
}

/// Reverses [`key_name`]. Covers every variant `rdev` 0.5 ships; a key
/// whose name no longer matches after an `rdev` upgrade is simply
/// skipped on playback rather than failing the whole macro.
pub(crate) fn key_from_name(name: &str) -> Option<Key> {
    use Key::*;
    Some(match name {
        "Alt" => Alt,
        "AltGr" => AltGr,
        "Backspace" => Backspace,
        "CapsLock" => CapsLock,
        "ControlLeft" => ControlLeft,
        "ControlRight" => ControlRight,
        "Delete" => Delete,
        "DownArrow" => DownArrow,
        "End" => End,
        "Escape" => Escape,
        "F1" => F1,
        "F2" => F2,
        "F3" => F3,
        "F4" => F4,
        "F5" => F5,
        "F6" => F6,
        "F7" => F7,
        "F8" => F8,
        "F9" => F9,
        "F10" => F10,
        "F11" => F11,
        "F12" => F12,
        "Home" => Home,
        "LeftArrow" => LeftArrow,
        "MetaLeft" => MetaLeft,
        "MetaRight" => MetaRight,
        "PageDown" => PageDown,
        "PageUp" => PageUp,
        "Return" => Return,
        "RightArrow" => RightArrow,
        "ShiftLeft" => ShiftLeft,
        "ShiftRight" => ShiftRight,
        "Space" => Space,
        "Tab" => Tab,
        "UpArrow" => UpArrow,
        "PrintScreen" => PrintScreen,
        "ScrollLock" => ScrollLock,
        "Pause" => Pause,
        "NumLock" => NumLock,
        "BackQuote" => BackQuote,
        "Num0" => Num0,
        "Num1" => Num1,
        "Num2" => Num2,
        "Num3" => Num3,
        "Num4" => Num4,
        "Num5" => Num5,
        "Num6" => Num6,
        "Num7" => Num7,
        "Num8" => Num8,
        "Num9" => Num9,
        "KeyA" => KeyA,
        "KeyB" => KeyB,
        "KeyC" => KeyC,
        "KeyD" => KeyD,
        "KeyE" => KeyE,
        "KeyF" => KeyF,
        "KeyG" => KeyG,
        "KeyH" => KeyH,
        "KeyI" => KeyI,
        "KeyJ" => KeyJ,
        "KeyK" => KeyK,
        "KeyL" => KeyL,
        "KeyM" => KeyM,
        "KeyN" => KeyN,
        "KeyO" => KeyO,
        "KeyP" => KeyP,
        "KeyQ" => KeyQ,
        "KeyR" => KeyR,
        "KeyS" => KeyS,
        "KeyT" => KeyT,
        "KeyU" => KeyU,
        "KeyV" => KeyV,
        "KeyW" => KeyW,
        "KeyX" => KeyX,
        "KeyY" => KeyY,
        "KeyZ" => KeyZ,
        "Minus" => Minus,
        "Equal" => Equal,
        "LeftBracket" => LeftBracket,
        "RightBracket" => RightBracket,
        "BackSlash" => BackSlash,
        "SemiColon" => SemiColon,
        "Quote" => Quote,
        "Comma" => Comma,
        "Dot" => Dot,
        "Slash" => Slash,
        "Insert" => Insert,
        "KpReturn" => KpReturn,
        "KpMinus" => KpMinus,
        "KpPlus" => KpPlus,
        "KpMultiply" => KpMultiply,
        "KpDivide" => KpDivide,
        "Kp0" => Kp0,
        "Kp1" => Kp1,
        "Kp2" => Kp2,
        "Kp3" => Kp3,
        "Kp4" => Kp4,
        "Kp5" => Kp5,
        "Kp6" => Kp6,
        "Kp7" => Kp7,
        "Kp8" => Kp8,
        "Kp9" => Kp9,
        "KpDelete" => KpDelete,
        "Function" => Function,
        _ => return None,
    })
}

fn button_from_name(name: &str) -> Option<Button> {
    Some(match name {
        "Left" => Button::Left,
        "Right" => Button::Right,
        "Middle" => Button::Middle,
        _ => return None,
    })
}

pub(crate) fn to_kind(event_type: &EventType) -> Option<MacroEventKind> {
    Some(match *event_type {
        EventType::KeyPress(k) => MacroEventKind::KeyDown(key_name(k)),
        EventType::KeyRelease(k) => MacroEventKind::KeyUp(key_name(k)),
        EventType::ButtonPress(b) => MacroEventKind::MouseDown(button_name(b)),
        EventType::ButtonRelease(b) => MacroEventKind::MouseUp(button_name(b)),
        EventType::MouseMove { x, y } => MacroEventKind::MouseMove { x, y },
        EventType::Wheel { delta_x, delta_y } => MacroEventKind::Wheel {
            dx: delta_x,
            dy: delta_y,
        },
    })
}

pub(crate) fn from_kind(kind: &MacroEventKind) -> Option<EventType> {
    Some(match kind {
        MacroEventKind::KeyDown(name) => EventType::KeyPress(key_from_name(name)?),
        MacroEventKind::KeyUp(name) => EventType::KeyRelease(key_from_name(name)?),
        MacroEventKind::MouseDown(name) => EventType::ButtonPress(button_from_name(name)?),
        MacroEventKind::MouseUp(name) => EventType::ButtonRelease(button_from_name(name)?),
        // Not something rdev can send: see `look::turn`.
        MacroEventKind::MouseLook { .. } => return None,
        MacroEventKind::MouseMove { x, y } => EventType::MouseMove { x: *x, y: *y },
        MacroEventKind::Wheel { dx, dy } => EventType::Wheel {
            delta_x: *dx,
            delta_y: *dy,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::{button_from_name, key_from_name};

    /// The name→key/button parse is total: unknown or empty names yield
    /// `None` (playback skips those events) instead of panicking, so a
    /// hand-edited or truncated scene file can't crash the player thread.
    #[test]
    fn key_and_button_name_parsing_is_total() {
        assert!(key_from_name("F10").is_some());
        assert!(key_from_name("KeyA").is_some());
        assert!(key_from_name("").is_none());
        assert!(key_from_name("DefinitelyNotAKey").is_none());
        assert!(button_from_name("Left").is_some());
        assert!(button_from_name("").is_none());
        assert!(button_from_name("DefinitelyNotAButton").is_none());
    }
}
