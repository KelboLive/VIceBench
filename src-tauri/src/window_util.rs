//! Finding the target window and reading its title text. Both layers
//! append a short live-stats suffix to their window caption every frame
//! (see `host.rs`'s `Meter::frame`): VODKA writes `" | larp 87 fps 11.4
//! ms/frame 412 draws/frame"`, LARPCity `" | LarpCity <build> 87 fps …"`
//! with a build token in between. Polling the title is a zero-setup way
//! to get an FPS number with no extra tool installed; [`crate::presentmon`]
//! gives a far finer-grained per-present timeline when PresentMon is
//! available.

use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindow, IsWindowVisible,
        PostMessageW, SetForegroundWindow, WM_CLOSE,
    },
};
use windows::core::BOOL;

struct FindState {
    pid: u32,
    found: Option<isize>,
}

/// EnumWindows callback: records the first top-level window owned by
/// `state.pid` and stops enumeration.
///
/// # Safety
/// `lparam` must be either null (handled defensively below) or the address
/// of a live, un-aliased `FindState` that outlives the callback invocation.
/// `hwnd` is supplied by EnumWindows and is always a valid top-level window
/// handle for the duration of the call.
unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // Defensive: the only caller (`find_window_for_pid` below) always passes
    // the address of a live stack `FindState`, so `lparam` is never zero in
    // practice. Guard anyway so a stray null can't be dereferenced; continuing
    // the enumeration is the safe, contract-preserving choice.
    if lparam.0 == 0 {
        return BOOL(1);
    }
    // SAFETY: `lparam` is the non-null address of the caller's live `&mut
    // FindState` (guarded above), and EnumWindows invokes this callback only
    // for the duration of that call, so the pointer is valid and un-aliased
    // for the whole deref.
    let state = unsafe { &mut *(lparam.0 as *mut FindState) };
    let mut window_pid = 0u32;
    // SAFETY: `hwnd` is a window handle EnumWindows just handed us, and
    // `window_pid` is a live `u32` out-parameter; `GetWindowThreadProcessId`
    // only writes through it.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut window_pid)) };
    // SAFETY: the same handle. Hidden helper windows (input methods, driver
    // overlays) belong to the process too, but aren't the game's.
    let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
    if window_pid == state.pid && visible {
        state.found = Some(hwnd.0 as isize);
        return BOOL(0); // Stop enumerating: found it.
    }
    BOOL(1)
}

/// The first top-level window on screen owned by this process, if any. Picks the
/// main render window on a title with exactly one; a title that opens
/// secondary windows may need a more specific match in a future version.
pub fn find_window_for_pid(pid: u32) -> Option<isize> {
    let mut state = FindState { pid, found: None };
    // SAFETY: `&mut state` is a live, non-null stack pointer passed as
    // `lparam`; `enum_proc` reads/writes it only synchronously while this
    // `EnumWindows` call is on the stack, and EnumWindows returns before
    // `state` can be touched again, so there is no aliasing or lifetime gap.
    unsafe {
        let _ = EnumWindows(
            Some(enum_proc),
            LPARAM(&mut state as *mut FindState as isize),
        );
    }
    state.found
}

