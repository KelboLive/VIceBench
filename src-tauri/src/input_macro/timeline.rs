use super::scene::TimedEvent;

/// Shifts every event so the first one starts at t=0, dropping whatever
/// idle gap came before it (typically the second or two spent alt-tabbing
/// back into the game after clicking Start, or walking back to the
/// keyboard after the hotkey). Harmless if there's no gap; applied to
/// every recording, hotkey-triggered or manual, so both paths behave the
/// same way.
pub(crate) fn trim_leading_idle(events: Vec<TimedEvent>) -> Vec<TimedEvent> {
    let Some(offset) = events.first().map(|e| e.t_ms) else {
        return events;
    };
    if offset == 0 {
        return events;
    }
    // `saturating_sub`, not plain subtraction: the recorded buffer is
    // chronological so this can't underflow today, but a hand-edited scene
    // with out-of-order `t_ms` values would panic in debug — saturating keeps
    // the same guard style as `trim_mid_idle` and `player_loop`.
    events
        .into_iter()
        .map(|mut e| {
            e.t_ms = e.t_ms.saturating_sub(offset);
            e
        })
        .collect()
}

/// Collapses any single gap between consecutive events longer than
/// `max_gap_ms` down to a fixed `COLLAPSED_GAP_MS`, re-basing every
/// later event's timestamp to follow — opt-in (see `max_gap_ms == 0`),
/// because it's a real tradeoff: a gap with no new input looks
/// identical whether you stepped away from the keyboard for ten seconds
/// or were simply holding a key down through a long straight stretch of
/// road with no steering input. Set the threshold well above your
/// longest legitimate "nothing changed" stretch, or leave it off.
const COLLAPSED_GAP_MS: u64 = 150;

pub(crate) fn trim_mid_idle(events: Vec<TimedEvent>, max_gap_ms: u64) -> Vec<TimedEvent> {
    if max_gap_ms == 0 || events.len() < 2 {
        return events;
    }
    let mut out = Vec::with_capacity(events.len());
    let mut shift: u64 = 0;
    let mut prev_original_t: u64 = 0;
    for (i, mut event) in events.into_iter().enumerate() {
        if i > 0 {
            let gap = event.t_ms.saturating_sub(prev_original_t);
            if gap > max_gap_ms {
                // `saturating_sub`, not plain subtraction: a threshold below
                // `COLLAPSED_GAP_MS` (a hand-edited config, or a value that
                // slipped past `sanitize`) can put `gap` in (max_gap_ms, 150),
                // where `gap - 150` would underflow — panic in debug (poisoning
                // the state lock), wrap to ~2⁶⁴ in release (every event
                // collapsing onto t=0). Clamping to 0 leaves such a gap alone
                // instead of corrupting the timeline.
                shift += gap.saturating_sub(COLLAPSED_GAP_MS);
            }
        }
        prev_original_t = event.t_ms;
        event.t_ms = event.t_ms.saturating_sub(shift);
        out.push(event);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{COLLAPSED_GAP_MS, trim_mid_idle};
    use crate::input_macro::scene::{MacroEventKind, TimedEvent};

    fn ev(t_ms: u64) -> TimedEvent {
        TimedEvent {
            t_ms,
            kind: MacroEventKind::KeyDown("KeyA".to_string()),
        }
    }

    /// A threshold below `COLLAPSED_GAP_MS` (a hand-edited config, or a value
    /// that slipped past `sanitize`) puts a gap in (max_gap_ms, 150), where
    /// plain `gap - COLLAPSED_GAP_MS` would underflow — panic in debug, wrap
    /// to ~2⁶⁴ in release. `saturating_sub` must leave such a gap alone.
    #[test]
    fn trim_mid_idle_threshold_below_collapsed_gap_does_not_underflow() {
        let events = vec![ev(0), ev(120)]; // gap 120 ∈ (100, 150)
        let out = trim_mid_idle(events, 100);
        assert_eq!(out.iter().map(|e| e.t_ms).collect::<Vec<_>>(), vec![0, 120]);
    }

    /// The normal path: a gap over the threshold collapses to
    /// `COLLAPSED_GAP_MS` and every later event shifts to follow.
    #[test]
    fn trim_mid_idle_collapses_long_gaps() {
        let events = vec![ev(0), ev(100), ev(2100)]; // gap 2000 > 500
        let out = trim_mid_idle(events, 500);
        // shift = 2000 - 150 = 1850, so 2100 → 250.
        assert_eq!(
            out.iter().map(|e| e.t_ms).collect::<Vec<_>>(),
            vec![0, 100, 250]
        );
    }

    /// `max_gap_ms == 0` is the "off" switch: events pass through untouched.
    #[test]
    fn trim_mid_idle_zero_threshold_is_a_noop() {
        let events = vec![ev(0), ev(10), ev(5000)];
        let out = trim_mid_idle(events, 0);
        assert_eq!(
            out.iter().map(|e| e.t_ms).collect::<Vec<_>>(),
            vec![0, 10, 5000]
        );
    }

    /// Sanity-check the constant the underflow guard revolves around.
    #[test]
    fn collapsed_gap_is_150ms() {
        assert_eq!(COLLAPSED_GAP_MS, 150);
    }
}
