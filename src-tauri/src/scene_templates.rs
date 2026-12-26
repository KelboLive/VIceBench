//! Built-in blueprints for the three reference benchmark scenes
//! (`docs/scene-pack.md`), surfaced right on the Scenes tab so recording
//! one doesn't require a separate doc open in another window. Picking a
//! template only pre-fills name/category/requires and shows its setup
//! checklist — it changes nothing about how recording itself works.
//!
//! The templates above describe *how to record* a reference scene by
//! hand. [`install_reference_pack`] is the other half: once someone has
//! actually recorded them, dropping the resulting `.vmacro.json` files
//! into a `reference-scenes` folder in [`crate::data_home`] (see
//! `reference-scenes/README.md`) lets every other install of
//! vicebench pick them up with one click, instead of everyone
//! re-recording the same three scenes themselves.

use std::path::Path;

use anyhow::{Context, Result};

use crate::input_macro::Macro;

pub struct SceneTemplate {
    pub name: &'static str,
    pub category: &'static str,
    pub requires: &'static [&'static str],
    /// What stresses the scene is meant to isolate — shown as a
    /// one-line reminder above the checklist.
    pub targets: &'static str,
    /// Ordered setup steps to do *before* hitting Start recording (or
    /// pressing the hotkey). Kept short — the full rationale for each
    /// is in `docs/scene-pack.md`.
    pub checklist: &'static [&'static str],
}

pub const SCENE_TEMPLATES: &[SceneTemplate] = &[
    SceneTemplate {
        name: "Fast Highway Driving",
        category: "Driving (CPU+GPU)",
        requires: &["Kerosene"],
        targets: "Vehicle physics, traffic AI, world streaming, and motion/lighting at speed.",
        checklist: &[
            "Teleport to your highway bookmark (a long, varied loop — bridges/tunnels/elevation help).",
            "Set a fixed weather + time-of-day preset.",
            "Spawn a fast vehicle; consider indestructible so a crash doesn't end the run early.",
            "Leave normal traffic density alone — it's part of what this scene measures.",
            "Drive a continuous 60–90s loop, favoring routes with real traffic rather than empty straightaways.",
        ],
    },
    SceneTemplate {
        name: "Mayhem",
        category: "Mayhem (CPU-heavy, riot+explosives)",
        requires: &["Kerosene"],
        targets: "Simultaneous combat AI, physics (explosions/ragdolls), and particle/lighting load.",
        checklist: &[
            "Teleport to a dense urban bookmark.",
            "Set a fixed weather + time-of-day preset.",
            "Trigger Kerosene's riot mode (Mass world).",
            "Equip explosive or incendiary rounds from the Weapons menu.",
            "60–90s of continuous chaos — fire into the rioting crowd, ideally catching a vehicle or two in it.",
        ],
    },
    SceneTemplate {
        name: "Crowded City Walkthrough",
        category: "Crowd (GPU-heavy)",
        requires: &[],
        targets: "Pedestrian/crowd AI and animation, and dense character rendering — isolated from driving/combat.",
        checklist: &[
            "Teleport to the busiest pedestrian bookmark (a market/downtown core, not a street).",
            "Set a fixed weather + time-of-day preset — midday is usually busiest.",
            "Don't freeze/clear NPCs — crowd density is exactly what's under test.",
            "On foot, not in a vehicle, so the camera stays in the dense area rather than driving past it.",
            "Walk a weaving 60–90s route that keeps many pedestrians on screen.",
        ],
    },
];

