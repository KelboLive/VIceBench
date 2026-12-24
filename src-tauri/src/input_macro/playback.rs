use std::{
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{Duration, Instant},
};

use rdev::EventType;

use super::codec::from_kind;
use super::scene::{MacroEventKind, TimedEvent};

/// The replay half of a player thread. `inject` is the only side effect that
/// touches the game, and `skip` is called for every event whose kind this
/// build can't map (`from_kind` → `None`), so tests can count both without a
/// live game or `SendInput` — and a dropped event surfaces through `skip`
/// instead of vanishing silently. Every step first checks `my_gen` against
/// `current_gen`: a superseded thread returns WITHOUT touching `active`, so a
/// stale thread can never clobber the new thread's state or inject its events.
///
/// Whatever is still pressed when a pass ends, or the replay does, is let go:
/// a replay stopped halfway round a corner would otherwise leave the car
/// accelerating with nobody at the keyboard.
// Eight parameters: the four shared playback flags/generations plus the two
// side-effect callbacks. Bundling them into a struct would just move the same
// fields the tests already construct, so the allow is narrower than the
// refactor.
#[allow(clippy::too_many_arguments)]
pub(crate) fn player_loop(
    events: &[TimedEvent],
    loop_for: Option<Duration>,
    stop: &AtomicBool,
    my_gen: u64,
    current_gen: &AtomicU64,
    active: &AtomicBool,
    mut inject: impl FnMut(EventType),
    mut look: impl FnMut(i32, i32),
    mut skip: impl FnMut(&MacroEventKind),
) {
    let mut held: Vec<EventType> = Vec::new(); // what lets go of each
    let session_start = Instant::now();
    'looping: loop {
        // Each event's deadline is absolute against the start of this pass
        // (`pass_start + t_ms`), not an accumulated inter-event delta:
        // sleeping each gap in turn lets wake-up overshoot compound across
        // the whole macro, so a long replay drifts late against its own
        // timeline. A looping pass restarts from its own `pass_start`, so a
        // looped replay still takes the full timeline per pass.
        let pass_start = Instant::now();
        for event in events {
            if current_gen.load(Ordering::Relaxed) != my_gen {
                held.drain(..).rev().for_each(&mut inject);
                return;
            }
            if stop.load(Ordering::Relaxed) {
                break 'looping;
            }
            if let Some(target) = loop_for
                && session_start.elapsed() >= target
            {
                break 'looping;
            }
            match pass_start.checked_add(Duration::from_millis(event.t_ms)) {
                Some(deadline) => sleep_until(deadline, stop),
                // A `t_ms` near u64::MAX (a malformed scene file) saturates
                // past `Instant`'s range, so the deadline is unreachable:
                // wait as the old countdown did — interruptibly, so a stop
                // press still ends it.
                None => sleep_interruptible(Duration::from_millis(event.t_ms), stop),
            }
            // Re-check after the sleep: a newer `play()` that landed during
            // it must not let this event through.
            if current_gen.load(Ordering::Relaxed) != my_gen {
                held.drain(..).rev().for_each(&mut inject);
                return;
            }
            if let MacroEventKind::MouseLook { dx, dy } = event.kind {
                look(dx, dy);
                continue;
            }
            match from_kind(&event.kind) {
                Some(event_type) => {
                    match event_type {
                        EventType::KeyPress(key) => hold(&mut held, EventType::KeyRelease(key)),
                        EventType::ButtonPress(b) => hold(&mut held, EventType::ButtonRelease(b)),
                        _ => held.retain(|release| *release != event_type),
                    }
                    inject(event_type);
                }
                // An unmappable kind (a key/button name this build's `rdev`
                // doesn't know — a scene recorded with a different version, or
                // hand-edited) is skipped rather than failing the whole macro,
                // but the skip is reported so the drop surfaces instead of
                // looking like a clean run.
                None => skip(&event.kind),
            }
        }
        held.drain(..).rev().for_each(&mut inject);
        if loop_for.is_none() || events.is_empty() {
            break;
        }
    }
    held.drain(..).rev().for_each(&mut inject);
    if current_gen.load(Ordering::Relaxed) == my_gen {
        active.store(false, Ordering::Relaxed);
    }
}

/// A held key repeats its press; one release is enough.
fn hold(held: &mut Vec<EventType>, release: EventType) {
    if !held.contains(&release) {
        held.push(release);
    }
}

fn sleep_interruptible(total: Duration, stop: &AtomicBool) {
    // Countdown, not a deadline: `Instant::now() + total` panics when `total`
    // is large enough to overflow `Instant` — reachable from a malformed scene
    // file (a `t_ms` near u64::MAX makes the inter-event gap, and thus `total`
    // here, enormous). Subtracting in 5 ms chunks is panic-free for any
    // `total` and keeps the same stop responsiveness.
    let mut remaining = total;
    while !remaining.is_zero() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let chunk = Duration::from_millis(5).min(remaining);
        std::thread::sleep(chunk);
        remaining = remaining.saturating_sub(chunk);
    }
}

