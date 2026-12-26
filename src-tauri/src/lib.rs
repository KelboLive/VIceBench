//! ViceBench — automated performance benchmark GUI for the VODKA,
//! larp-more-better, and LARPCity compatibility layers. This library
//! owns the state machine, the monitor, the input engine and the run
//! store; the Tauri v2 binary (see `main.rs`) hosts the window, and the
//! React frontend (in `frontend/`) renders it and drives it through the
//! commands in [`crate::commands`].

#![deny(clippy::unwrap_used)]
// Panics crash the whole app, so production code must never `unwrap()`:
// fallible operations propagate errors, or `expect()` with a message that
// names what went wrong. Test modules re-allow the lint locally, where a
// panic is a loud test failure rather than a user-facing crash.

pub mod ab_test;
pub mod app;
pub mod app_config;
pub mod app_update;
pub mod background_load;
pub mod bottleneck;
pub mod build_identity;
pub mod checkpoint;
pub mod collector;
pub mod commands;
pub mod config_snapshot;
pub mod contract_check;
pub mod data_home;
pub mod described_settings;
pub mod dxgi_vram;
pub mod error_log;
pub mod frame_access;
pub mod game_scan;
pub mod gpu_telemetry;
pub mod ground_survey;
pub mod hardware;
pub mod hud_bridge;
pub mod hud_config;
pub mod input_macro;
pub mod kerosene_addon_plugin;
pub mod kerosene_install;
pub mod launch;
pub mod layer_finder;
pub mod layer_freshness;
pub mod lmb_toml;
pub mod location_catalog;
pub mod location_confirmations;
pub mod metrics;
pub mod only_one;
pub mod plugin_install;
pub mod plugin_need;
pub mod presentmon;
pub mod presentmon_install;
pub mod problem_report;
pub mod process_util;
pub mod registry_feed;
pub mod registry_update;
pub mod repeatability;
pub mod route_pack;
pub mod run_record;
pub mod runner;
pub mod runtime_registry;
pub mod scene_files;
pub mod scene_plan;
pub mod scene_templates;
pub mod settings_apply;
pub mod settings_ini;
pub mod setup_check;
pub(crate) mod store_util;
pub mod telemetry;
pub mod vehicle_catalog;
pub mod vendor;
pub mod vicehook_plugin;
pub mod watch;
pub mod weapon_catalog;
pub mod window_util;
pub mod wmi;
