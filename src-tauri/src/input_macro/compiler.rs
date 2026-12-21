//! The route compiler — the "cleaner" from the Phase 3 design
//! (`docs/port-agnostic-phase3-design.md`). A scout recording is raw: the
//! driver's hand jitters, the mouse moves in jerks, and a long pause mid-route
//! is indistinguishable from a thought. This module turns a raw recording into
//! a replayable route, borrowing VIrage's `path_tool.py` `walk`/`fly` model but
//! operating on the input stream (what `player_loop` replays) rather than on
//! position samples.
//!
//! Pure functions only — no game, no I/O — so the cleaning is unit-testable
//! without a live title. Waypoints are route metadata, not replayed input, so
//! they pass through [`compile`] untouched; their alignment with the cleaned
//! timeline is a visualization concern, not a replay one.

use super::Macro;
use super::scene::TimedEvent;
use super::timeline::{trim_leading_idle, trim_mid_idle};

/// How a raw recording should be cleaned into a replayable route.
#[derive(Clone, Debug)]
pub(crate) struct CompileOptions {
    /// Mid-idle trim threshold in ms; `0` leaves long gaps alone (see
    /// [`trim_mid_idle`]). Set it above the longest legitimate "nothing changed"
    /// stretch, or leave it off.
    pub max_gap_ms: u64,
    /// Speed scale applied to every timestamp. `1.0` replays at the recorded
    /// speed (VIrage's `walk`); `< 1` plays faster and `> 1` slower. `fly`
    /// retimes to a target duration by passing `target_ms / recorded_ms`.
    pub speed_scale: f64,
}

impl Default for CompileOptions {
    fn default() -> Self {
        Self {
            max_gap_ms: 0,
            speed_scale: 1.0,
        }
    }
}

/// Scales one timestamp by `scale`. Rust float-to-int casts saturate (NaN -> 0,
/// out-of-range -> `u64::MAX`), so a huge or non-finite scale clamps instead of
/// panicking — a poisoned state lock would take the whole app down.
fn scale_ts(t_ms: u64, scale: f64) -> u64 {
    if scale == 1.0 {
        return t_ms;
    }
    ((t_ms as f64) * scale).round() as u64
}

/// Scales every event's timestamp by `scale`, preserving order and kinds.
pub(crate) fn retime(events: &[TimedEvent], scale: f64) -> Vec<TimedEvent> {
    events
        .iter()
        .map(|e| TimedEvent {
            t_ms: scale_ts(e.t_ms, scale),
            kind: e.kind.clone(),
        })
        .collect()
}

/// Compiles a raw scout recording into a replayable route: trims the idle at
/// each end, collapses long mid-route gaps when `max_gap_ms` is set, and retimes
/// the whole stream by `speed_scale`. Everything that isn't the timeline — the
/// waypoints, scene state, name, category — passes through unchanged.
pub(crate) fn compile(raw: &Macro, opts: &CompileOptions) -> Macro {
    let events = trim_leading_idle(raw.events.clone());
    let events = trim_mid_idle(events, opts.max_gap_ms);
    let events = retime(&events, opts.speed_scale);
    let duration_ms = events.last().map(|e| e.t_ms).unwrap_or(0);
    Macro {
        events,
        duration_ms,
        ..raw.clone()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::{CompileOptions, compile, retime};
    use crate::input_macro::scene::{Macro, MacroEventKind, TimedEvent, Waypoint};

    fn ev(t_ms: u64) -> TimedEvent {
        TimedEvent {
            t_ms,
            kind: MacroEventKind::KeyDown("KeyW".to_string()),
        }
    }

    /// `speed_scale == 1.0` is the identity: timestamps and kinds survive
    /// untouched. This is VIrage's `walk` — replay at the recorded speed.
    #[test]
    fn retime_at_unit_scale_is_the_identity() {
        let events = vec![ev(0), ev(250), ev(1000)];
        let out = retime(&events, 1.0);
        assert_eq!(
            out.iter().map(|e| e.t_ms).collect::<Vec<_>>(),
            vec![0, 250, 1000]
        );
        assert_eq!(out.len(), events.len());
    }

    /// A scale below 1 plays faster (`fly`): every timestamp shrinks by the
    /// same factor, rounded to the nearest millisecond.
    #[test]
    fn retime_scales_timestamps() {
        let events = vec![ev(0), ev(100), ev(300)];
        let out = retime(&events, 0.5);
        assert_eq!(
            out.iter().map(|e| e.t_ms).collect::<Vec<_>>(),
            vec![0, 50, 150]
        );
    }

    /// A scale above 1 plays slower; rounding is to the nearest ms, not down.
    #[test]
    fn retime_rounds_to_nearest_millisecond() {
        let events = vec![ev(100), ev(205)];
        let out = retime(&events, 1.11);
        // 100 * 1.11 = 111.0 -> 111; 205 * 1.11 = 227.55 -> 228.
        assert_eq!(
            out.iter().map(|e| e.t_ms).collect::<Vec<_>>(),
            vec![111, 228]
        );
    }

    /// A non-finite or huge scale must clamp, not panic — a poisoned lock would
    /// take the app down. Rust's saturating float->int cast is what guarantees
    /// this; the test pins the behavior so a future "optimization" can't drop it.
    #[test]
    fn retime_clamps_extreme_scales_without_panicking() {
        let events = vec![ev(1000)];
        let huge = retime(&events, f64::INFINITY);
        assert_eq!(huge[0].t_ms, u64::MAX);
        let nan = retime(&events, f64::NAN);
        assert_eq!(nan[0].t_ms, 0);
    }

    /// `compile` with default options (no gap trim, unit speed) trims the leading
    /// idle and leaves the rest of the timeline alone; waypoints and metadata
    /// pass through untouched.
    #[test]
    fn compile_default_trims_leading_idle_and_preserves_metadata() {
        let raw = Macro {
            name: "Scout".to_string(),
            events: vec![ev(500), ev(750), ev(1500)],
            waypoints: vec![Waypoint {
                t_ms: 500,
                x: 1.0,
                y: 2.0,
                z: 3.0,
                heading: 0.0,
            }],
            category: "Driving".to_string(),
            ..Macro::default()
        };
        let out = compile(&raw, &CompileOptions::default());
        // Leading idle (500ms) trimmed: 500->0, 750->250, 1500->1000.
        assert_eq!(
            out.events.iter().map(|e| e.t_ms).collect::<Vec<_>>(),
            vec![0, 250, 1000]
        );
        assert_eq!(out.duration_ms, 1000);
        // Waypoints and category are metadata — they pass through unchanged.
        assert_eq!(out.waypoints.len(), 1);
        assert_eq!(out.waypoints[0].x, 1.0);
        assert_eq!(out.category, "Driving");
    }

    /// `compile` with a speed scale retimes the cleaned timeline; `fly` uses this
    /// to hit a target duration.
    #[test]
    fn compile_applies_speed_scale() {
        let raw = Macro {
            name: "Scout".to_string(),
            events: vec![ev(0), ev(1000)],
            ..Macro::default()
        };
        let out = compile(
            &raw,
            &CompileOptions {
                max_gap_ms: 0,
                speed_scale: 0.5,
            },
        );
        assert_eq!(
            out.events.iter().map(|e| e.t_ms).collect::<Vec<_>>(),
            vec![0, 500]
        );
        assert_eq!(out.duration_ms, 500);
    }
}
