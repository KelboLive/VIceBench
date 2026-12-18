//! Stub layer: a small Win32 program that stands in for the game layer and
//! its companion plugins during a rehearsal run (see `docs/rehearsal.md`).
//!
//! It satisfies every external contract ViceBench checks, without the game:
//! - runs as a process the app can detect (launched under the configured
//!   `target_exe` name by `tools/rehearsal.mjs`),
//! - owns a window whose caption carries the layer's live-stats suffix, so
//!   the window-caption frame source produces real samples,
//! - serves the file-based plugin protocol (command → ack → result) for both
//!   the ViceBenchNatives plugin folder and the Kerosene addon folder, so
//!   checkpoints, scene-state auto-apply, and vehicle capture/respawn all
//!   round-trip.
//!
//! The logic it runs (frame curve, caption format, protocol answers) lives
//! in the lib and is unit-tested there; this file is only the Win32 window
//! and the file polling.

use std::{
    env,
    path::PathBuf,
    thread,
    time::Duration,
};

use serde_json::Value;
use windows::{
    Win32::{
        Foundation::{HWND, HINSTANCE, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
            PostMessageW, PostQuitMessage, RegisterClassExW, SetWindowTextW, ShowWindow,
            TranslateMessage, CW_USEDEFAULT, MSG, SW_SHOW, WNDCLASSEXW, WINDOW_EX_STYLE,
            WM_CLOSE, WM_DESTROY, WS_OVERLAPPEDWINDOW,
        },
    },
    core::{PCWSTR, w},
};

use stub_layer::{
    FrameCurve, STUB_VEHICLE_MODEL_KEY, ack_payload, caption_title, plugin_response,
    write_json_atomic,
};

const COMMAND_FILE: &str = "vicebench-command.json";
const RESULT_FILE: &str = "vicebench-result.json";
const ACK_FILE: &str = "vicebench-ack.json";
const LAST_SPAWN_FILE: &str = "last_spawn.json";
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const CAPTION_INTERVAL: Duration = Duration::from_millis(100);

struct Args {
    plugin_dir: Option<PathBuf>,
    addon_dir: Option<PathBuf>,
    base_fps: f64,
    /// Seconds to run before exiting; 0 = run until stopped.
    duration_s: f64,
    title_prefix: String,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        plugin_dir: None,
        addon_dir: None,
        base_fps: 60.0,
        duration_s: 0.0,
        title_prefix: "VODKA".to_string(),
    };
    let mut argv = env::args().skip(1);
    while let Some(arg) = argv.next() {
        let mut value = || {
            argv
                .next()
                .ok_or_else(|| format!("{arg} needs a value"))
                .map(PathBuf::from)
        };
        match arg.as_str() {
            "--plugin-dir" => args.plugin_dir = Some(value()?),
            "--addon-dir" => args.addon_dir = Some(value()?),
            "--fps" => {
                let text = argv
                    .next()
                    .ok_or_else(|| "--fps needs a value".to_string())?;
                args.base_fps = text
                    .parse()
                    .map_err(|_| format!("--fps \"{text}\" is not a number"))?;
            }
            "--duration" => {
                let text = argv
                    .next()
                    .ok_or_else(|| "--duration needs a value".to_string())?;
                args.duration_s = text
                    .parse()
                    .map_err(|_| format!("--duration \"{text}\" is not a number"))?;
            }
            "--title-prefix" => {
                args.title_prefix = argv
                    .next()
                    .ok_or_else(|| "--title-prefix needs a value".to_string())?;
            }
            other => return Err(format!("unknown argument \"{other}\"")),
        }
    }
    Ok(args)
}

/// Serves one plugin folder's file protocol: watch for `vicebench-command.json`,
/// stamp the ack, write the result, delete the command. A command that doesn't
/// parse yet (the app writes it in one go, but a slow disk could split it) is
/// left alone and retried on the next poll — never acked, never deleted.
fn serve_plugin_dir(dir: PathBuf) {
    let command_path = dir.join(COMMAND_FILE);
    let result_path = dir.join(RESULT_FILE);
    let ack_path = dir.join(ACK_FILE);
    loop {
        if !command_path.is_file() {
            thread::sleep(POLL_INTERVAL);
            continue;
        }
        let text = match std::fs::read_to_string(&command_path) {
            Ok(text) => text,
            Err(_) => {
                thread::sleep(POLL_INTERVAL);
                continue;
            }
        };
        let command: Value = match serde_json::from_str(&text) {
            Ok(value) => value,
            // Half-written or malformed: leave it for the next poll.
            Err(_) => {
                thread::sleep(POLL_INTERVAL);
                continue;
            }
        };
        // Kerosene addon spawns update the captured-vehicle stamp the app's
        // "Capture vehicle" button reads.
        if command.get("action").is_none() && command.get("model_key").is_some() {
            let _ = write_json_atomic(
                &dir.join(LAST_SPAWN_FILE),
                &serde_json::json!({"vehicle_model_key": STUB_VEHICLE_MODEL_KEY}),
            );
        }
        let _ = write_json_atomic(&ack_path, &ack_payload());
        let _ = write_json_atomic(&result_path, &plugin_response(&command));
        let _ = std::fs::remove_file(&command_path);
        thread::sleep(POLL_INTERVAL);
    }
}

