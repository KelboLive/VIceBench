#![allow(clippy::unwrap_used)]
#![allow(unused_imports)]

use super::*;
use crate::app::App;
use crate::commands::*;
use std::sync::{Arc, Mutex};

#[test]
fn remove_cam_waypoint_deletes_by_index_and_renumbers_t_ms() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);

    let state = remove_cam_waypoint_inner(&app, 1).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 2);
    let guard = app.lock().unwrap();
    let remaining = &guard.pending_macro.as_ref().unwrap().cam_waypoints;
    assert_eq!(
        remaining.iter().map(|w| w.x).collect::<Vec<_>>(),
        vec![1.0, 3.0]
    );
    assert_eq!(
        remaining.iter().map(|w| w.t_ms).collect::<Vec<_>>(),
        vec![0, 3_000]
    );
}

#[test]
fn remove_cam_waypoint_out_of_range_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    let state = remove_cam_waypoint_inner(&app, 5).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 2);
}

#[test]
fn remove_cam_waypoint_with_no_pending_scene_is_a_no_op() {
    let app = hermetic_app();
    let state = remove_cam_waypoint_inner(&app, 0).unwrap();
    assert!(state.pending.is_none());
}

#[test]
fn move_cam_waypoint_up_swaps_with_the_previous_stop() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);

    move_cam_waypoint_up_inner(&app, 2).unwrap();
    let order = app
        .lock()
        .unwrap()
        .pending_macro
        .as_ref()
        .unwrap()
        .cam_waypoints
        .iter()
        .map(|w| w.x)
        .collect::<Vec<_>>();
    assert_eq!(order, vec![1.0, 3.0, 2.0]);
}

#[test]
fn move_cam_waypoint_up_on_the_first_stop_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    move_cam_waypoint_up_inner(&app, 0).unwrap();
    let order = app
        .lock()
        .unwrap()
        .pending_macro
        .as_ref()
        .unwrap()
        .cam_waypoints
        .iter()
        .map(|w| w.x)
        .collect::<Vec<_>>();
    assert_eq!(order, vec![1.0, 2.0]);
}

#[test]
fn move_cam_waypoint_down_swaps_with_the_next_stop() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);

    move_cam_waypoint_down_inner(&app, 0).unwrap();
    let order = app
        .lock()
        .unwrap()
        .pending_macro
        .as_ref()
        .unwrap()
        .cam_waypoints
        .iter()
        .map(|w| w.x)
        .collect::<Vec<_>>();
    assert_eq!(order, vec![2.0, 1.0, 3.0]);
}

#[test]
fn move_cam_waypoint_down_on_the_last_stop_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    move_cam_waypoint_down_inner(&app, 1).unwrap();
    let order = app
        .lock()
        .unwrap()
        .pending_macro
        .as_ref()
        .unwrap()
        .cam_waypoints
        .iter()
        .map(|w| w.x)
        .collect::<Vec<_>>();
    assert_eq!(order, vec![1.0, 2.0]);
}

#[test]
fn move_cam_waypoint_down_on_an_empty_list_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[]);

    // `index >= len - 1` would underflow on an empty Vec if len() - 1 were
    // computed unconditionally — this guards that the `is_empty` short
    // circuit actually runs first.
    let state = move_cam_waypoint_down_inner(&app, 0).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 0);
}

// ── Freecam start toast ───────────────────────────────────────────────────

#[test]
fn freecam_start_toast_names_the_configured_hotkey() {
    assert_eq!(
        freecam_start_toast(Some("F8")),
        "Fly to a view and press F8 to add a stop"
    );
}

#[test]
fn freecam_start_toast_warns_when_no_hotkey_is_set() {
    let toast = freecam_start_toast(None);
    assert!(toast.contains("in the app"));
    assert!(toast.contains("App settings"));
}

#[test]
fn undo_cam_waypoint_removes_the_last_stop_and_renumbers() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);

    let state = undo_cam_waypoint_inner(&app).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 2);
    let guard = app.lock().unwrap();
    let remaining = &guard.pending_macro.as_ref().unwrap().cam_waypoints;
    assert_eq!(
        remaining.iter().map(|w| w.x).collect::<Vec<_>>(),
        vec![1.0, 2.0]
    );
}

#[test]
fn undo_cam_waypoint_on_an_empty_flythrough_is_a_silent_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[]);

    let state = undo_cam_waypoint_inner(&app).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 0);
    assert!(
        state.message.is_none(),
        "nothing to undo mid-flythrough shouldn't warn"
    );
}

