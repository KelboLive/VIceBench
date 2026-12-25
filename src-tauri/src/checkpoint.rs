//! Checkpoint scene-state replay: resolving a checkpointed scene's vehicle
//! and applying its captured starting state into the game through the
//! companion plugins — the blocking, lock-free half of a checkpointed start.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// Resolves a checkpointed scene's vehicle to a model key and pairs it with
/// the Kerosene addon folder — the pure half of [`crate::app::App::checkpoint_prepare`]'s
/// vehicle handling, kept free of `App` state so it can be unit-tested.
///
/// A captured key wins over an authored name; the name goes through the
/// verified catalog ([`crate::vehicle_catalog::resolve`], cheap enough to run
/// under the state lock). A name that can't be resolved is a hard error,
/// recorded so the confirm row reports it instead of silently spawning
/// nothing. A resolved key with no addon folder configured is reported the
/// same way — the spawn can't happen, and the bare-plugin scene-state step
/// is unaffected either way. The two outputs are mutually exclusive: a
/// spawnable `vehicle` and a `vehicle_unavailable` reason never coexist.
const VEHICLE_AHEAD: f32 = 5.0;

/// A resolved vehicle ready to spawn: (addon_dir, model_key, x, y, z, heading).
pub(crate) type VehicleSpawn = (PathBuf, u64, f32, f32, f32, f32);

pub(crate) fn resolve_checkpoint_vehicle(
    state: &crate::input_macro::SceneState,
    addon_dir: Option<PathBuf>,
) -> (Option<VehicleSpawn>, Option<String>) {
    // The companion plugin puts the player in this one itself.
    if state.seated && state.vehicle_model_key.is_some() {
        return (None, None);
    }
    let mut vehicle_unavailable: Option<String> = None;
    let mut resolved_key = state.vehicle_model_key;
    if resolved_key.is_none()
        && let Some(name) = state
            .vehicle_name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
    {
        match crate::vehicle_catalog::resolve(name) {
            Ok(key) => resolved_key = Some(key),
            Err(e) => {
                vehicle_unavailable = Some(format!(
                    "the scene's vehicle \"{name}\" couldn't be resolved: {e}"
                ))
            }
        }
    }

    let vehicle = match resolved_key {
        Some(key) => {
            if vehicle_unavailable.is_none() && addon_dir.is_none() {
                vehicle_unavailable = Some(crate::plugin_install::needs_plugin(
                    "the scene's vehicle",
                    crate::plugin_install::KEROSENE,
                ));
            }
            // In front of the player, not on top of them. A heading of 0 is
            // north, growing to the west.
            let x = state.x - VEHICLE_AHEAD * state.heading.sin();
            let y = state.y + VEHICLE_AHEAD * state.heading.cos();
            addon_dir.map(|dir| (dir, key, x, y, state.z, state.heading))
        }
        None => None,
    };
    (vehicle, vehicle_unavailable)
}

/// Whether a scene's captured state carries a vehicle that can only be spawned
/// through the Kerosene addon — the one scene-setup dependency the app actually
/// enforces (Phase 2). Pure and lock-free so the scene list can flag it upfront,
/// instead of letting the vehicle step fail at checkpoint-apply time.
///
/// True when the scene state carries a vehicle (a captured model key, or a
/// non-empty authored name) AND no Kerosene addon folder is configured. A scene
/// with no vehicle, or one with the addon folder set, is false. This mirrors the
/// addon half of [`resolve_checkpoint_vehicle`]: the bare-plugin scene-state step
/// (teleport/weather/weapon) is unaffected either way, so this flags only the
/// vehicle gap.
pub(crate) fn vehicle_needs_kerosene(
    state: &crate::input_macro::SceneState,
    addon_dir: Option<&Path>,
) -> bool {
    if state.seated {
        return false;
    }
    let has_vehicle = state.vehicle_model_key.is_some()
        || state
            .vehicle_name
            .as_deref()
            .is_some_and(|n| !n.trim().is_empty());
    has_vehicle && addon_dir.is_none()
}