/// The window proc: close/destroy end the message loop.
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CLOSE => {
            // SAFETY: destroying our own window is the documented way to end
            // the loop; the handle is the one this proc was handed.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn main() {
    let args = match parse_args() {
        Ok(args) => args,
        Err(err) => {
            eprintln!("stub-layer: {err}");
            eprintln!("usage: stub-layer [--plugin-dir DIR] [--addon-dir DIR] [--fps N] [--duration S] [--title-prefix S]");
            std::process::exit(2);
        }
    };

    // Plugin folders: seed the Kerosene addon's last-spawn stamp so "Capture
    // vehicle" works from the first click, then serve both dirs on threads.
    if let Some(addon_dir) = args.addon_dir.clone() {
        if addon_dir.is_dir() {
            let _ = write_json_atomic(
                &addon_dir.join(LAST_SPAWN_FILE),
                &serde_json::json!({"vehicle_model_key": STUB_VEHICLE_MODEL_KEY}),
            );
        }
        thread::spawn(move || serve_plugin_dir(addon_dir));
    }
    if let Some(plugin_dir) = args.plugin_dir.clone() {
        thread::spawn(move || serve_plugin_dir(plugin_dir));
    }

    // The window: a real Win32 window the app finds by pid and reads its
    // caption from.
    let hmodule = unsafe { GetModuleHandleW(None) }.unwrap_or_else(|err| {
        eprintln!("stub-layer: GetModuleHandleW failed: {err}");
        std::process::exit(1);
    });
    let hinstance = HINSTANCE(hmodule.0);
    let class_name = w!("ViceBenchStubLayer");
    let class = WNDCLASSEXW {
        // Win32 requires cbSize to name the struct version; a zero here makes
        // RegisterClassExW fail outright.
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(window_proc),
        hInstance: hinstance,
        lpszClassName: class_name,
        ..Default::default()
    };
    // SAFETY: registering a well-formed class with a valid instance handle and
    // a static class name; the proc is a plain extern "system" fn.
    let atom = unsafe { RegisterClassExW(&class) };
    if atom == 0 {
        let err = unsafe { windows::Win32::Foundation::GetLastError() };
        eprintln!("stub-layer: RegisterClassExW failed (GetLastError {err:?})");
        std::process::exit(1);
    }
    // SAFETY: creating an overlapped window with the registered class, a wide
    // initial title, and the module instance; all arguments are valid.
    let hwnd = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class_name,
            w!("ViceBench stub layer"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            640,
            360,
            None,
            None,
            Some(hinstance),
            None,
        )
    }
    .unwrap_or_else(|err| {
        eprintln!("stub-layer: CreateWindowExW failed: {err}");
        std::process::exit(1);
    });
    // SAFETY: showing our own freshly created window; the handle is valid.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };

    // Caption updater: refresh the title every 100 ms from the frame curve.
    // SetWindowTextW from another thread is fine (it marshals to the window
    // thread); the app's caption source re-parses whatever is there.
    // HWND is a raw pointer (not Send), so the threads carry it as an isize
    // and rebuild the handle — the window outlives both threads (the message
    // loop owns it until quit), and a stale-handle set would fail harmlessly.
    let hwnd_raw = hwnd.0 as isize;
    let base_fps = args.base_fps;
    let title_prefix = args.title_prefix.clone();
    thread::spawn(move || {
        let caption_hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
        let mut curve = FrameCurve::new(base_fps);
        loop {
            let (fps, frame_ms) = curve.sample();
            let title = caption_title(&title_prefix, fps, frame_ms);
            let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: caption_hwnd is the window this thread was spawned with;
            // SetWindowTextW on a stale handle fails harmlessly, and the wide
            // buffer is null-terminated and outlives the call.
            let _ = unsafe { SetWindowTextW(caption_hwnd, PCWSTR(wide.as_ptr())) };
            thread::sleep(CAPTION_INTERVAL);
        }
    });

    // Optional self-termination after --duration seconds.
    if args.duration_s > 0.0 {
        thread::spawn(move || {
            thread::sleep(Duration::from_secs_f64(args.duration_s));
            // SAFETY: posting WM_CLOSE to our own window handle from another
            // thread is the documented way to ask the message loop to quit.
            let quit_hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
            let _ = unsafe { PostMessageW(Some(quit_hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        });
    }

    let mut msg = MSG::default();
    loop {
        // SAFETY: `msg` is a valid stack MSG; GetMessageW blocks until a
        // message (or WM_QUIT) arrives.
        let ok = unsafe { GetMessageW(&mut msg, None, 0, 0).as_bool() };
        if !ok {
            break;
        }
        // SAFETY: translating/dispatching the message the loop just fetched.
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    std::process::exit(0);
}