#[test]
fn undo_cam_waypoint_with_no_pending_scene_warns() {
    let app = hermetic_app();
    let state = undo_cam_waypoint_inner(&app).unwrap();
    assert!(state.pending.is_none());
    let msg = state
        .message
        .expect("pressing undo with nothing being authored should say so");
    assert!(msg.text.contains("No freecam flythrough is being authored"));
}

// ── Per-leg authored duration ────────────────────────────────────────────

#[test]
fn set_cam_waypoint_leg_overrides_just_that_stop_and_renumbers() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);

    let state = set_cam_waypoint_leg_inner(&app, 1, 1_500).unwrap();
    assert_eq!(state.pending.unwrap().last_cam_waypoint_leg_ms, Some(3_000));
    let guard = app.lock().unwrap();
    let wps = &guard.pending_macro.as_ref().unwrap().cam_waypoints;
    // Stop 1's own override shortens the gap feeding into it; stop 2's own
    // (still-default) leg is untouched, so it adds the same 3_000 after the
    // new, shorter t_ms — not blanket-renumbered back to even spacing.
    assert_eq!(
        wps.iter().map(|w| w.t_ms).collect::<Vec<_>>(),
        vec![0, 1_500, 4_500]
    );
}

#[test]
fn set_cam_waypoint_leg_clamps_to_the_authorable_range() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    set_cam_waypoint_leg_inner(&app, 1, 999_999).unwrap();
    let guard = app.lock().unwrap();
    assert_eq!(
        guard.pending_macro.as_ref().unwrap().cam_waypoints[1].t_ms,
        MAX_LEG_MS
    );
}

#[test]
fn set_cam_waypoint_leg_on_the_first_stop_warns_instead_of_setting() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    let state = set_cam_waypoint_leg_inner(&app, 0, 1_000).unwrap();
    let msg = state.message.expect("index 0 has no leg of its own");
    assert!(msg.text.contains("first stop has no travel time"));
    let guard = app.lock().unwrap();
    assert_eq!(
        guard.pending_macro.as_ref().unwrap().cam_waypoints[0].t_ms,
        0
    );
}

#[test]
fn set_cam_waypoint_leg_out_of_range_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    let state = set_cam_waypoint_leg_inner(&app, 5, 1_000).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 2);
}

/// An override travels with its stop through a later remove — the whole
/// point of storing it on the waypoint itself instead of recomputing
/// everything from scratch.
#[test]
fn a_leg_override_survives_removing_an_earlier_stop() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);
    set_cam_waypoint_leg_inner(&app, 2, 5_000).unwrap();

    remove_cam_waypoint_inner(&app, 0).unwrap();
    let guard = app.lock().unwrap();
    let wps = &guard.pending_macro.as_ref().unwrap().cam_waypoints;
    assert_eq!(wps.iter().map(|w| w.x).collect::<Vec<_>>(), vec![2.0, 3.0]);
    // Stop "3.0" kept its own 5_000ms override even though its index and the
    // stop before it both changed.
    assert_eq!(wps[1].t_ms, 5_000);
}

#[test]
fn adjust_last_cam_waypoint_leg_nudges_up_and_down() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    let state = adjust_last_cam_waypoint_leg_inner(&app, 250).unwrap();
    assert_eq!(state.pending.unwrap().last_cam_waypoint_leg_ms, Some(3_250));
    let state = adjust_last_cam_waypoint_leg_inner(&app, -500).unwrap();
    assert_eq!(state.pending.unwrap().last_cam_waypoint_leg_ms, Some(2_750));
}

#[test]
fn adjust_last_cam_waypoint_leg_clamps_at_the_floor() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);

    adjust_last_cam_waypoint_leg_inner(&app, -10_000).unwrap();
    let guard = app.lock().unwrap();
    assert_eq!(
        guard.pending_macro.as_ref().unwrap().cam_waypoints[1].t_ms,
        MIN_LEG_MS
    );
}

#[test]
fn adjust_last_cam_waypoint_leg_with_only_one_stop_warns() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0]);

    let state = adjust_last_cam_waypoint_leg_inner(&app, 250).unwrap();
    let msg = state
        .message
        .expect("the first stop has no travel time to adjust");
    assert!(msg.text.contains("Add a second waypoint"));
}

#[test]
fn adjust_last_cam_waypoint_leg_with_no_pending_scene_warns() {
    let app = hermetic_app();
    let state = adjust_last_cam_waypoint_leg_inner(&app, 250).unwrap();
    let msg = state
        .message
        .expect("nudging with nothing being authored should say so");
    assert!(msg.text.contains("No freecam flythrough is being authored"));
}

