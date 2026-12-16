//! Finding the target window and reading its title text. VODKA appends a
//! short live-stats suffix to its window caption every frame (see
//! `host.rs`'s `Meter::frame`): `" | larp 87 fps 11.4 ms/frame 412
//! draws/frame"`. Polling the title is a zero-setup way to get an FPS
//! number with no extra tool installed; [`crate::presentmon`] gives a far
//! finer-grained per-present timeline when PresentMon is available.

use windows::Win32::{
    Foundation::{HWND, LPARAM},
    UI::WindowsAndMessaging::{EnumWindows, GetWindowTextW, GetWindowThreadProcessId, SetForegroundWindow},
};
use windows::core::BOOL;

struct FindState {
    pid: u32,
    found: Option<isize>,
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` was set from a live `&mut FindState` just below and
    // the callback only runs for the duration of `EnumWindows`.
    let state = unsafe { &mut *(lparam.0 as *mut FindState) };
    let mut window_pid = 0u32;
    // SAFETY: `hwnd` is a window handle EnumWindows just gave us.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut window_pid)) };
    if window_pid == state.pid {
        state.found = Some(hwnd.0 as isize);
        return BOOL(0); // Stop enumerating: found it.
    }
    BOOL(1)
}

/// The first top-level window owned by this process, if any. Picks the
/// main render window on a title with exactly one; a title that opens
/// secondary windows may need a more specific match in a future version.
pub fn find_window_for_pid(pid: u32) -> Option<isize> {
    let mut state = FindState { pid, found: None };
    // SAFETY: `enum_proc` only reads/writes `state` through the raw
    // pointer we pass as `lparam`, and does so only while this call is on
    // the stack.
    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut state as *mut FindState as isize));
    }
    state.found
}

pub fn window_title(hwnd: isize) -> Option<String> {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    let mut buf = [0u16; 512];
    // SAFETY: `buf` is a live, appropriately sized buffer for the duration
    // of the call.
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// Brings the window to the foreground so injected macro input (which is
/// delivered to whatever window has focus, like any other synthetic
/// input) reaches the game instead of this tool.
pub fn bring_to_foreground(hwnd: isize) {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    // SAFETY: plain handle-taking Win32 call.
    unsafe {
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Parses VODKA's live caption suffix: `" | larp 87 fps 11.4 ms/frame 412
/// draws/frame"`. Returns `(fps, frame_ms)`. Written against the exact
/// format in `crates/larp-gpu/src/host.rs` (`Meter::frame`); if that
/// format ever changes, this is the one place to update.
pub fn parse_caption_stats(title: &str) -> Option<(f64, f64)> {
    let marker = title.rfind("| larp ")?;
    let rest = &title[marker + "| larp ".len()..];
    let mut parts = rest.split_whitespace();
    let fps: f64 = parts.next()?.parse().ok()?;
    let unit = parts.next()?;
    if unit != "fps" {
        return None;
    }
    let ms: f64 = parts.next()?.parse().ok()?;
    Some((fps, ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_caption_suffix() {
        let (fps, ms) = parse_caption_stats("VODKA | larp 87.2 fps 11.4 ms/frame 412 draws/frame").unwrap();
        assert!((fps - 87.2).abs() < 1e-9);
        assert!((ms - 11.4).abs() < 1e-9);
    }

    #[test]
    fn missing_marker_is_none() {
        assert!(parse_caption_stats("Some other window").is_none());
    }
}