/// Resolves a checkpointed scene's weapon to its 32-bit item-catalog hash —
/// the pure half of [`crate::app::App::checkpoint_prepare`]'s weapon handling,
/// mirroring [`resolve_checkpoint_vehicle`].
///
/// A captured hash wins over an authored name; the name goes through the
/// verified catalog ([`crate::weapon_catalog::resolve`], cheap enough to run
/// under the state lock). A name that can't be resolved is a hard error,
/// recorded so the confirm row reports it instead of silently equipping
/// nothing. Unlike the vehicle, no addon folder is needed: the bare plugin's
/// `give_weapon` arms any verified hash. Unique variants are NOT armable by a
/// single give (see [`crate::weapon_catalog`]'s module docs), so their names
/// land in the reason too — it names the base weapon to arm instead. The two
/// outputs are mutually exclusive: an armable `hash` and a
/// `weapon_unavailable` reason never coexist.
///
/// Returns (resolved hash, unavailability reason).
pub(crate) fn resolve_checkpoint_weapon(
    state: &crate::input_macro::SceneState,
) -> (Option<u32>, Option<String>) {
    let mut weapon_unavailable: Option<String> = None;
    let mut resolved_hash = state.weapon_hash;
    if resolved_hash.is_none()
        && let Some(name) = state
            .weapon_name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
    {
        match crate::weapon_catalog::resolve(name) {
            Ok(hash) => resolved_hash = Some(hash),
            Err(e) => {
                weapon_unavailable = Some(format!(
                    "the scene's weapon \"{name}\" couldn't be resolved: {e}"
                ));
            }
        }
    }
    (resolved_hash, weapon_unavailable)
}

/// Everything a checkpointed start needs to replay its captured scene state into
/// the game, extracted from [`crate::app::App`] so the blocking plugin round-trip can run
/// WITHOUT the global state lock (H1). Only built when there's something to
/// attempt — a plugin folder is configured and the scene has a captured state.
pub struct CheckpointApply {
    /// The [`crate::app::App::checkpoint_gen`] value this attempt was prepared under, so
    /// [`crate::app::App::checkpoint_finish`] can tell whether the attempt is still the
    /// current one after the unlocked round-trip — a Cancel or a newer Start
    /// bumps the counter past this value, invalidating the attempt.
    pub epoch: u64,
    pub vicehook_dir: Option<PathBuf>,
    pub scene_state: crate::input_macro::SceneState,
    /// Kerosene respawn of the scene's captured vehicle, if it has one and the
    /// addon folder is configured: (addon_dir, model_key, x, y, z, heading).
    pub vehicle: Option<VehicleSpawn>,
    /// Set when the scene declares a vehicle that can't be spawned this attempt:
    /// either its authored name didn't resolve to a model key, or the Kerosene
    /// addon folder isn't configured. Carried so [`apply_checkpoint`] turns the
    /// otherwise-`Ok` result into a clear `Err` instead of silently skipping the
    /// vehicle (the bare-plugin scene-state step is unaffected).
    pub vehicle_unavailable: Option<String>,
    /// Set when the scene declares a weapon that can't be armed this attempt:
    /// its authored name didn't resolve through the verified catalog (unknown
    /// name, or a unique variant that only Kerosene can fit onto its base gun —
    /// see [`crate::weapon_catalog`]). Unlike the vehicle, no addon folder is
    /// needed: the bare plugin's `give_weapon` arms any verified hash, so the
    /// resolved hash is written into [`Self::scene_state`]'s `weapon_hash` and
    /// [`crate::vicehook_plugin::apply_scene_state`] gives it as part of the
    /// scene-state step. This reason is carried so [`apply_checkpoint`] turns
    /// the otherwise-`Ok` result into a clear `Err` instead of silently giving
    /// no weapon. Mutually exclusive with an armed weapon: when it's `Some`,
    /// `scene_state.weapon_hash` stays `None`.
    pub weapon_unavailable: Option<String>,
    /// The game was only just launched: it may still be loading, with nobody
    /// in it to put in place (see [`wait_for_game`]).
    pub wait_for_game: bool,
    /// A flight planned on the map that still needs its heights: the scene's
    /// name and its stops.
    pub survey: Option<(String, Vec<crate::input_macro::CamWaypoint>)>,
}