/// Sleeps until `deadline`, checking `stop` every 5 ms so a stop press
/// interrupts promptly. Countdowns the remaining time in 5 ms chunks rather
/// than computing `now + remaining` per iteration — that would overflow for
/// a far-future deadline. `deadline - now` below is safe because the loop
/// only runs while `now < deadline`.
fn sleep_until(deadline: Instant, stop: &AtomicBool) {
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        if now >= deadline {
            return;
        }
        let chunk = Duration::from_millis(5).min(deadline - now);
        std::thread::sleep(chunk);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::cell::Cell;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use super::{player_loop, sleep_interruptible, sleep_until};
    use crate::input_macro::scene::{MacroEventKind, TimedEvent};
    use crate::input_macro::timeline::trim_leading_idle;

    /// Three events that all map to a real `EventType` (so `from_kind`
    /// yields `Some` and the inject closure actually fires), all at t=0 so
    /// no interruptible sleep stretches the test out.
    fn three_events() -> Vec<TimedEvent> {
        vec![
            TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("KeyA".to_string()),
            },
            TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("KeyA".to_string()),
            },
            TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("KeyA".to_string()),
            },
        ]
    }

    fn ev(t_ms: u64) -> TimedEvent {
        TimedEvent {
            t_ms,
            kind: MacroEventKind::KeyDown("KeyA".to_string()),
        }
    }

    /// The generation race this fix closes: a player thread superseded by a
    /// newer `play()` must stand down completely — no injection, and crucially
    /// no `active=false` write that would clobber the new thread's `active=true`.
    #[test]
    fn stale_thread_does_not_inject_and_does_not_clobber_active() {
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(2); // a newer play() already bumped it
        let active = AtomicBool::new(true); // the new thread owns it
        let count = Cell::new(0);
        player_loop(
            &three_events(),
            None,
            &stop,
            1,
            &current_gen,
            &active,
            |_| {
                count.set(count.get() + 1);
            },
            |_, _| {},
            |_| {},
        );
        assert_eq!(count.get(), 0);
        assert!(active.load(Ordering::Relaxed));
    }

    /// The happy path: a thread whose generation still matches injects every
    /// event and clears `active` when the replay ends.
    #[test]
    fn current_thread_injects_every_event_and_clears_active() {
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        let count = Cell::new(0);
        player_loop(
            &three_events(),
            None,
            &stop,
            1,
            &current_gen,
            &active,
            |_| {
                count.set(count.get() + 1);
            },
            |_, _| {},
            |_| {},
        );
        assert_eq!(count.get(), 4, "three presses, and letting go once");
        assert!(!active.load(Ordering::Relaxed));
    }

    /// An event whose kind this build can't map (`from_kind` → `None` — a key
    /// or button name no longer matching after an `rdev` upgrade, or a
    /// hand-edited scene) is not injected, and the skip is reported through
    /// the callback instead of vanishing silently: the replay still runs, but
    /// the dropped event must surface (the caller records it in
    /// `playback_error`).
    #[test]
    fn unmappable_event_is_skipped_and_reported() {
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        let count = Cell::new(0);
        let skipped = Cell::new(0);
        let events = vec![
            TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("KeyA".to_string()),
            },
            TimedEvent {
                t_ms: 0,
                kind: MacroEventKind::KeyDown("DefinitelyNotAKey".to_string()),
            },
        ];
        player_loop(
            &events,
            None,
            &stop,
            1,
            &current_gen,
            &active,
            |_| {
                count.set(count.get() + 1);
            },
            |_, _| {},
            |_| {
                skipped.set(skipped.get() + 1);
            },
        );
        assert_eq!(count.get(), 2, "the mappable key is pressed and let go");
        assert_eq!(skipped.get(), 1, "the unmappable event must be reported");
        assert!(!active.load(Ordering::Relaxed));
    }

    /// Stopped with W down and the mouse button already up again.
    #[test]
    fn whatever_is_still_pressed_is_let_go() {
        let stop = AtomicBool::new(false);
        let kinds = [
            (0, MacroEventKind::KeyDown("KeyW".to_string())),
            (0, MacroEventKind::MouseDown("Left".to_string())),
            (0, MacroEventKind::MouseUp("Left".to_string())),
            (60_000, MacroEventKind::KeyUp("KeyW".to_string())),
        ];
        let events = kinds.map(|(t_ms, kind)| TimedEvent { t_ms, kind });
        let mut sent = Vec::new();
        player_loop(
            &events,
            None,
            &stop,
            0,
            &AtomicU64::new(0),
            &AtomicBool::new(true),
            |event| {
                sent.push(event);
                stop.store(sent.len() >= 3, Ordering::Relaxed);
            },
            |_, _| {},
            |_| {},
        );
        assert_eq!(sent.len(), 4, "{sent:?}");
        assert_eq!(sent[3], rdev::EventType::KeyRelease(rdev::Key::KeyW));
    }

    #[test]
    fn looking_around_is_sent_as_movement() {
        let events = [TimedEvent {
            t_ms: 0,
            kind: MacroEventKind::MouseLook { dx: 12, dy: -3 },
        }];
        let mut looked = Vec::new();
        player_loop(
            &events,
            None,
            &AtomicBool::new(false),
            0,
            &AtomicU64::new(0),
            &AtomicBool::new(true),
            |_| panic!("not a key"),
            |dx, dy| looked.push((dx, dy)),
            |_| panic!("not skipped"),
        );
        assert_eq!(looked, [(12, -3)]);
    }

    /// The stop flag halts injection before any event fires, and the thread
    /// still clears `active` on the way out.
    #[test]
    fn stop_flag_halts_injection() {
        let stop = AtomicBool::new(true);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        let count = Cell::new(0);
        player_loop(
            &three_events(),
            None,
            &stop,
            1,
            &current_gen,
            &active,
            |_| {
                count.set(count.get() + 1);
            },
            |_, _| {},
            |_| {},
        );
        assert_eq!(count.get(), 0);
        assert!(!active.load(Ordering::Relaxed));
    }

    /// `loop_for` bounds a looping replay: it terminates on its own (no hang)
    /// and clears `active`. The exact injection count varies with wall-clock
    /// timing, so only termination + the cleared flag are asserted.
    #[test]
    fn loop_for_target_ends_playback() {
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        let count = Cell::new(0);
        player_loop(
            &three_events(),
            Some(Duration::from_millis(10)),
            &stop,
            1,
            &current_gen,
            &active,
            |_| {
                count.set(count.get() + 1);
            },
            |_, _| {},
            |_| {},
        );
        assert!(!active.load(Ordering::Relaxed));
    }

    /// An empty event list (a recording stopped before any input, or a
    /// stripped file) replays as an immediate no-op that still clears
    /// `active` — no panic, no hang, even with `loop_for` set.
    #[test]
    fn empty_macro_playback_terminates_immediately() {
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        player_loop(
            &[],
            None,
            &stop,
            1,
            &current_gen,
            &active,
            |_| {},
            |_, _| {},
            |_| {},
        );
        assert!(!active.load(Ordering::Relaxed));
        // With `loop_for` set the empty list must not spin forever: the
        // `events.is_empty()` guard breaks out after the first pass.
        player_loop(
            &[],
            Some(Duration::from_secs(3600)),
            &stop,
            1,
            &current_gen,
            &active,
            |_| {},
            |_, _| {},
            |_| {},
        );
        assert!(!active.load(Ordering::Relaxed));
    }

    /// Degenerate timing: every event at the same `t_ms` yields zero deltas
    /// (no sleeps), and out-of-order timestamps must saturate rather than
    /// underflow — plain subtraction panics in debug builds.
    #[test]
    fn degenerate_timing_neither_hangs_nor_underflows() {
        let stop = AtomicBool::new(false);
        let current_gen = AtomicU64::new(1);
        let active = AtomicBool::new(true);
        let count = Cell::new(0);
        player_loop(
            &three_events(),
            None,
            &stop,
            1,
            &current_gen,
            &active,
            |_| {
                count.set(count.get() + 1);
            },
            |_, _| {},
            |_| {},
        );
        assert_eq!(count.get(), 4, "three presses, and letting go once");

        // Descending timestamps: the old `t_ms -= offset` would underflow.
        let unsorted = vec![ev(500), ev(100)];
        let out = trim_leading_idle(unsorted);
        assert_eq!(out.iter().map(|e| e.t_ms).collect::<Vec<_>>(), vec![0, 0]);
    }

    /// A malformed scene file can carry `t_ms` values near u64::MAX, making
    /// the inter-event gap — and thus the sleep `total` — enormous. The old
    /// `Instant::now() + total` deadline panicked on overflow; the countdown
    /// sleep must survive any `total` (here: stop is set, so it returns at
    /// once — the old code panicked before ever checking stop).
    #[test]
    fn sleep_interruptible_survives_absurd_durations() {
        let stop = AtomicBool::new(true);
        sleep_interruptible(Duration::from_millis(u64::MAX), &stop);
        sleep_interruptible(Duration::ZERO, &stop);
    }

    /// `sleep_until` returns immediately for a deadline already in the past,
    /// and a set `stop` interrupts even a far-future deadline without waiting.
    #[test]
    fn sleep_until_respects_past_deadlines_and_stop() {
        let stop = AtomicBool::new(false);
        let start = Instant::now();
        sleep_until(start, &stop); // deadline already passed
        stop.store(true, Ordering::Relaxed);
        sleep_until(start + Duration::from_secs(30), &stop); // stop set: no wait
    }
}
