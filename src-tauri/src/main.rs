//! ViceBench — automated performance benchmark GUI for the VODKA,
//! larp-more-better, and LARPCity compatibility layers. Tauri v2
//! host: this binary
//! owns the state machine, the monitor, the input engine and the run
//! store; the React frontend (in `frontend/`) renders it and drives it
//! through the commands in [`crate::commands`].

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Panics crash the whole app, so production code must never `unwrap()`:
// fallible operations propagate errors, or `expect()` with a message that
// names what went wrong. Test modules re-allow the lint locally, where a
// panic is a loud test failure rather than a user-facing crash.
#![deny(clippy::unwrap_used)]

mod ab_test;
mod app;
mod app_config;
mod build_identity;
mod checkpoint;
mod commands;
mod config_snapshot;
mod dxgi_vram;
mod hardware;
mod hud_config;
mod input_macro;
mod kerosene_addon_plugin;
mod metrics;
mod plugin_install;
mod presentmon;
mod process_util;
mod run_record;
mod runner;
mod scene_templates;
mod settings_ini;
mod telemetry;
mod vehicle_catalog;
mod vendor;
mod vicehook_plugin;
mod window_util;

fn main() {
    let state = std::sync::Arc::new(std::sync::Mutex::new(app::App::new()));

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(state.clone())
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::refresh_hardware,
            commands::dismiss_onboarding,
            commands::list_adapters,
            commands::select_scene,
            commands::delete_scene,
            commands::rename_scene,
            commands::select_template,
            commands::save_pending_scene,
            commands::discard_pending,
            commands::set_pending_category,
            commands::set_pending_checkpoint,
            commands::set_pending_requires,
            commands::start_recording,
            commands::stop_recording,
            commands::preview_pending,
            commands::stop_preview,
            commands::capture_position,
            commands::capture_weapon,
            commands::capture_vehicle,
            commands::clear_scene_state,
            commands::update_scene_state,
            commands::resolve_vehicle_name,
            commands::set_plugin_overlay,
            commands::install_reference_pack,
            commands::import_scene_dialog,
            commands::request_start_benchmark,
            commands::confirm_checkpoint,
            commands::cancel_checkpoint,
            commands::stop_benchmark,
            commands::queue_reference_suite,
            commands::cancel_suite,
            commands::set_build_label,
            commands::set_driver_label,
            commands::set_benchmark_duration,
            commands::toggle_hud,
            commands::hud_closed,
            commands::delete_run,
            commands::get_run_detail,
            commands::import_run_dialog,
            commands::import_runs_folder_dialog,
            commands::export_all_csv_dialog,
            commands::create_ab_test,
            commands::delete_ab_test,
            commands::set_active_ab,
            commands::clear_active_ab,
            commands::ab_verdict,
            commands::save_settings,
            commands::set_setting_pending,
            commands::clear_settings_pending,
            commands::set_runner_pick,
            commands::save_app_config,
            commands::plugin_status,
            commands::install_companion_plugin,
            commands::pick_folder,
            commands::pick_file,
        ])
        .setup(move |app| {
            telemetry::spawn(app.handle().clone(), state);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running ViceBench");
}
