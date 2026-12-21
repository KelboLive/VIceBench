//! Run matrix generator (Phase 3c): cross a scene with a set of weather
//! conditions and a repetition count to produce the queue entries a matrix
//! suite runs — VIrage-style passes. Pure and deterministic (no I/O, no `App`
//! state), so the whole matrix shape is unit-testable without a game, a
//! plugin, or the monitor.
//!
//! The condition surface is deliberately limited to what the companion plugin
//! can actually set: **weather** (via `set_weather`) and **repetitions**. The
//! design doc's "time of day / traffic density" is aspirational — the plugin
//! has no command for either, and `SceneState` carries no such fields — so the
//! matrix varies the conditions that exist. Each entry names the scene to
//! replay and the weather to apply (frozen) before it starts; the suite applies
//! the weather through the checkpoint path (off the lock) and then runs.

/// One queued matrix run: the scene to replay and the weather to set before it.
///
/// `weather` is a game weather id from the game's own weather list (e.g.
/// `"am_clear"`, `"am_rain"`) — the same ids a scene's `SceneState::weather`
/// takes. The suite applies it frozen (so the weather can't drift mid-run) via
/// the checkpoint path before the run starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatrixEntry {
    pub scene_name: String,
    pub weather: String,
}

/// Crosses `weathers` × `repetitions` for a single scene into the queue a
/// matrix suite runs, in a stable order: for each weather (in the order given),
/// `repetitions` back-to-back runs of that weather. Deterministic — the same
/// inputs always produce the same entries in the same order, so a matrix is
/// reproducible run-to-run.
///
/// Empty `weathers` or zero `repetitions` produce an empty matrix — the caller
/// reports "nothing to queue" rather than starting a suite that runs nothing.
/// Duplicated weather ids are kept as-is (a deliberate repeat is allowed); the
/// generator does not de-duplicate.
pub fn generate_matrix(
    scene_name: &str,
    weathers: &[String],
    repetitions: usize,
) -> Vec<MatrixEntry> {
    let mut entries = Vec::new();
    for weather in weathers {
        for _ in 0..repetitions {
            entries.push(MatrixEntry {
                scene_name: scene_name.to_string(),
                weather: weather.clone(),
            });
        }
    }
    entries
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn w(s: &str) -> String {
        s.to_string()
    }

    /// The cross product is weather-major: every weather gets its full block of
    /// repetitions before the next weather starts, in the order given.
    #[test]
    fn matrix_is_weather_major_with_full_repetition_blocks() {
        let weathers = [w("am_clear"), w("am_rain")];
        let entries = generate_matrix("Downtown Drive", &weathers, 2);

        assert_eq!(entries.len(), 4);
        assert_eq!(
            entries,
            vec![
                MatrixEntry {
                    scene_name: "Downtown Drive".into(),
                    weather: "am_clear".into()
                },
                MatrixEntry {
                    scene_name: "Downtown Drive".into(),
                    weather: "am_clear".into()
                },
                MatrixEntry {
                    scene_name: "Downtown Drive".into(),
                    weather: "am_rain".into()
                },
                MatrixEntry {
                    scene_name: "Downtown Drive".into(),
                    weather: "am_rain".into()
                },
            ]
        );
    }

    /// A single repetition per weather collapses to one entry per weather.
    #[test]
    fn single_repetition_gives_one_entry_per_weather() {
        let weathers = [w("am_clear"), w("am_rain"), w("am_cloudy")];
        let entries = generate_matrix("Route", &weathers, 1);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].weather, "am_clear");
        assert_eq!(entries[2].weather, "am_cloudy");
    }

    /// Empty weathers or zero repetitions produce nothing — the caller reports
    /// "nothing to queue" instead of starting an empty suite.
    #[test]
    fn empty_inputs_produce_an_empty_matrix() {
        assert!(generate_matrix("Scene", &[], 3).is_empty());
        assert!(generate_matrix("Scene", &[w("am_clear")], 0).is_empty());
    }

    /// Deterministic: the same inputs always produce identical entries, so a
    /// matrix is reproducible.
    #[test]
    fn generation_is_deterministic() {
        let weathers = [w("am_clear"), w("am_rain")];
        let a = generate_matrix("Scene", &weathers, 2);
        let b = generate_matrix("Scene", &weathers, 2);
        assert_eq!(a, b);
    }

    /// The scene name is carried verbatim onto every entry (the suite resolves
    /// it to the current index at advance time, surviving a re-sort).
    #[test]
    fn scene_name_is_carried_verbatim() {
        let entries = generate_matrix("Port District — Night Cruise", &[w("am_clear")], 1);
        assert_eq!(entries[0].scene_name, "Port District — Night Cruise");
    }
}