/// Everything a start does in the game before the measuring begins, off the
/// lock. A flight's heights come first: measuring them moves the player.
pub fn set_up(
    app: &std::sync::Mutex<crate::app::App>,
    apply: &CheckpointApply,
) -> Result<(), String> {
    let lock = || app.lock().unwrap_or_else(|e| e.into_inner());
    let wanted = || lock().checkpoint_gen == apply.epoch;
    wait_for_game(apply, wanted)?;
    if let (Some((name, stops)), Some(dir)) = (&apply.survey, &apply.vicehook_dir) {
        let found = crate::ground_survey::survey(dir, stops, wanted)
            .map_err(|e| format!("couldn't measure the ground for this flight: {e:#}"))?;
        lock().keep_heights(name, &found);
    }
    apply_checkpoint(apply)
}

/// [`set_up`] on a thread of its own: it takes seconds, and minutes when the game
/// is still loading. The apply has to be marked as in flight already.
pub fn set_up_on_a_thread(app: &crate::commands::SharedApp, apply: CheckpointApply) {
    let shared = app.clone();
    let epoch = apply.epoch;
    let finish = move |app: &crate::commands::SharedApp, result| {
        // Dropped there when it was called off in the meantime.
        crate::commands::lock_app(app).checkpoint_finish(epoch, result);
    };
    let carry_out = move || {
        let result = set_up(&shared, &apply);
        finish(&shared, result);
    };
    if let Err(e) = std::thread::Builder::new()
        .name("vicebench-scene-setup".into())
        .spawn(carry_out)
    {
        finish(app, Err(format!("couldn't start a thread: {e}")));
    }
}

/// How long a game that's up gets to have a player in it.
const LOAD_TIMEOUT: Duration = Duration::from_secs(180);

