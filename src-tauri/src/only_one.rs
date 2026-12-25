//! One VIceBench at a time. Two would overwrite each other's settings, both
//! answer every hotkey, and the second would "recover" a settings swap the first
//! is still using for a run.

use std::time::{Duration, Instant};

use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, HWND},
        System::Threading::CreateMutexW,
        UI::WindowsAndMessaging::{
            FindWindowExW, GetWindowThreadProcessId, IsIconic, SW_RESTORE, SetForegroundWindow,
            ShowWindow,
        },
    },
    core::{HSTRING, w},
};

const NAME: &str = "Local\\VIceBench-is-running";
/// The title in `tauri.conf.json`.
const TITLE: windows::core::PCWSTR = w!("VIceBench");

/// How long one that's just closing gets, as when it's started again right away.
const CLOSING: Duration = Duration::from_secs(3);

/// With a scene to open, someone is looking at the screen.
const OPENING: Duration = Duration::from_millis(300);

/// Whether this is the only VIceBench. It stays that way until it exits.
/// `opening` when it was started with a scene file.
pub fn claim(opening: bool) -> bool {
    claim_named(NAME, if opening { OPENING } else { CLOSING })
}

fn claim_named(name: &str, patience: Duration) -> bool {
    let name = HSTRING::from(name);
    let started = Instant::now();
    loop {
        // SAFETY: `name` outlives the call, and there are no security attributes.
        // The last error is read before anything else can change it.
        let (made, error) = unsafe { (CreateMutexW(None, false, &name), GetLastError()) };
        match made {
            // Never closed: Windows does that when the process ends, however it ends.
            Ok(_) if error != ERROR_ALREADY_EXISTS => return true,
            // SAFETY: the handle was just opened, and nothing else has it.
            Ok(theirs) => drop(unsafe { CloseHandle(theirs) }),
            // The other one runs as administrator.
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => {}
            // Not being able to tell is no reason not to start.
            Err(_) => return true,
        }
        if started.elapsed() >= patience {
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Brings the VIceBench that's already open to the front.
pub fn show_the_other() {
    let Some(us) = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.file_name()?.to_owned()))
    else {
        return;
    };
    let mut system = sysinfo::System::new();
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let mut last: Option<HWND> = None;
    // SAFETY: only handles and a constant title go in. One that has gone stale
    // ends the search.
    while let Ok(window) = unsafe { FindWindowExW(None, last, None, TITLE) } {
        let mut pid = 0u32;
        // SAFETY: `pid` is a live out-parameter.
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        // A folder of that name open in Explorer has the same title.
        let ours = system
            .process(sysinfo::Pid::from_u32(pid))
            .is_some_and(|process| process.name().eq_ignore_ascii_case(&us));
        if ours {
            // SAFETY: plain calls on a window handle. A stale one fails them.
            unsafe {
                if IsIconic(window).as_bool() {
                    let _ = ShowWindow(window, SW_RESTORE);
                }
                let _ = SetForegroundWindow(window);
            }
            return;
        }
        last = Some(window);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_one_gets_it() {
        let name = format!("Local\\VIceBench-test-{}", std::process::id());
        assert!(claim_named(&name, Duration::ZERO));
        assert!(!claim_named(&name, Duration::ZERO));
    }
}
