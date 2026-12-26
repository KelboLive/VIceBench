//! ViceBench — Tauri v2 host binary. The state machine, monitor, input
//! engine and run store live in the `vicebench` library (see `lib.rs`);
//! this binary owns the window, the plugins, and the command wiring, and
//! the React frontend (in `frontend/`) drives it through
//! [`vicebench::commands`].

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(clippy::unwrap_used)]
// Same policy as the library crate (see `lib.rs`): a panic crashes the whole
// app, so this binary must never `unwrap()` either — the library's crate-level
// deny doesn't reach the bin target, so it's restated here. The one sanctioned
// `expect()` below is `main()`'s terminal `.run()` result: there's nothing to
// propagate a startup failure to, and the panic hook installed first records
// it to the error log.

use vicebench::{app, commands, telemetry};

fn main() {
    // A panic must leave a durable trace, not just die silently: the hook
    // appends the payload and source location to the error log next to the
    // exe (see `vicebench::error_log`). Installed before anything else can
    // panic, so even startup failures are captured.
    std::panic::set_hook(Box::new(vicebench::error_log::record_panic));

    if let Some(code) = vicebench::frame_access::asked_for(std::env::args_os().skip(1)) {
        std::process::exit(code);
    }

    // Before anything reads or repairs a file: a second copy would undo what the
    // first one is in the middle of.
    let files = vicebench::scene_files::asked_for(std::env::args_os().skip(1));
    if !vicebench::only_one::claim(!files.is_empty()) {
        if !files.is_empty() {
            vicebench::scene_files::hand_over(&files);
        }
        vicebench::only_one::show_the_other();
        return;
    }

    vicebench::data_home::bring_over();
    vicebench::scene_files::open(&files);

    // The runtime layer registry must exist before `App::new()` loads the
    // config: a persisted config naming a runtime-registered layer has to
    // deserialize (see `vicebench::runtime_registry`). `App::new()` drains
    // any load warnings it recorded into the startup warnings.
    vicebench::runtime_registry::init();

    let state = std::sync::Arc::new(std::sync::Mutex::new(app::App::new()));

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(state.clone())
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::refresh_hardware,
            commands::dismiss_onboarding,
            commands::reopen_onboarding,
            commands::list_adapters,
            commands::select_scene,
            commands::delete_scene,
            commands::rename_scene,
            commands::select_template,
            commands::save_scene,
            commands::discard_pending,
            commands::start_recording,
            commands::stop_recording,
            commands::start_freecam_scene,
            commands::add_cam_waypoint,
            commands::remove_cam_waypoint,
            commands::undo_cam_waypoint,
            commands::move_cam_waypoint_up,
            commands::move_cam_waypoint_down,
            commands::set_cam_waypoint_leg,
            commands::adjust_last_cam_waypoint_leg,
            commands::remove_cam_waypoints,
            commands::reorder_cam_waypoints,
            commands::set_cam_waypoint_label,
            commands::jump_cam_waypoint_to,
            commands::plan_scene,
            commands::try_plan,
            commands::generate_freecam_orbit,
            commands::preview_pending,
            commands::stop_preview,
            commands::drive_scene,
            commands::fly_scene,
            commands::capture_position,
            commands::teleport_to_catalog_location,
            commands::capture_weapon,
            commands::capture_wanted_level,
            commands::capture_vehicle,
            commands::capture_scene_state,
            commands::clear_scene_state,
            commands::update_scene_state,
            commands::resolve_vehicle_name,
            commands::resolve_weapon_name,
            commands::list_vehicle_catalog,
            commands::list_weapon_catalog,
            commands::list_location_catalog,
            commands::give_weapon_by_name,
            commands::spawn_vehicle_by_name,
            commands::install_reference_pack,
            commands::install_route_pack,
            commands::look_at_scene,
            commands::scene_details,
            commands::add_scene,
            commands::try_scene,
            commands::take_opened_scenes,
            commands::pick_scene_files,
            commands::copy_scene_file,
            commands::export_scene_dialog,
            commands::request_start_benchmark,
            commands::confirm_checkpoint,
            commands::cancel_checkpoint,
            commands::stop_benchmark,
            commands::queue_reference_suite,
            commands::queue_custom_suite,
            commands::start_test,
            commands::continue_test,
            commands::cancel_suite,
            commands::cancel_relaunch,
            commands::set_build_label,
            commands::set_driver_label,
            commands::set_benchmark_duration,
            commands::toggle_hud,
            commands::hud_closed,
            commands::delete_run,
            commands::get_run_detail,
            commands::list_history,
            commands::find_runs,
            commands::collector_staging_dir,
            commands::import_run_dialog,
            commands::import_runs_folder_dialog,
            commands::export_all_csv_dialog,
            commands::export_report_png_dialog,
            commands::export_report_html_dialog,
            commands::export_text_file_dialog,
            commands::create_ab_test,
            commands::delete_ab_test,
            commands::set_active_ab,
            commands::clear_active_ab,
            commands::ab_verdict,
            commands::repeatability_report,
            commands::run_ab_session,
            commands::set_baseline,
            commands::delete_baseline,
            commands::save_settings,
            commands::set_setting_pending,
            commands::clear_settings_pending,
            commands::read_settings_raw,
            commands::write_settings_raw,
            commands::set_runner_pick,
            commands::save_app_config,
            commands::plugin_status,
            commands::install_companion_plugin,
            commands::install_all_companion_plugins,
            commands::kerosene_status,
            commands::install_kerosene,
            commands::presentmon_status,
            commands::install_presentmon,
            commands::check_app_update,
            commands::install_app_update,
            commands::check_registry_update,
            commands::apply_registry_update,
            commands::discard_registry_update,
            commands::registry_update_status,
            commands::layer_freshness,
            commands::pick_folder,
            commands::pick_file,
            commands::report_frontend_error,
            commands::check_setup,
            commands::allow_frame_times,
            commands::problem_report,
        ])
        .setup(move |app| {
            telemetry::spawn(app.handle().clone(), state.clone());
            vicebench::scene_files::spawn(app.handle().clone());
            vicebench::hud_bridge::spawn(app.handle().clone(), state.clone());
            // Background freshness pass: re-checks every layer's upstream
            // registry on an interval and toasts when the active runner's
            // registry has updates (see `vicebench::layer_freshness`).
            vicebench::layer_freshness::spawn(state.clone());
            vicebench::layer_finder::spawn(app.handle().clone(), state.clone());
            // Reads the plugin's file, so not on this thread.
            std::thread::spawn(move || {
                vicebench::presentmon::clear_leftovers();
                vicebench::app_update::clear_leftovers();
                vicebench::plugin_install::warn_if_outdated(&state);
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running VIceBench");
}
