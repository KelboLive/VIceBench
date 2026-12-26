//! Where VIceBench keeps its settings, scenes and results.
//!
//! Beside the program, so a folder can be moved or put on a stick whole. Except
//! where a normal account can't write: in Program Files (where the `.msi`
//! installs), or in any other folder that refuses it. Then it's
//! `%LOCALAPPDATA%\VIceBench`, which every account has.
//!
//! The answer has to be the same on every start, whoever starts it. An
//! administrator can write in Program Files, and would otherwise keep a second
//! set of everything there. So Program Files is never used, and a folder that
//! refused once is remembered.
//!
//! What an earlier version left beside the program is copied over, never moved:
//! nothing that's there already is replaced, and a copy that was cut short goes
//! on with the next start.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

/// VIceBench's own files, the settings first: they matter most, and are small.
const FILES: &[&str] = &[
    "vicebench-config.json",
    "vicebench-confirmed-locations.json",
    "registry-overrides.json",
    "layers.json",
    "vicebench-error-log.txt",
];
/// And folders. The program's folder can be somebody's Downloads, so nothing is
/// taken that isn't known to be VIceBench's.
const FOLDERS: &[&str] = &[
    "scenes",
    "route-pack",
    "reference-scenes",
    "benchmark-runs",
    "presentmon",
];
/// The folders in the settings that can have another name.
const NAMED_FOLDERS: &[&str] = &[
    "output_dir",
    "scenes_dir",
    "reference_scenes_dir",
    "route_pack_dir",
];
/// Which program folders use this one, and whether all of theirs is here.
const NOTE: &str = "used-by.json";
/// Deeper than anything VIceBench makes.
const DEEPEST: usize = 8;

/// What couldn't be brought over, for the first window to say.
static WARNING: Mutex<Option<String>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq, Eq)]
struct Home {
    dir: PathBuf,
    /// The program's folder, when that's another one.
    instead_of: Option<PathBuf>,
}

/// The folder VIceBench keeps its files in.
pub fn dir() -> &'static Path {
    &home().dir
}

fn home() -> &'static Home {
    static HOME: OnceLock<Home> = OnceLock::new();
    HOME.get_or_init(|| {
        let program = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        let user = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join("VIceBench"));
        let shared: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .collect();
        choose(&program, user.as_deref(), &shared)
    })
}

fn choose(program: &Path, user: Option<&Path>, shared: &[PathBuf]) -> Home {
    let beside = Home {
        dir: program.to_path_buf(),
        instead_of: None,
    };
    let Some(user) = user.filter(|user| !same(user, program)) else {
        return beside;
    };
    let refused_before = read_note(user).contains_key(&key(program));
    let theirs = shared.iter().any(|dir| is_in(program, dir));
    if !refused_before && !theirs && can_write(program) {
        return beside;
    }
    // Without a folder of its own there's nothing better than trying anyway.
    if fs::create_dir_all(user).is_err() || !can_write(user) {
        return beside;
    }
    if !refused_before {
        note(user, program, false);
    }
    Home {
        dir: user.to_path_buf(),
        instead_of: Some(program.to_path_buf()),
    }
}

/// Windows doesn't tell `C:\Program Files` from `c:\program files`.
fn key(dir: &Path) -> String {
    dir.to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_lowercase()
}

fn same(a: &Path, b: &Path) -> bool {
    key(a) == key(b)
}

fn is_in(dir: &Path, parent: &Path) -> bool {
    dir.ancestors().any(|above| same(above, parent))
}

/// Whether files can be made in `dir`. Only trying tells: the folder's rights
/// say nothing about an antivirus or a write-protected stick.
pub fn try_write(dir: &Path) -> io::Result<()> {
    let probe = dir.join(format!(".vicebench-{}.tmp", std::process::id()));
    let made = fs::write(&probe, b"VIceBench");
    let _ = fs::remove_file(&probe);
    made
}

fn can_write(dir: &Path) -> bool {
    try_write(dir).is_ok()
}