// ── Vehicle/weapon catalog listing (picker data) ─────────────────────────

#[test]
fn remove_cam_waypoints_handles_a_large_batch_with_duplicate_and_out_of_order_indices() {
    let app = hermetic_app();
    let n = 250usize;
    let xs: Vec<f32> = (0..n).map(|i| i as f32).collect();
    pending_with_waypoints(&app, &xs);

    // Deliberately out of order and with duplicates, mixing first/middle/last
    // positions — the exact shape `remove_cam_waypoints_inner`'s own doc
    // comment says highest-index-first removal makes safe.
    let indices = vec![249, 0, 100, 100, 5, 0, 200, 249, 1, 248];
    let state = remove_cam_waypoints_inner(&app, indices.clone()).unwrap();

    let mut unique_sorted = indices.clone();
    unique_sorted.sort_unstable();
    unique_sorted.dedup();
    let expected_remaining = n - unique_sorted.len();
    assert_eq!(
        state.pending.unwrap().cam_waypoint_count,
        expected_remaining
    );

    let guard = app.lock().unwrap();
    let wps = &guard.pending_macro.as_ref().unwrap().cam_waypoints;
    let remaining_xs: Vec<f32> = wps.iter().map(|w| w.x).collect();
    let expected_xs: Vec<f32> = xs
        .iter()
        .enumerate()
        .filter(|(i, _)| !unique_sorted.contains(i))
        .map(|(_, &x)| x)
        .collect();
    assert_eq!(
        remaining_xs, expected_xs,
        "every originally-selected index (deduped) must be gone, and nothing else"
    );

    // Renumbering ran over the whole surviving list: t_ms starts at 0 and is
    // strictly increasing, with no gap or overlap introduced by the batch
    // removal (would show up as an O(n^2) index-shift bug).
    let t_ms: Vec<u64> = wps.iter().map(|w| w.t_ms).collect();
    assert_eq!(t_ms[0], 0);
    assert!(t_ms.windows(2).all(|w| w[1] > w[0]));
}

#[test]
fn remove_cam_waypoints_with_every_index_out_of_range_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);
    let state = remove_cam_waypoints_inner(&app, vec![50, 51, 52]).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 3);
}

#[test]
fn remove_cam_waypoints_with_an_empty_index_list_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);
    let state = remove_cam_waypoints_inner(&app, vec![]).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 3);
}

#[test]
fn reorder_cam_waypoints_handles_a_large_waypoint_count() {
    let app = hermetic_app();
    let n = 220usize;
    let xs: Vec<f32> = (0..n).map(|i| i as f32).collect();
    pending_with_waypoints(&app, &xs);

    // Full reversal: the stop that was at position `n - 1 - i` moves to `i`.
    let new_order: Vec<usize> = (0..n).rev().collect();
    let state = reorder_cam_waypoints_inner(&app, new_order).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, n);

    let guard = app.lock().unwrap();
    let wps = &guard.pending_macro.as_ref().unwrap().cam_waypoints;
    let order: Vec<f32> = wps.iter().map(|w| w.x).collect();
    let expected: Vec<f32> = (0..n).rev().map(|i| i as f32).collect();
    assert_eq!(order, expected);

    let t_ms: Vec<u64> = wps.iter().map(|w| w.t_ms).collect();
    assert_eq!(t_ms[0], 0);
    assert!(t_ms.windows(2).all(|w| w[1] > w[0]));
}

#[test]
fn reorder_cam_waypoints_refuses_a_permutation_with_a_duplicate_index() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);
    let state = reorder_cam_waypoints_inner(&app, vec![0, 0, 2]).unwrap();
    let msg = state.message.expect("a malformed reorder must warn");
    assert!(msg.text.contains("didn't match the list"));
    // Refused, so the original order must be untouched.
    let guard = app.lock().unwrap();
    let order: Vec<f32> = guard
        .pending_macro
        .as_ref()
        .unwrap()
        .cam_waypoints
        .iter()
        .map(|w| w.x)
        .collect();
    assert_eq!(order, vec![1.0, 2.0, 3.0]);
}

#[test]
fn reorder_cam_waypoints_refuses_a_permutation_that_is_the_wrong_length() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);
    let state = reorder_cam_waypoints_inner(&app, vec![0, 1]).unwrap();
    let msg = state.message.expect("a short permutation must warn");
    assert!(msg.text.contains("didn't match the list"));
}