/// Waits until the companion plugin can see the player, which is when the game
/// has finished loading. `wanted` is asked now and then whether anyone is still
/// waiting for this.
pub fn wait_for_game(apply: &CheckpointApply, wanted: impl Fn() -> bool) -> Result<(), String> {
    let Some(dir) = apply
        .vicehook_dir
        .as_deref()
        .filter(|_| apply.wait_for_game)
    else {
        return Ok(());
    };
    let started = Instant::now();
    loop {
        match crate::vicehook_plugin::get_position(dir) {
            Ok(_) => return Ok(()),
            Err(_) if !wanted() => return Err("called off".to_string()),
            Err(e) if started.elapsed() > LOAD_TIMEOUT => {
                return Err(format!(
                    "the game is open, but there was no sign of the player for {} minutes: {e:#}",
                    LOAD_TIMEOUT.as_secs() / 60
                ));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

/// Replays a checkpointed scene's captured starting state into the game:
/// position/weather/wanted level/weapon/god mode via the bare ViceBenchNatives
/// plugin, then — if the scene also captured a vehicle — respawns that exact
/// vehicle via the Kerosene addon. Stops at the first failure, same as
/// [`crate::vicehook_plugin::apply_scene_state`]. This is the blocking file-poll
/// half of a checkpointed start; callers run it with the App lock RELEASED so a
/// slow/absent plugin can't freeze telemetry and the rest of the command surface.
///
/// After the scene-state call succeeds it also verifies the landing actually
/// took (Gap #5): the plugin reporting success isn't proof the teleport landed,
/// so the player's position is read back and compared against the captured spot
/// within tolerance. That verification is NON-FATAL for the vehicle step — a
/// failed landing is still reported as the apply's `Err`, but the vehicle spawn
/// (independent of where the player ended up) still runs. A scene that declares
/// a vehicle that can't be spawned (unresolved name, or no addon folder) is
/// reported explicitly via [`CheckpointApply::vehicle_unavailable`] instead of
/// being silently skipped.
pub fn apply_checkpoint(apply: &CheckpointApply) -> Result<(), String> {
    let mut result: Result<(), String> = Ok(());
    // Whether the bare-plugin scene-state call itself failed. It gates the
    // vehicle step (stop-at-first-failure ordering); a position-verification
    // failure does NOT gate it, since the spawn is independent of where the
    // player ended up.
    let mut scene_state_failed = false;
    if let Some(dir) = &apply.vicehook_dir {
        match crate::vicehook_plugin::apply_scene_state(dir, &apply.scene_state) {
            Ok(()) => result = verify_scene_landed(dir, &apply.scene_state),
            Err(e) => {
                scene_state_failed = true;
                result = Err(format!("{e:#}"));
            }
        }
    }
    // Vehicle step. Skipped only when the scene-state call itself failed; a
    // verification failure does not skip it.
    if !scene_state_failed {
        // The scene declares a weapon that can't be armed this attempt
        // (unresolved name, or a unique variant only Kerosene can fit onto its
        // base gun): report it explicitly rather than silently giving nothing.
        // The weapon is part of the scene-state step, so it's checked before the
        // vehicle step; `result.is_ok()` keeps a scene-state error primary.
        if let Some(reason) = &apply.weapon_unavailable
            && result.is_ok()
        {
            result = Err(reason.clone());
        }
        // The scene declares a vehicle that can't be spawned this attempt
        // (unresolved name, or no addon folder configured): report it explicitly
        // rather than silently skipping the vehicle.
        if let Some(reason) = &apply.vehicle_unavailable
            && result.is_ok()
        {
            result = Err(reason.clone());
        }
        if let Some((addon_dir, key, x, y, z, heading)) = &apply.vehicle {
            let spawned =
                crate::kerosene_addon_plugin::spawn_vehicle(addon_dir, *key, *x, *y, *z, *heading)
                    .map_err(|e| format!("{e:#}"));
            if result.is_ok() {
                result = spawned;
            }
        }
    }
    result
}

/// Position tolerance for the "did the scene actually land?" check (Gap #5).
/// The plugin's teleport is instant, so a landed player should be essentially
/// exactly at the captured spot; 2.0 units of slack absorbs f32 round-trip
/// noise and a nudge from the game's own physics on the first frame.
const POSITION_TOLERANCE: f32 = 2.0;
/// The plugin looks for a road up to 120 m away.
const ROAD_TOLERANCE: f32 = 125.0;
/// Heading slack in radians (~8.6°): the game's heading can drift slightly
/// between the teleport and the read-back, and a capture a hair off still reads
/// as "facing the right way".
const HEADING_TOLERANCE: f32 = 0.15;

/// 3D distance between two (x, y, z) positions; the heading component of the
/// tuples is ignored.
fn position_distance(a: &(f32, f32, f32, f32), b: &(f32, f32, f32, f32)) -> f32 {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    let dz = a.2 - b.2;
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// Smallest absolute angle between two headings, wrapping across ±π so that
/// e.g. 3.1 and -3.1 read as ~0.2 apart rather than ~6.2.
fn heading_delta(a: f32, b: f32) -> f32 {
    let tau = 2.0 * std::f32::consts::PI;
    let d = (a - b).abs() % tau;
    if d > std::f32::consts::PI { tau - d } else { d }
}

/// True when the player's actual (x, y, z, heading) is within tolerance of the
/// scene's captured (x, y, z, heading): position within [`POSITION_TOLERANCE`]
/// units AND heading within [`HEADING_TOLERANCE`] radians.
fn position_landed(expected: &(f32, f32, f32, f32), actual: &(f32, f32, f32, f32)) -> bool {
    position_distance(expected, actual) <= POSITION_TOLERANCE
        && heading_delta(expected.3, actual.3) <= HEADING_TOLERANCE
}

/// Reads the player's position back through the bare plugin and confirms it
/// matches the scene's captured start (Gap #5). Turns an otherwise-`Ok` scene
/// apply into a clear `Err` when the player didn't actually land where the scene
/// says it should.
fn verify_scene_landed(dir: &Path, scene: &crate::input_macro::SceneState) -> Result<(), String> {
    let expected = (scene.x, scene.y, scene.z, scene.heading);
    match crate::vicehook_plugin::get_position(dir) {
        Ok(actual) => {
            // A map position has no height, and lands on whatever is there. A
            // drive planned on the map starts on the nearest road.
            let landed = if scene.height_unknown() {
                let slack = if scene.seated {
                    ROAD_TOLERANCE
                } else {
                    POSITION_TOLERANCE
                };
                (expected.0 - actual.0).hypot(expected.1 - actual.1) <= slack
            } else {
                position_landed(&expected, &actual)
            };
            if landed {
                Ok(())
            } else {
                let d = position_distance(&expected, &actual);
                Err(format!(
                    "scene setup didn't land — player is {d:.1} units from the captured position; set it up manually"
                ))
            }
        }
        Err(e) => Err(format!(
            "scene setup didn't land — couldn't read the player's position back to verify: {e:#}"
        )),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Gap #5 tolerance check: a player who landed essentially at the captured
    /// spot (within f32 noise) counts as landed.
    #[test]
    fn position_landed_accepts_a_spot_within_tolerance() {
        let expected = (100.0, 200.0, 30.0, 1.5);
        // ~0.8 units away and 0.05 rad off — well inside both tolerances.
        let actual = (100.5, 200.5, 30.4, 1.55);
        assert!(position_landed(&expected, &actual));
    }

    /// A player who landed far from the captured position is NOT landed.
    #[test]
    fn position_landed_rejects_a_spot_beyond_tolerance() {
        let expected = (100.0, 200.0, 30.0, 1.5);
        let actual = (110.0, 200.0, 30.0, 1.5); // 10 units away, heading fine
        assert!(!position_landed(&expected, &actual));
    }

    /// Position within tolerance but heading off by more than the slack is NOT
    /// landed — the scene faces the wrong way.
    #[test]
    fn position_landed_rejects_a_heading_beyond_tolerance() {
        let expected = (100.0, 200.0, 30.0, 1.5);
        let actual = (100.0, 200.0, 30.0, 2.0); // 0.5 rad off (> 0.15)
        assert!(!position_landed(&expected, &actual));
    }

    /// Heading wraps across ±π: 3.0 and -3.0 sit on opposite sides of the
    /// boundary but point the same way, so the gap is ~0.28 rad, not ~6.0.
    #[test]
    fn heading_delta_wraps_across_pi() {
        let d = heading_delta(3.0, -3.0);
        assert!(d > 0.2 && d < 0.3, "expected ~0.28, got {d}");
        // Identical headings are zero apart.
        assert_eq!(heading_delta(1.0, 1.0), 0.0);
    }

    /// The distance helper measures the 3D gap and ignores heading.
    #[test]
    fn position_distance_is_3d_and_ignores_heading() {
        let a = (0.0, 0.0, 0.0, 9.9);
        let b = (3.0, 4.0, 0.0, 0.1);
        assert_eq!(position_distance(&a, &b), 5.0);
    }

    // ── checkpoint vehicle resolution ───────────────────────────────────

    /// A captured key is taken as-is — the authored name is never consulted,
    /// so even a garbage name alongside a captured key changes nothing.
    #[test]
    fn a_captured_vehicle_key_wins_over_the_authored_name() {
        let addon_dir = PathBuf::from("kerosene-addons");
        let state = crate::input_macro::SceneState {
            vehicle_model_key: Some(0x96F79E5E3405B7E9),
            vehicle_name: Some("definitely not a vehicle".to_string()),
            x: 1.0,
            y: 2.0,
            z: 3.0,
            heading: 0.5,
            ..Default::default()
        };

        let (vehicle, unavailable) = resolve_checkpoint_vehicle(&state, Some(addon_dir.clone()));
        let (dir, key, x, y, z, heading) = vehicle.expect("a vehicle to spawn");
        assert_eq!((dir, key), (addon_dir, 0x96F79E5E3405B7E9));
        // In front of the player, facing the way they face.
        assert!((x - (1.0 - VEHICLE_AHEAD * 0.5_f32.sin())).abs() < 0.001);
        assert!((y - (2.0 + VEHICLE_AHEAD * 0.5_f32.cos())).abs() < 0.001);
        assert_eq!((z, heading), (3.0, 0.5));
        assert!(
            unavailable.is_none(),
            "a captured key never needs a name lookup, so nothing can fail"
        );
    }

    /// A name-only scene resolves through the verified catalog — trimmed and
    /// case-insensitive — and the resolved key pairs with the addon folder.
    #[test]
    fn an_authored_name_resolves_through_the_verified_catalog() {
        let addon_dir = PathBuf::from("kerosene-addons");
        let state = crate::input_macro::SceneState {
            vehicle_name: Some("  COQUETTE4  ".to_string()),
            ..Default::default()
        };

        let (vehicle, unavailable) = resolve_checkpoint_vehicle(&state, Some(addon_dir.clone()));
        let expected_key = crate::vehicle_catalog::resolve("coquette4").unwrap();
        assert_eq!(
            vehicle.map(|v| v.1),
            Some(expected_key),
            "the name resolves to the catalog's verified key"
        );
        assert!(unavailable.is_none());
    }

    /// A name that isn't in the catalog at all is a hard error, not a silent
    /// skip: no spawn, and a reason carrying the name.
    #[test]
    fn an_unresolvable_vehicle_name_is_reported_not_spawned() {
        let state = crate::input_macro::SceneState {
            vehicle_name: Some("not_a_real_vehicle_xyz".to_string()),
            ..Default::default()
        };

        let (vehicle, unavailable) =
            resolve_checkpoint_vehicle(&state, Some(PathBuf::from("kerosene-addons")));
        assert!(vehicle.is_none());
        let reason = unavailable.expect("an unresolvable name must be reported");
        assert!(
            reason.contains("not_a_real_vehicle_xyz"),
            "the reason carries the name: {reason}"
        );
    }

    /// A resolved key with no addon folder configured can't spawn: reported
    /// explicitly (the bare-plugin scene-state step is unaffected).
    #[test]
    fn a_resolved_key_without_an_addon_folder_is_reported() {
        let state = crate::input_macro::SceneState {
            vehicle_model_key: Some(0x96F79E5E3405B7E9),
            ..Default::default()
        };

        let (vehicle, unavailable) = resolve_checkpoint_vehicle(&state, None);
        assert!(vehicle.is_none());
        let reason = unavailable.expect("a missing addon folder must be reported");
        assert!(
            reason.contains("needs Kerosene"),
            "the reason says what's missing: {reason}"
        );
    }

    /// No vehicle declared at all — including a blank/whitespace-only name,
    /// which is not a vehicle — spawns nothing and reports nothing, whether
    /// or not the addon folder is configured.
    #[test]
    fn no_declared_vehicle_yields_neither_a_spawn_nor_a_reason() {
        let mut state = crate::input_macro::SceneState::default();
        let (vehicle, unavailable) =
            resolve_checkpoint_vehicle(&state, Some(PathBuf::from("kerosene-addons")));
        assert!(vehicle.is_none());
        assert!(unavailable.is_none());

        state.vehicle_name = Some("   ".to_string());
        let (vehicle, unavailable) = resolve_checkpoint_vehicle(&state, None);
        assert!(vehicle.is_none());
        assert!(unavailable.is_none(), "a blank name is no vehicle at all");
    }

    /// The two outputs are mutually exclusive in every case: a spawnable
    /// vehicle and an unavailability reason never coexist.
    #[test]
    fn a_spawn_and_an_unavailability_reason_never_coexist() {
        let addon_dir = Some(PathBuf::from("kerosene-addons"));
        let cases = [
            // (captured key, authored name)
            (Some(0x96F79E5E3405B7E9), None::<&str>),
            (None, Some("coquette4")),
            (None, Some("not_a_real_vehicle_xyz")),
            (None, None),
        ];
        for (key, name) in cases {
            let state = crate::input_macro::SceneState {
                vehicle_model_key: key,
                vehicle_name: name.map(str::to_string),
                ..Default::default()
            };
            let (vehicle, unavailable) = resolve_checkpoint_vehicle(&state, addon_dir.clone());
            assert!(
                vehicle.is_none() || unavailable.is_none(),
                "a spawn and an unavailability reason must never coexist (key {key:?}, name {name:?})"
            );
        }
        // The addon-folder-missing case too: exactly one of the two is set.
        let state = crate::input_macro::SceneState {
            vehicle_model_key: Some(0x96F79E5E3405B7E9),
            ..Default::default()
        };
        let (vehicle, unavailable) = resolve_checkpoint_vehicle(&state, None);
        assert!(vehicle.is_none() && unavailable.is_some());
    }

    // ── scene-setup vehicle flag (Phase 2) ─────────────────────────────

    /// A scene carrying a vehicle with no addon folder configured is flagged —
    /// the vehicle step would fail at apply time, so the scene list says so
    /// upfront. Both a captured key and an authored name count.
    #[test]
    fn a_vehicle_scene_without_an_addon_folder_is_flagged() {
        let keyed = crate::input_macro::SceneState {
            vehicle_model_key: Some(0x96F79E5E3405B7E9),
            ..Default::default()
        };
        assert!(vehicle_needs_kerosene(&keyed, None));

        let named = crate::input_macro::SceneState {
            vehicle_name: Some("coquette4".to_string()),
            ..Default::default()
        };
        assert!(vehicle_needs_kerosene(&named, None));
    }

    /// With the addon folder configured the flag clears — the vehicle can spawn.
    #[test]
    fn a_vehicle_scene_with_an_addon_folder_is_not_flagged() {
        let state = crate::input_macro::SceneState {
            vehicle_model_key: Some(0x96F79E5E3405B7E9),
            ..Default::default()
        };
        assert!(!vehicle_needs_kerosene(
            &state,
            Some(Path::new("kerosene-addons"))
        ));
    }

    /// No vehicle — including a blank/whitespace-only name — is never flagged,
    /// whether or not the addon folder is configured. The flag tracks the real
    /// dependency, not a declared string.
    #[test]
    fn a_scene_without_a_vehicle_is_never_flagged() {
        let mut state = crate::input_macro::SceneState::default();
        assert!(!vehicle_needs_kerosene(&state, None));

        state.vehicle_name = Some("   ".to_string());
        assert!(
            !vehicle_needs_kerosene(&state, None),
            "a blank name is no vehicle, so nothing to flag"
        );
    }

    // ── checkpoint weapon resolution ───────────────────────────────────

    /// A captured hash is taken as-is — the authored name is never consulted,
    /// so even a garbage name alongside a captured hash changes nothing. (The
    /// weapon needs no addon folder: the bare plugin's `give_weapon` arms any
    /// verified hash.)
    #[test]
    fn a_captured_weapon_hash_wins_over_the_authored_name() {
        let state = crate::input_macro::SceneState {
            weapon_hash: Some(0x63701876),
            weapon_name: Some("definitely not a weapon".to_string()),
            ..Default::default()
        };

        let (hash, unavailable) = resolve_checkpoint_weapon(&state);
        assert_eq!(hash, Some(0x63701876));
        assert!(
            unavailable.is_none(),
            "a captured hash never needs a name lookup, so nothing can fail"
        );
    }

    /// A name-only scene resolves through the verified catalog — trimmed and
    /// case-insensitive — to the weapon's own verified hash.
    #[test]
    fn an_authored_weapon_name_resolves_through_the_verified_catalog() {
        let state = crate::input_macro::SceneState {
            weapon_name: Some("  DUKE 1922  ".to_string()),
            ..Default::default()
        };

        let (hash, unavailable) = resolve_checkpoint_weapon(&state);
        let expected = crate::weapon_catalog::resolve("Duke 1922").unwrap();
        assert_eq!(
            hash,
            Some(expected),
            "the name resolves to the catalog's verified hash"
        );
        assert!(unavailable.is_none());
    }

    /// A name that isn't in the catalog at all is a hard error, not a silent
    /// skip: no weapon, and a reason carrying the name.
    #[test]
    fn an_unresolvable_weapon_name_is_reported_not_armed() {
        let state = crate::input_macro::SceneState {
            weapon_name: Some("not_a_real_weapon_xyz".to_string()),
            ..Default::default()
        };

        let (hash, unavailable) = resolve_checkpoint_weapon(&state);
        assert!(hash.is_none());
        let reason = unavailable.expect("an unresolvable name must be reported");
        assert!(
            reason.contains("not_a_real_weapon_xyz"),
            "the reason carries the name: {reason}"
        );
    }

    /// A unique variant is NOT armable by a single give (see the catalog's
    /// module docs): its name is reported, and the reason points at the base
    /// weapon to arm instead. Self-verifying: the test only makes sense while
    /// the catalog really treats this name as a variant.
    #[test]
    fn a_unique_variant_weapon_name_is_reported_with_its_base_weapon() {
        assert!(
            crate::weapon_catalog::resolve("The Silver 1922").is_err(),
            "The Silver 1922 must be a unique variant, not an armable weapon"
        );
        let state = crate::input_macro::SceneState {
            weapon_name: Some("The Silver 1922".to_string()),
            ..Default::default()
        };

        let (hash, unavailable) = resolve_checkpoint_weapon(&state);
        assert!(hash.is_none());
        let reason = unavailable.expect("a unique variant must be reported, not armed");
        assert!(
            reason.contains("Duke 1922"),
            "the reason names the base weapon to arm instead: {reason}"
        );
    }

    /// No weapon declared at all — including a blank/whitespace-only name,
    /// which is not a weapon — yields neither a hash nor a reason.
    #[test]
    fn no_declared_weapon_yields_neither_a_hash_nor_a_reason() {
        let mut state = crate::input_macro::SceneState::default();
        let (hash, unavailable) = resolve_checkpoint_weapon(&state);
        assert!(hash.is_none());
        assert!(unavailable.is_none());

        state.weapon_name = Some("   ".to_string());
        let (hash, unavailable) = resolve_checkpoint_weapon(&state);
        assert!(hash.is_none());
        assert!(unavailable.is_none(), "a blank name is no weapon at all");
    }

    /// The two outputs are mutually exclusive in every case: an armable hash
    /// and an unavailability reason never coexist.
    #[test]
    fn a_resolved_weapon_and_an_unavailability_reason_never_coexist() {
        let cases = [
            // (captured hash, authored name)
            (Some(0x63701876), None::<&str>),
            (None, Some("Duke 1922")),
            (None, Some("The Silver 1922")),
            (None, Some("not_a_real_weapon_xyz")),
            (None, None),
        ];
        for (hash, name) in cases {
            let state = crate::input_macro::SceneState {
                weapon_hash: hash,
                weapon_name: name.map(str::to_string),
                ..Default::default()
            };
            let (resolved, unavailable) = resolve_checkpoint_weapon(&state);
            assert!(
                resolved.is_none() || unavailable.is_none(),
                "an armable hash and an unavailability reason must never coexist (hash {hash:?}, name {name:?})"
            );
        }
    }
}
