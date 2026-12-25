//! Scenes as files people send each other: opening one with a double-click,
//! and copying one so it can be pasted into a chat.
//!
//! They have an ending of their own, [`ENDING`]. What's inside is the same as
//! in the scenes folder, whose `.vmacro.json` still opens too, but Windows
//! only goes by the last part of a name and `.json` isn't ours to take.

use std::{
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::Duration,
};

use anyhow::{Context, Result, bail};
use serde::Serialize;
use tauri::{AppHandle, Emitter as _};

pub const ENDING: &str = "vicescene";
/// Said to the window when there's something for `take_opened_scenes`.
const OPENED: &str = "scenes-opened";
/// No scene comes near it. A video dropped by mistake does.
const BIGGEST: u64 = 64 * 1024 * 1024;

/// A file that was opened, for the window to look into.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OpenedScene {
    pub file: String,
    pub text: String,
}

static WAITING: Mutex<Vec<OpenedScene>> = Mutex::new(Vec::new());

/// What's been opened since it was last asked.
pub fn take() -> Vec<OpenedScene> {
    std::mem::take(&mut *WAITING.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The scene files among what VIceBench was started with.
pub fn asked_for(arguments: impl IntoIterator<Item = impl Into<PathBuf>>) -> Vec<PathBuf> {
    arguments
        .into_iter()
        .map(Into::into)
        .filter(|path| {
            let ending = path.extension().unwrap_or_default();
            (ending.eq_ignore_ascii_case(ENDING) || ending.eq_ignore_ascii_case("json"))
                && path.is_file()
        })
        // From wherever Explorer started us.
        .map(|path| std::path::absolute(&path).unwrap_or(path))
        .collect()
}

pub fn read(path: &Path) -> Result<OpenedScene> {
    let size = std::fs::metadata(path)
        .with_context(|| format!("reading {}", path.display()))?
        .len();
    if size > BIGGEST {
        bail!("{} is too big to be a scene", path.display());
    }
    Ok(OpenedScene {
        file: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        text: std::fs::read_to_string(path)
            .with_context(|| format!("reading {}", path.display()))?,
    })
}

/// Keeps what's in them until the window asks.
pub fn open(paths: &[PathBuf]) {
    for path in paths {
        // One that can't be read still says so in the window: an empty scene
        // isn't one.
        let opened = read(path).unwrap_or_else(|e| {
            crate::error_log::record(
                crate::error_log::LogLevel::Warn,
                "scene_files",
                format!("a scene file couldn't be opened: {e:#}"),
            );
            OpenedScene {
                file: path.display().to_string(),
                text: String::new(),
            }
        });
        WAITING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(opened);
    }
}

// ── Between two VIceBenches ──────────────────────────────────────────────

/// Where one that was started with a file leaves its path for the one that's
/// already open. Not beside the program: two copies of it can be in two places.
fn letterbox() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("VIceBench")
            .join("open"),
    )
}

fn leave(folder: &Path, paths: &[PathBuf]) -> Result<()> {
    std::fs::create_dir_all(folder)?;
    let text: Vec<String> = paths.iter().map(|p| p.display().to_string()).collect();
    let name = format!("{}.txt", uuid::Uuid::new_v4());
    crate::store_util::write_atomic(&folder.join(name), text.join("\n").as_bytes())
}

fn collect(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for path in entries.flatten().map(|e| e.path()) {
        if path.extension().is_some_and(|e| e == "txt")
            && let Ok(text) = std::fs::read_to_string(&path)
        {
            let _ = std::fs::remove_file(&path);
            out.extend(asked_for(text.lines()));
        }
    }
    out
}

/// For the VIceBench that's already open.
pub fn hand_over(paths: &[PathBuf]) {
    if let Some(folder) = letterbox()
        && let Err(e) = leave(&folder, paths)
    {
        crate::error_log::record(
            crate::error_log::LogLevel::Warn,
            "scene_files",
            format!("couldn't pass a scene on to the VIceBench that's open: {e:#}"),
        );
    }
}