#[test]
fn reorder_cam_waypoints_refuses_an_out_of_range_entry() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0, 3.0]);
    let state = reorder_cam_waypoints_inner(&app, vec![0, 1, 9]).unwrap();
    let msg = state.message.expect("an out-of-range entry must warn");
    assert!(msg.text.contains("didn't match the list"));
}

// ── Labels: empty / duplicate / Unicode ──────────────────────────────────

#[test]
fn set_cam_waypoint_label_blank_clears_it_back_to_none() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    set_cam_waypoint_label_inner(&app, 0, "Rooftop".to_string()).unwrap();
    set_cam_waypoint_label_inner(&app, 0, "   ".to_string()).unwrap();
    let guard = app.lock().unwrap();
    assert_eq!(
        guard.pending_macro.as_ref().unwrap().cam_waypoints[0].label,
        None
    );
}

#[test]
fn set_cam_waypoint_label_allows_a_label_identical_to_another_stops() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    set_cam_waypoint_label_inner(&app, 0, "Start".to_string()).unwrap();
    let state = set_cam_waypoint_label_inner(&app, 1, "Start".to_string()).unwrap();
    let rows = state.pending.unwrap().cam_waypoints;
    assert_eq!(rows[0].label.as_deref(), Some("Start"));
    assert_eq!(rows[1].label.as_deref(), Some("Start"));
}

#[test]
fn set_cam_waypoint_label_accepts_unicode_and_emoji_without_panicking() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    let label = "🚀 展望台 café — über-cool spot";
    let state = set_cam_waypoint_label_inner(&app, 0, label.to_string()).unwrap();
    let rows = state.pending.unwrap().cam_waypoints;
    assert_eq!(rows[0].label.as_deref(), Some(label));
}

#[test]
fn set_cam_waypoint_label_out_of_range_is_a_no_op() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    let state = set_cam_waypoint_label_inner(&app, 5, "whatever".to_string()).unwrap();
    assert_eq!(state.pending.unwrap().cam_waypoint_count, 2);
}

#[test]
fn set_cam_waypoint_label_with_no_pending_scene_warns() {
    let app = hermetic_app();
    let state = set_cam_waypoint_label_inner(&app, 0, "x".to_string()).unwrap();
    let msg = state
        .message
        .expect("labeling with nothing being authored should say so");
    assert!(msg.text.contains("No freecam flythrough is being authored"));
}

// ── Zero-length legs ──────────────────────────────────────────────────────

#[test]
fn set_cam_waypoint_leg_zero_clamps_to_the_floor_instead_of_a_zero_length_leg() {
    // `leg_ms` is unsigned, so "negative" isn't representable at this
    // boundary — 0 is the actual adversarial floor here, and it must clamp
    // to MIN_LEG_MS rather than produce a zero-length leg that could divide
    // by zero in any downstream timing/playback math.
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    let state = set_cam_waypoint_leg_inner(&app, 1, 0).unwrap();
    assert_eq!(
        state.pending.unwrap().last_cam_waypoint_leg_ms,
        Some(MIN_LEG_MS)
    );
    let guard = app.lock().unwrap();
    assert_eq!(
        guard.pending_macro.as_ref().unwrap().cam_waypoints[1].t_ms,
        MIN_LEG_MS
    );
}

#[test]
fn adjust_last_cam_waypoint_leg_with_an_extreme_negative_delta_clamps_not_panics() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    // i64::MIN never overflows here (the current leg is a small positive
    // u64 cast to i64, and adding a very negative number only brings it
    // closer to zero) — this pins that the clamp, not the addition, is what
    // keeps this panic-free.
    let state = adjust_last_cam_waypoint_leg_inner(&app, i64::MIN).unwrap();
    assert_eq!(
        state.pending.unwrap().last_cam_waypoint_leg_ms,
        Some(MIN_LEG_MS)
    );
}

#[test]
fn adjust_last_cam_waypoint_leg_with_an_extreme_positive_delta_clamps_not_panics() {
    let app = hermetic_app();
    pending_with_waypoints(&app, &[1.0, 2.0]);
    let state = adjust_last_cam_waypoint_leg_inner(&app, i64::MAX).unwrap();
    assert_eq!(
        state.pending.unwrap().last_cam_waypoint_leg_ms,
        Some(MAX_LEG_MS)
    );
}

// ── Give/spawn-now must never mutate SceneState ──────────────────────────
