//! Tests for the command surface.
//!
//! Each command is split into an `_inner` function (taking `&SharedApp`) and a
//! thin `#[tauri::command]` wrapper. These tests call the inner functions
//! directly, bypassing the Tauri runtime.

#![allow(clippy::unwrap_used)]

use crate::app::App;
use crate::commands::*;
use std::sync::{Arc, Mutex};

/// Create a test App with minimal state.
fn test_app() -> Arc<Mutex<App>> {
    let app = App::new();
    Arc::new(Mutex::new(app))
}

#[test]
fn test_select_scene_inner() {
    let app = test_app();
    let result = select_scene_inner(&app, Some(0));
    assert!(result.is_ok());
}

#[test]
fn test_select_template_inner() {
    let app = test_app();
    let result = select_template_inner(&app, Some(0));
    assert!(result.is_ok());
}

#[test]
fn test_get_state_inner() {
    let app = test_app();
    let result = get_state_inner(&app);
    assert!(result.is_ok());
}

#[test]
fn test_dismiss_onboarding_inner() {
    let app = test_app();
    let result = dismiss_onboarding_inner(&app);
    assert!(result.is_ok());
}

#[test]
fn test_set_build_label_inner() {
    let app = test_app();
    let result = set_build_label_inner(&app, "test-build".to_string());
    assert!(result.is_ok());
}

#[test]
fn test_set_driver_label_inner() {
    let app = test_app();
    let result = set_driver_label_inner(&app, "test-driver".to_string());
    assert!(result.is_ok());
}

#[test]
fn test_set_benchmark_duration_inner() {
    let app = test_app();
    let result = set_benchmark_duration_inner(&app, 30.0);
    assert!(result.is_ok());
}

#[test]
fn test_clear_active_ab_inner() {
    let app = test_app();
    let result = clear_active_ab_inner(&app);
    assert!(result.is_ok());
}

#[test]
fn test_discard_pending_inner() {
    let app = test_app();
    let result = discard_pending_inner(&app);
    assert!(result.is_ok());
}

#[test]
fn test_hud_closed_inner() {
    let app = test_app();
    let result = hud_closed_inner(&app);
    assert!(result.is_ok());
}