/// Makes Windows open scene files with this VIceBench, and waits for them.
pub fn spawn(handle: AppHandle) {
    let run = move || {
        clear_copies();
        #[cfg(windows)]
        if let Err(e) = windows_side::register() {
            crate::error_log::record(
                crate::error_log::LogLevel::Warn,
                "scene_files",
                format!("Windows didn't take VIceBench for scene files: {e:#}"),
            );
        }
        let Some(folder) = letterbox() else { return };
        loop {
            let paths = collect(&folder);
            if !paths.is_empty() {
                open(&paths);
                let _ = handle.emit(OPENED, ());
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    };
    if let Err(e) = std::thread::Builder::new()
        .name("vicebench-scene-files".into())
        .spawn(run)
    {
        crate::error_log::record(
            crate::error_log::LogLevel::Error,
            "scene_files",
            format!("the thread for opened scene files failed to start: {e}"),
        );
    }
}

// ── Copying one ──────────────────────────────────────────────────────────

/// Files that are pasted from have to stay where they are for a while.
fn copies() -> PathBuf {
    std::env::temp_dir().join("VIceBench-shared")
}

fn clear_copies() {
    let _ = std::fs::remove_dir_all(copies());
}

/// Writes `text` as a scene file called `name`, for pasting.
pub fn write_copy(name: &str, text: &str) -> Result<PathBuf> {
    let path = copies().join(file_name(name));
    std::fs::create_dir_all(copies())?;
    crate::store_util::write_atomic(&path, text.as_bytes())?;
    Ok(path)
}

/// "Coast drive.vicescene": its name as it is, but for what a file can't have.
pub fn file_name(scene: &str) -> String {
    let name: String = scene
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_matches('.');
    if name.is_empty() || crate::run_record::is_reserved_device_name(name) {
        return format!("Scene.{ENDING}");
    }
    format!("{name}.{ENDING}")
}

/// Puts the file itself on the clipboard, as Explorer's Copy does.
pub fn copy_file(path: &Path) -> Result<()> {
    #[cfg(windows)]
    return windows_side::copy_file(path);
    #[cfg(not(windows))]
    bail!("only on Windows: {}", path.display());
}

#[cfg(windows)]
mod windows_side {
    use std::path::Path;

    use anyhow::{Context, Result};
    use windows::{
        Win32::{
            Foundation::{GlobalFree, HANDLE, POINT},
            System::{
                DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
                Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock},
                Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW},
            },
            UI::Shell::{DROPFILES, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify},
        },
        core::HSTRING,
    };

    use super::ENDING;

    const KIND: &str = "VIceBench.Scene";
    /// The clipboard's name for a list of files.
    const CF_HDROP: u32 = 15;

    fn set(key: &str, value: &str) -> Result<()> {
        let text: Vec<u16> = value.encode_utf16().chain([0]).collect();
        // SAFETY: `text` outlives the call and is as long as it says.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(format!("Software\\Classes\\{key}")),
                None,
                REG_SZ.0,
                Some(text.as_ptr().cast()),
                (text.len() * 2) as u32,
            )
        }
        .ok()
        .with_context(|| format!("writing {key}"))
    }

    /// For this user only, which needs no administrator. Every start, so it's
    /// always the VIceBench that was used last, wherever it has moved to.
    pub fn register() -> Result<()> {
        let exe = std::env::current_exe()?;
        let exe = exe.display();
        set(&format!(".{ENDING}"), KIND)?;
        set(KIND, "VIceBench scene")?;
        set(&format!("{KIND}\\DefaultIcon"), &format!("{exe},0"))?;
        set(
            &format!("{KIND}\\shell\\open\\command"),
            &format!("\"{exe}\" \"%1\""),
        )?;
        // SAFETY: asks Explorer to look again, with nothing passed.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
        Ok(())
    }

    pub fn copy_file(path: &Path) -> Result<()> {
        use std::os::windows::ffi::OsStrExt as _;
        // The list ends with an empty name.
        let names: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
        let header = size_of::<DROPFILES>();
        // SAFETY: the block is made as big as what's written to it, and is the
        // clipboard's once SetClipboardData took it. Until then it's freed here.
        unsafe {
            let block = GlobalAlloc(
                GMEM_MOVEABLE | GMEM_ZEROINIT,
                header + names.len() * size_of::<u16>(),
            )?;
            let at = GlobalLock(block).cast::<u8>();
            if at.is_null() {
                let _ = GlobalFree(Some(block));
                anyhow::bail!("no memory for the clipboard");
            }
            at.cast::<DROPFILES>().write_unaligned(DROPFILES {
                pFiles: header as u32,
                pt: POINT::default(),
                fNC: false.into(),
                fWide: true.into(),
            });
            std::ptr::copy_nonoverlapping(
                names.as_ptr().cast::<u8>(),
                at.add(header),
                names.len() * size_of::<u16>(),
            );
            let _ = GlobalUnlock(block);

            // Another program can have it open for a moment.
            let mut opened = OpenClipboard(None);
            for _ in 0..10 {
                if opened.is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
                opened = OpenClipboard(None);
            }
            if let Err(e) = opened {
                let _ = GlobalFree(Some(block));
                return Err(e).context("another program is using the clipboard");
            }
            let set = EmptyClipboard()
                .and_then(|()| SetClipboardData(CF_HDROP, Some(HANDLE(block.0))).map(|_| ()));
            let _ = CloseClipboard();
            if let Err(e) = set {
                let _ = GlobalFree(Some(block));
                return Err(e).context("the clipboard didn't take it");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_shared_file_is_called_what_the_scene_is() {
        assert_eq!(file_name("Coast drive 2"), "Coast drive 2.vicescene");
        assert_eq!(file_name("AC/DC: \"live\"?"), "AC DC live.vicescene");
        assert_eq!(file_name("con"), "Scene.vicescene");
        assert_eq!(file_name(" .. "), "Scene.vicescene");
    }

    #[test]
    fn only_scene_files_that_are_there_count() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.vicescene", "b.VMACRO.JSON", "c.txt"] {
            std::fs::write(dir.path().join(name), "{}").unwrap();
        }
        let given = [
            "vicebench.exe",
            "a.vicescene",
            "b.VMACRO.JSON",
            "c.txt",
            "gone.vicescene",
        ]
        .map(|name| dir.path().join(name).display().to_string());
        let found = asked_for(given);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(read(&found[0]).unwrap().file, "a.vicescene");
    }

    /// Only where nobody's own clipboard is in the way.
    #[cfg(windows)]
    #[test]
    fn a_copied_file_is_on_the_clipboard() {
        if std::env::var_os("CI").is_none() {
            return;
        }
        let path = write_copy("Coast drive", "{}").unwrap();
        copy_file(&path).unwrap();
        let answer = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-STA",
                "-Command",
                "(Get-Clipboard -Format FileDropList).FullName",
            ])
            .output()
            .unwrap();
        let answer = String::from_utf8_lossy(&answer.stdout);
        assert!(answer.trim().ends_with("Coast drive.vicescene"), "{answer}");
    }

    #[test]
    fn a_path_is_passed_on_once() {
        let dir = tempfile::tempdir().unwrap();
        let scene = dir.path().join("Übung \u{1f697}.vicescene");
        std::fs::write(&scene, "{}").unwrap();
        let folder = dir.path().join("open");
        assert!(collect(&folder).is_empty());
        leave(&folder, std::slice::from_ref(&scene)).unwrap();
        assert_eq!(collect(&folder), [scene]);
        assert!(collect(&folder).is_empty());
    }
}
