//! Looking around with the mouse, recorded and replayed as movement.
//!
//! A game that turns the camera with the mouse hides the cursor, keeps it in
//! one place and reads how far the mouse moved. Where the cursor "was" means
//! nothing to it, so replaying positions, which is all a cursor hook sees,
//! doesn't turn the camera the way it was turned. While the cursor is hidden,
//! this records the movement itself, from the same raw input the game reads,
//! and [`turn`] sends it back the same way.

use std::{
    ffi::c_void,
    mem::size_of,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use windows::{
    Win32::{
        Foundation::HWND,
        UI::{
            Input::{
                GetRawInputData, HRAWINPUT,
                KeyboardAndMouse::{
                    INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput,
                },
                MOUSE_MOVE_ABSOLUTE, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
                RIDEV_INPUTSINK, RIDEV_REMOVE, RIM_TYPEMOUSE, RegisterRawInputDevices,
            },
            WindowsAndMessaging::{
                CURSOR_SHOWING, CURSORINFO, CreateWindowExW, DestroyWindow, DispatchMessageW,
                GetCursorInfo, HWND_MESSAGE, MSG, MsgWaitForMultipleObjects, PM_REMOVE,
                PeekMessageW, QS_ALLINPUT, WINDOW_EX_STYLE, WINDOW_STYLE, WM_INPUT,
            },
        },
    },
    core::w,
};

/// Whether the cursor is hidden: a game has the mouse.
pub(crate) fn cursor_hidden() -> bool {
    let mut info = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a live CURSORINFO with its size filled in, and is only
    // written during the call.
    unsafe { GetCursorInfo(&mut info) }.is_ok() && info.flags.0 & CURSOR_SHOWING.0 == 0
}

/// Moves the mouse by this much, as the mouse itself would.
pub(crate) fn turn(dx: i32, dy: i32) -> bool {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                dwFlags: MOUSEEVENTF_MOVE,
                ..Default::default()
            },
        },
    };
    // SAFETY: one fully initialised INPUT, and its size.
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) == 1 }
}

/// Listens to the mouse itself while a recording runs. A clone drives the same
/// one, so the button and the hotkey can each start and stop it.
#[derive(Clone, Default)]
pub(crate) struct LookCapture {
    /// Goes up at every start and stop; a listener ends when it has moved on.
    generation: Arc<AtomicU64>,
}

impl LookCapture {
    /// Starts telling `heard` about every movement made while the cursor is
    /// hidden, on a thread of its own. Nothing is told when Windows refuses:
    /// the recording then has cursor positions, as it always had.
    pub(crate) fn start(&self, mut heard: impl FnMut(i32, i32) + Send + 'static) {
        let mine = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        if cfg!(test) {
            return;
        }
        let generation = self.generation.clone();
        let _ = std::thread::Builder::new()
            .name("vicebench-mouse-look".into())
            .spawn(move || {
                let wanted = || generation.load(Ordering::Acquire) == mine;
                listen(wanted, |dx, dy| {
                    if cursor_hidden() {
                        heard(dx, dy);
                    }
                });
            });
    }

    pub(crate) fn stop(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
    }
}

fn listen(wanted: impl Fn() -> bool, mut heard: impl FnMut(i32, i32)) {
    const MOUSE: (u16, u16) = (1, 2); // generic desktop, mouse
    let device = |flags, target| RAWINPUTDEVICE {
        usUsagePage: MOUSE.0,
        usUsage: MOUSE.1,
        dwFlags: flags,
        hwndTarget: target,
    };
    let size = size_of::<RAWINPUTDEVICE>() as u32;
    // SAFETY: a message-only window of a system class, made, used and destroyed
    // on this thread. Every structure passed is live and its size is given.
    unsafe {
        let Ok(window) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            None,
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        ) else {
            return;
        };
        // INPUTSINK: the game has the focus, not us.
        if RegisterRawInputDevices(&[device(RIDEV_INPUTSINK, window)], size).is_ok() {
            while wanted() {
                let mut message = MSG::default();
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    if message.message == WM_INPUT
                        && let Some((dx, dy)) = movement(HRAWINPUT(message.lParam.0 as *mut c_void))
                    {
                        heard(dx, dy);
                    }
                    DispatchMessageW(&message);
                }
                MsgWaitForMultipleObjects(None, false, 50, QS_ALLINPUT);
            }
            let _ = RegisterRawInputDevices(&[device(RIDEV_REMOVE, HWND::default())], size);
        }
        let _ = DestroyWindow(window);
    }
}

/// How far a mouse says it moved. `None` for anything else, and for devices
/// that report positions (a tablet, a remote desktop).
///
/// # Safety
/// `handle` must come from a WM_INPUT that hasn't been dispatched yet.
unsafe fn movement(handle: HRAWINPUT) -> Option<(i32, i32)> {
    let mut input = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: `input` is a live RAWINPUT, which is as big as any mouse report,
    // and `size` says so.
    let got = unsafe {
        GetRawInputData(
            handle,
            RID_INPUT,
            Some((&raw mut input).cast()),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if got == u32::MAX || input.header.dwType != RIM_TYPEMOUSE.0 {
        return None;
    }
    // SAFETY: the header says it's a mouse, so that's the member that's set.
    let mouse = unsafe { input.data.mouse };
    let moved = (mouse.lLastX, mouse.lLastY);
    (mouse.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 == 0 && moved != (0, 0)).then_some(moved)
}
