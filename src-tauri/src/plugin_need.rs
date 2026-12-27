//! Whether the layer in effect needs its plugins installed again. Each layer
//! loads them from a folder of its own, so having them under one says nothing
//! about the next.
//!
//! Somebody who never installed them isn't asked to: a benchmark without scenes
//! goes without.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::{commands::SharedApp, plugin_install};

/// What's wrong with them, the first of these that is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum PluginTrouble {
    /// Two folders the layer reads have them, and both get loaded.
    Twice,
    /// They're there, and what loads them isn't.
    CannotLoad,
    /// Another version of VIceBench put them there.
    Outdated,
    /// Another layer has them, or this one before it became a native build.
    Missing,
    /// Nothing, but the open game started before they were put there.
    NotLoaded,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PluginNeed {
    /// The layer's name.
    pub layer: String,
    pub trouble: PluginTrouble,
}

/// Looks at the folder the layer in effect loads plugins from, off the lock.
/// Returns whether the answer is another than before.
pub fn refresh(app: &SharedApp) -> bool {
    let (layer, folders, game) = {
        let guard = crate::commands::lock_app(app);
        if guard.plugin_install_in_flight {
            return false;
        }
        let layer = guard.config.active_runner();
        let game = guard.monitor.is_attached().then(|| guard.monitor.pid());
        (layer, plugin_install::layer_folders(&guard), game.flatten())
    };
    let started = game.and_then(crate::process_util::started_at);
    let need = layer.zip(folders).and_then(|(layer, folders)| {
        let trouble = trouble_in(&folders)
            .or_else(|| newer_than(&folders.mods, started?).then_some(PluginTrouble::NotLoaded))?;
        Some(PluginNeed {
            layer: layer.display_name().to_string(),
            trouble,
        })
    });
    let mut guard = crate::commands::lock_app(app);
    if guard.config.active_runner() != layer || guard.plugin_need == need {
        return false;
    }
    guard.plugin_need = need;
    true
}

/// Where a layer's plugins are, or could be.
pub struct Folders {
    /// The one that's installed to.
    pub mods: PathBuf,
    /// Another one the same layer reads.
    pub second: Option<PathBuf>,
    /// The other layers' ones, and this one's from before it was a native build.
    pub others: Vec<PathBuf>,
}

fn trouble_in(folders: &Folders) -> Option<PluginTrouble> {
    let mods = &folders.mods;
    let has = plugin_install::has_plugins;
    if !has(mods) {
        return folders
            .others
            .iter()
            .any(|dir| has(dir))
            .then_some(PluginTrouble::Missing);
    }
    if folders.second.as_deref().is_some_and(has) {
        return Some(PluginTrouble::Twice);
    }
    if !plugin_install::can_load(mods) {
        return Some(PluginTrouble::CannotLoad);
    }
    is_outdated(mods).then_some(PluginTrouble::Outdated)
}

/// Whether a plugin was put here after the game started. It still runs the ones
/// from before, which can do less or do it wrong.
fn newer_than(mods: &Path, started: std::time::SystemTime) -> bool {
    // The start is only known to the second.
    let started = started + std::time::Duration::from_secs(1);
    plugin_install::plugin_files(mods).iter().any(|file| {
        std::fs::metadata(file)
            .and_then(|file| file.modified())
            .is_ok_and(|put| put > started)
    })
}

/// Whether a plugin in this folder isn't the one this VIceBench has. They're only
/// read again when a file changed: this is asked every few seconds.
fn is_outdated(mods: &Path) -> bool {
    type Seen = (PathBuf, Vec<Option<(std::time::SystemTime, u64)>>, bool);
    static LAST: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);
    let files = plugin_install::plugin_files(mods);
    let stamps: Vec<_> = files
        .iter()
        .map(|file| {
            let file = std::fs::metadata(file).ok()?;
            Some((file.modified().ok()?, file.len()))
        })
        .collect();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((of, then, outdated)) = &*last
        && of == mods
        && *then == stamps
    {
        return *outdated;
    }
    let outdated = plugin_install::any_outdated(mods);
    *last = Some((mods.to_path_buf(), stamps, outdated));
    outdated
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn put(dir: &Path, files: &[&str]) {
        std::fs::create_dir_all(dir).unwrap();
        for file in files {
            std::fs::write(dir.join(file), b"old").unwrap();
        }
    }

    #[test]
    fn says_what_the_layers_plugins_need() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name).join("mods");
        let folders = Folders {
            mods: at("this"),
            second: Some(at("second")),
            others: vec![at("other")],
        };
        // Never installed anywhere: nobody's asked to.
        assert_eq!(trouble_in(&folders), None);
        put(&at("other"), &["ViceBenchNatives.asi"]);
        assert_eq!(trouble_in(&folders), Some(PluginTrouble::Missing));
        put(
            &at("this"),
            &["ViceBenchNatives.asi", "ViceBenchControl.asi"],
        );
        assert_eq!(trouble_in(&folders), Some(PluginTrouble::CannotLoad));
        put(&at("this"), &["Kerosene.asi", "ViceHook.dll"]);
        put(&dir.path().join("this"), &["xinput1_4.dll"]);
        assert_eq!(trouble_in(&folders), Some(PluginTrouble::Outdated));
        put(&at("second"), &["ViceBenchControl.asi"]);
        assert_eq!(trouble_in(&folders), Some(PluginTrouble::Twice));
    }

    #[test]
    fn plugins_put_there_during_the_game_need_a_restart() {
        use std::time::{Duration, SystemTime};
        let dir = tempfile::tempdir().unwrap();
        let ago = |seconds| SystemTime::now() - Duration::from_secs(seconds);
        assert!(!newer_than(dir.path(), ago(60)));
        put(dir.path(), &["ViceBenchNatives.asi"]);
        assert!(newer_than(dir.path(), ago(60)));
        assert!(!newer_than(dir.path(), SystemTime::now()));
        // This very test is a program that runs.
        let ours = crate::process_util::started_at(std::process::id()).unwrap();
        assert!(ours <= SystemTime::now());
    }
}