/// Copies every bundled `.vmacro.json` in `pack_dir` into `scenes_dir`,
/// skipping (not overwriting) any scene whose target file is already taken —
/// recording your own version of "Mayhem" and keeping it is more useful
/// than silently clobbering it with the shipped one. Returns
/// `(installed, skipped_names)`. A missing or empty `pack_dir` is not
/// an error — it just means this build doesn't have any reference
/// scenes bundled yet, which is the common case until someone records
/// and commits them.
pub fn install_reference_pack(pack_dir: &Path, scenes_dir: &Path) -> Result<(usize, Vec<String>)> {
    if !pack_dir.is_dir() {
        return Ok((0, Vec::new()));
    }
    std::fs::create_dir_all(scenes_dir)
        .with_context(|| format!("creating {}", scenes_dir.display()))?;

    let mut installed = 0usize;
    let mut skipped = Vec::new();
    let entries =
        std::fs::read_dir(pack_dir).with_context(|| format!("reading {}", pack_dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json")
            || !path.to_string_lossy().ends_with(".vmacro.json")
        {
            continue;
        }
        let mut bundled = Macro::load(&path)
            .with_context(|| format!("reading bundled scene {}", path.display()))?;
        // Anything shipped in the reference pack IS a reference scene, so stamp
        // the flag even if the bundled file predates it (or was hand-edited) —
        // that keeps the suite running it regardless of its stored name. See
        // `Macro::reference`.
        bundled.reference = true;
        // Skip by the SAME filename `Macro::save` will write
        // (`sanitize_filename`), not by the stored name: two different names
        // can sanitize to one filename ("Race 1" and "Race_1" both become
        // "Race_1"), so a name-only check would let a colliding scene fall
        // through to `save`, which bails on the collision and — via `?` —
        // aborts the WHOLE pack (M7). A taken target file means either the
        // user already saved this exact scene (keep theirs) or a differently
        // named scene occupies the slot (don't clobber, don't abort): skip
        // either, so one collision never sinks the rest of the pack.
        let target = scenes_dir.join(format!(
            "{}.vmacro.json",
            crate::input_macro::sanitize_filename(&bundled.name)
        ));
        if target.exists() {
            skipped.push(bundled.name);
            continue;
        }
        bundled.save(scenes_dir)?;
        installed += 1;
    }
    Ok((installed, skipped))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::install_reference_pack;
    use crate::input_macro::Macro;

    /// M7 regression: a bundled scene whose name sanitizes onto a file a
    /// DIFFERENTLY-named user scene already occupies must be skipped, not
    /// abort the whole pack. Pre-fix the skip check keyed off the stored name
    /// ("Race_1" isn't in {"Race 1"}), so the scene fell through to
    /// `Macro::save`, which bails on the collision and — via `?` — sank every
    /// other bundled scene in the pack. Post-fix the skip keys off the target
    /// filename, so the collision is skipped and the rest still install.
    #[test]
    fn a_colliding_bundled_scene_is_skipped_not_fatal_to_the_whole_pack() {
        let scenes = tempfile::tempdir().unwrap();
        let pack = tempfile::tempdir().unwrap();

        // The user already saved "Race 1", which lands in Race_1.vmacro.json.
        Macro {
            name: "Race 1".to_string(),
            ..Default::default()
        }
        .save(scenes.path())
        .unwrap();

        // The pack ships "Race_1" — a DIFFERENT name that sanitizes onto the
        // same file — plus a clean "Mayhem" that must still install.
        Macro {
            name: "Race_1".to_string(),
            ..Default::default()
        }
        .save(pack.path())
        .unwrap();
        Macro {
            name: "Mayhem".to_string(),
            ..Default::default()
        }
        .save(pack.path())
        .unwrap();

        let (installed, skipped) = install_reference_pack(pack.path(), scenes.path()).unwrap();

        assert_eq!(installed, 1, "only the non-colliding scene may install");
        assert_eq!(
            skipped,
            vec!["Race_1".to_string()],
            "the collision is skipped, reported by its bundled name"
        );
        // The user's "Race 1" is untouched, and "Mayhem" landed.
        let mut names: Vec<String> = Macro::list(scenes.path())
            .into_iter()
            .map(|(_, m)| m.name)
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec!["Mayhem".to_string(), "Race 1".to_string()],
            "the user's scene survives and the clean scene installs"
        );
    }
}