fn read_note(user: &Path) -> BTreeMap<String, bool> {
    fs::read_to_string(user.join(NOTE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn note(user: &Path, program: &Path, all_here: bool) {
    let mut note = read_note(user);
    note.insert(key(program), all_here);
    // Without it the next start tries again, which does no harm.
    if let Ok(text) = serde_json::to_string_pretty(&note) {
        let _ = crate::store_util::write_atomic(&user.join(NOTE), text.as_bytes());
    }
}

/// Copies what an earlier version kept beside the program. Before anything is
/// read, and by one VIceBench at a time.
pub fn bring_over() {
    let home = home();
    if let Some(program) = &home.instead_of
        && let Some(warning) = bring(program, &home.dir)
    {
        crate::error_log::record(crate::error_log::LogLevel::Warn, "data_home", &warning);
        *WARNING.lock().unwrap_or_else(|e| e.into_inner()) = Some(warning);
    }
}

/// What to tell about the last [`bring_over`], once.
pub fn take_warning() -> Option<String> {
    WARNING.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn bring(program: &Path, user: &Path) -> Option<String> {
    if read_note(user).get(&key(program)) == Some(&true) {
        return None;
    }
    let named = named_folders(&program.join(FILES[0]));
    let mut failed = Vec::new();
    for name in FILES.iter().map(Path::new) {
        copy(&program.join(name), &user.join(name), 0, &mut failed);
    }
    let folders = FOLDERS.iter().map(PathBuf::from).chain(named);
    for name in folders {
        copy(&program.join(&name), &user.join(&name), 0, &mut failed);
    }
    let Some((file, why)) = failed.first() else {
        note(user, program, true);
        return None;
    };
    Some(format!(
        "Some of your scenes, results or settings couldn't be copied from {} ({}: {why}). They're still there, and VIceBench tries again the next time it starts.",
        program.display(),
        file.display(),
    ))
}

/// The folders somebody named in the settings, when they're inside the program's.
fn named_folders(config: &Path) -> Vec<PathBuf> {
    let Some(config) = fs::read_to_string(config).ok().and_then(|text| {
        serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}')).ok()
    }) else {
        return Vec::new();
    };
    NAMED_FOLDERS
        .iter()
        .filter_map(|name| Some(PathBuf::from(config.get(name)?.as_str()?)))
        // Not `..`, `\elsewhere` or the whole folder.
        .filter(|dir| {
            let mut parts = dir.components().peekable();
            parts.peek().is_some()
                && parts.all(|part| matches!(part, std::path::Component::Normal(_)))
        })
        .collect()
}

/// Copies a file, or a folder with all that's in it. What's there already stays.
fn copy(from: &Path, to: &Path, deep: usize, failed: &mut Vec<(PathBuf, io::Error)>) {
    // Not through links: they can lead anywhere, or round in a circle.
    let kind = match fs::symlink_metadata(from) {
        Ok(kind) => kind,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return,
        Err(e) => return failed.push((from.to_path_buf(), e)),
    };
    if kind.is_dir() {
        if deep >= DEEPEST {
            return;
        }
        let entries = fs::create_dir_all(to).and_then(|()| fs::read_dir(from));
        match entries {
            Ok(entries) => {
                for entry in entries.flatten() {
                    copy(&entry.path(), &to.join(entry.file_name()), deep + 1, failed);
                }
            }
            Err(e) => failed.push((from.to_path_buf(), e)),
        }
    } else if kind.is_file() && !to.exists() {
        // Half a copy never has the file's name.
        let mut half = to.as_os_str().to_os_string();
        half.push(".half");
        let half = PathBuf::from(half);
        let copied = fs::copy(from, &half).and_then(|_| {
            // A file that can't be changed would be in the way later.
            let mut rights = fs::metadata(&half)?.permissions();
            if rights.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                rights.set_readonly(false);
                fs::set_permissions(&half, rights)?;
            }
            fs::rename(&half, to)
        });
        if let Err(e) = copied {
            let _ = fs::remove_file(&half);
            failed.push((from.to_path_buf(), e));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    struct Place {
        _dir: tempfile::TempDir,
        shared: PathBuf,
        program: PathBuf,
        user: PathBuf,
    }

    fn place() -> Place {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("Program Files");
        let program = shared.join("VIceBench");
        fs::create_dir_all(&program).unwrap();
        Place {
            user: dir.path().join("Local").join("VIceBench"),
            _dir: dir,
            shared,
            program,
        }
    }

    fn put(dir: &Path, name: &str, text: &str) {
        let file = dir.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    fn read(dir: &Path, name: &str) -> String {
        fs::read_to_string(dir.join(name)).unwrap()
    }

    #[test]
    fn its_beside_the_program_unless_thats_program_files() {
        let Place {
            _dir,
            shared,
            program,
            user,
        } = place();
        let nowhere: &[PathBuf] = &[];
        assert_eq!(choose(&program, Some(&user), nowhere).dir, program);
        assert!(!user.exists(), "nothing is made that isn't used");
        // An administrator could write there, and it's still not used.
        let home = choose(&program, Some(&user), std::slice::from_ref(&shared));
        assert_eq!(home.dir, user);
        assert_eq!(home.instead_of, Some(program.clone()));
        // Its name in other letters is the same folder.
        let shouted = PathBuf::from(shared.to_string_lossy().to_uppercase());
        assert_eq!(choose(&program, Some(&user), &[shouted]).dir, user);
        // `Program Files 2` isn't in `Program Files`.
        let other = shared.with_file_name("Program Files 2").join("VIceBench");
        fs::create_dir_all(&other).unwrap();
        assert_eq!(
            choose(&other, Some(&user), std::slice::from_ref(&shared)).dir,
            other
        );
        // The setup installs into the user's own folder.
        assert_eq!(
            choose(&user, Some(&user), std::slice::from_ref(&shared)),
            Home {
                dir: user.clone(),
                instead_of: None
            }
        );
        assert_eq!(choose(&program, None, &[shared]).dir, program);
    }

    /// Or everything would seem gone after one start as administrator.
    #[test]
    fn a_folder_that_refused_is_remembered() {
        let Place {
            _dir,
            program,
            user,
            ..
        } = place();
        let gone = program.join("gone");
        assert_eq!(choose(&gone, Some(&user), &[]).dir, user);
        fs::create_dir_all(&gone).unwrap();
        assert!(can_write(&gone));
        assert_eq!(choose(&gone, Some(&user), &[]).dir, user);
    }

    /// A real folder that Windows refuses to write in.
    #[test]
    #[cfg(windows)]
    fn a_folder_windows_protects_isnt_used() {
        let Place {
            _dir,
            program,
            user,
            ..
        } = place();
        let rights = |change: &[&str]| {
            let done = std::process::Command::new("icacls")
                .arg(&program)
                .args(change)
                .output()
                .unwrap();
            assert!(done.status.success(), "{done:?}");
        };
        put(&program, "vicebench-config.json", "{}");
        // Everyone, by number: the name depends on Windows' language.
        rights(&["/deny", "*S-1-1-0:(WD,AD)"]);
        let (writable, home) = (can_write(&program), choose(&program, Some(&user), &[]));
        let brought = bring(&program, &user);
        rights(&["/remove:d", "*S-1-1-0"]);
        assert!(!writable);
        assert_eq!(home.dir, user);
        assert_eq!(brought, None);
        assert_eq!(read(&user, "vicebench-config.json"), "{}");
    }

    #[test]
    fn everything_comes_along_once_and_replaces_nothing() {
        let Place {
            _dir,
            program,
            user,
            ..
        } = place();
        put(
            &program,
            "vicebench-config.json",
            r#"{"output_dir":"my results","scenes_dir":"..\\..\\Windows","route_pack_dir":""}"#,
        );
        put(&program, "scenes/Städte/Проспект.vmacro.json", "old");
        put(&program, "scenes/both.vmacro.json", "old");
        put(&program, "my results/run 1/run.json", "1");
        put(&program, "presentmon/PresentMon.exe", "x");
        put(&program, "vicebench.exe", "x");
        put(&program, "holiday.jpg", "x");
        put(&user, "scenes/both.vmacro.json", "new");

        assert_eq!(bring(&program, &user), None);
        assert_eq!(read(&user, "scenes/Städte/Проспект.vmacro.json"), "old");
        assert_eq!(read(&user, "my results/run 1/run.json"), "1");
        assert_eq!(read(&user, "presentmon/PresentMon.exe"), "x");
        assert_eq!(read(&user, "scenes/both.vmacro.json"), "new");
        assert!(!user.join("vicebench.exe").exists());
        assert!(!user.join("holiday.jpg").exists());
        assert_eq!(read(&program, "scenes/both.vmacro.json"), "old");

        // Deleted here since: it doesn't come back.
        fs::remove_file(user.join("scenes/Städte/Проспект.vmacro.json")).unwrap();
        assert_eq!(bring(&program, &user), None);
        assert!(!user.join("scenes/Städte/Проспект.vmacro.json").exists());
    }

    #[test]
    fn a_copy_that_was_cut_short_goes_on_later() {
        let Place {
            _dir,
            program,
            user,
            ..
        } = place();
        put(&program, "vicebench-config.json", "{}");
        put(&program, "scenes/a.json", "a");
        put(&program, "benchmark-runs/r/run.json", "r");
        // A file where a folder has to go.
        put(&user, "scenes", "in the way");
        let warning = bring(&program, &user).unwrap();
        assert!(warning.contains("still there"), "{warning}");
        assert_eq!(read(&user, "vicebench-config.json"), "{}");
        assert_eq!(read(&user, "benchmark-runs/r/run.json"), "r");

        fs::remove_file(user.join("scenes")).unwrap();
        put(&user, "scenes/a.json.half", "hal");
        assert_eq!(bring(&program, &user), None);
        assert_eq!(read(&user, "scenes/a.json"), "a");
        assert!(!user.join("scenes/a.json.half").exists());
    }
}