pub fn window_title(hwnd: isize) -> Option<String> {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    let mut buf = [0u16; 512];
    // SAFETY: `buf` is a live 512-element UTF-16 buffer; `GetWindowTextW`
    // writes at most `buf.len()` characters into it and returns the length,
    // so the `..len` slice below is always in bounds and the call cannot
    // overflow the buffer.
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// Whether `hwnd` still names a live window. A game that recreates its
/// render window (a resolution change, a layer restart) leaves the captured
/// handle stale: [`window_title`] then reads nothing and the caption source
/// silently produces no frame data. Callers use this to detect the stale
/// handle and re-find the window instead of giving up.
pub fn is_window(hwnd: isize) -> bool {
    // SAFETY: `hwnd` is a plain window handle; `IsWindow` only reads it and
    // never dereferences a caller buffer. A stale/invalid handle returns
    // FALSE rather than failing the call.
    unsafe { IsWindow(Some(HWND(hwnd as *mut core::ffi::c_void))).as_bool() }
}

/// Brings the window to the foreground so injected macro input (which is
/// delivered to whatever window has focus, like any other synthetic
/// input) reaches the game instead of this tool.
pub fn bring_to_foreground(hwnd: isize) {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    // SAFETY: `SetForegroundWindow` is a plain handle-taking Win32 call; it
    // only reads the handle and never dereferences a caller buffer, and its
    // failure (e.g. a stale hwnd) is ignored via `let _`, matching the
    // best-effort contract.
    unsafe {
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Asks a window to close, the way its own close button does. Whether it could
/// be asked, not whether it will.
pub fn ask_to_close(hwnd: isize) -> bool {
    let hwnd = HWND(hwnd as *mut core::ffi::c_void);
    // SAFETY: only posts a message carrying no pointers. A stale handle fails
    // the call.
    unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// Parses a layer's live caption suffix after its stats marker — VODKA's
/// `" | larp 87 fps 11.4 ms/frame 412 draws/frame"` or LARPCity's
/// `" | LarpCity v1.2.4-amd 87 fps 11.4 ms/frame 412 draws/frame"` (the
/// build token LARPCity puts between the marker and the numbers). Returns
/// `(fps, frame_ms)`. Written against the exact format in each repo's
/// `crates/larp-gpu/src/host.rs` (`Meter::frame`); if that format ever
/// changes, this is the one place to update.
///
/// Both numbers must be finite and strictly positive: a caption that carries
/// a malformed value (`inf`, `NaN`, a negative, or a zero frame time) is
/// rejected rather than fed to `Stats::compute`, which would otherwise persist
/// it as a real fps/frame_ms reading. The PresentMon path guards `> 0` too;
/// this is the caption path's equivalent.
pub fn parse_caption_stats(title: &str, marker: &str) -> Option<(f64, f64)> {
    let idx = title.rfind(marker)?;
    let mut parts = title[idx + marker.len()..].split_whitespace();
    // VODKA puts the numbers straight after the marker; LARPCity puts a
    // build token (e.g. "v1.2.4-amd", or "dev") first. Skip anything that
    // isn't a usable number until the FPS value shows up. A token that parses
    // but isn't a finite positive number (e.g. "inf", "NaN", "-5") is NOT a
    // build token and NOT a valid fps — it's a malformed caption, so the whole
    // parse fails instead of the bad value being mistaken for the build token
    // and the real fps landing one slot early.
    let fps: f64 = loop {
        let token = parts.next()?;
        match token.parse::<f64>() {
            Ok(value) if value.is_finite() && value > 0.0 => break value,
            // Parses but malformed (inf/NaN/negative/zero): not a build token,
            // not a valid fps — reject the caption.
            Ok(_) => return None,
            // Not a number at all: a build token, keep skipping.
            Err(_) => continue,
        }
    };
    if parts.next()? != "fps" {
        return None;
    }
    let ms: f64 = parts.next()?.parse().ok()?;
    if !ms.is_finite() || ms <= 0.0 {
        return None;
    }
    Some((fps, ms))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::enum_proc;
    use super::*;
    use windows::Win32::Foundation::{HWND, LPARAM};

    #[test]
    fn parses_the_vodka_caption_suffix() {
        let (fps, ms) = parse_caption_stats(
            "VODKA | larp 87.2 fps 11.4 ms/frame 412 draws/frame",
            "| larp ",
        )
        .unwrap();
        assert!((fps - 87.2).abs() < 1e-9);
        assert!((ms - 11.4).abs() < 1e-9);
    }

    #[test]
    fn parses_the_larp_city_caption_suffix_with_its_build_token() {
        let (fps, ms) = parse_caption_stats(
            "Game | LarpCity v1.2.4-amd 87.2 fps 11.4 ms/frame 412 draws/frame",
            "| LarpCity ",
        )
        .unwrap();
        assert!((fps - 87.2).abs() < 1e-9);
        assert!((ms - 11.4).abs() < 1e-9);
    }

    #[test]
    fn the_dev_build_token_is_skipped_too() {
        let (fps, _) = parse_caption_stats(
            "Game | LarpCity dev 60 fps 16.6 ms/frame 300 draws/frame",
            "| LarpCity ",
        )
        .unwrap();
        assert!((fps - 60.0).abs() < 1e-9);
    }

    #[test]
    fn missing_marker_is_none() {
        assert!(parse_caption_stats("Some other window", "| larp ").is_none());
        assert!(parse_caption_stats("Some other window", "| LarpCity ").is_none());
    }

    /// A malformed caption number must be rejected, not persisted as a real
    /// reading. `inf`/`NaN`/negative/zero fps or frame_ms all parse as f64 but
    /// are nonsense for a benchmark — the parser declines them so
    /// `Stats::compute` never sees them.
    #[test]
    fn a_malformed_caption_number_is_rejected() {
        // Non-finite / negative / zero fps.
        assert!(parse_caption_stats("VODKA | larp inf fps 11.4 ms/frame", "| larp ").is_none());
        assert!(parse_caption_stats("VODKA | larp NaN fps 11.4 ms/frame", "| larp ").is_none());
        assert!(parse_caption_stats("VODKA | larp -5 fps 11.4 ms/frame", "| larp ").is_none());
        assert!(parse_caption_stats("VODKA | larp 0 fps 11.4 ms/frame", "| larp ").is_none());
        // Non-finite / negative / zero frame_ms.
        assert!(parse_caption_stats("VODKA | larp 87 fps inf ms/frame", "| larp ").is_none());
        assert!(parse_caption_stats("VODKA | larp 87 fps -1 ms/frame", "| larp ").is_none());
        assert!(parse_caption_stats("VODKA | larp 87 fps 0 ms/frame", "| larp ").is_none());
    }

    /// A malformed fps must not be mistaken for a build token: with LARPCity's
    /// build-token slot, `inf` would otherwise be skipped as a "token" and the
    /// real fps read one slot early. The parser rejects the whole caption.
    #[test]
    fn a_malformed_number_is_not_skipped_as_a_build_token() {
        assert!(
            parse_caption_stats(
                "Game | LarpCity inf 60 fps 16.6 ms/frame 300 draws/frame",
                "| LarpCity "
            )
            .is_none()
        );
    }

    /// The raw-pointer callback path: `enum_proc` must tolerate a null
    /// `lparam` — which the real caller never passes, since it always hands
    /// over the address of a live `FindState` — by declining to match and
    /// asking EnumWindows to keep going, instead of dereferencing null.
    #[test]
    fn enum_proc_declines_a_null_lparam_without_dereferencing() {
        // SAFETY: `lparam` is null, so the guard in `enum_proc` returns
        // before any dereference; the null `HWND` is never touched either.
        let result = unsafe { enum_proc(HWND(std::ptr::null_mut()), LPARAM(0)) };
        assert_eq!(result.0, 1); // BOOL(1): continue enumerating.
    }

    /// The full enumeration path through `find_window_for_pid`: a pid that
    /// cannot own any window must come back as `None` gracefully. This drives
    /// `EnumWindows` + the `FindState` callback for every top-level window that
    /// exists; a headless box with zero windows simply matches nothing.
    #[test]
    fn find_window_for_a_nonexistent_pid_is_none() {
        assert!(find_window_for_pid(u32::MAX).is_none());
    }

    /// Enumerating for the current test process must not panic. A console test
    /// binary owns no top-level window, so `None` is the expected result, but
    /// any outcome is acceptable — the point is that the callback path runs to
    /// completion without panicking. Tolerant of zero matches by design.
    #[test]
    fn find_window_for_the_current_pid_does_not_panic() {
        let _found = find_window_for_pid(std::process::id());
    }

    /// M4 primitive: an invalid window handle (NULL, or any handle the OS does
    /// not recognize) must report stale, so the caption source re-finds the
    /// window instead of silently reading nothing from a dead handle.
    #[test]
    fn is_window_rejects_an_invalid_handle() {
        assert!(!is_window(0));
        assert!(!is_window(1));
    }
}
