//! ViceBench: a standalone performance-benchmark companion for VODKA.
//!
//! This binary never touches the engine or the title. It drives VODKA
//! (and the title running under it) the same way a player would — by
//! watching the process from outside and, optionally, replaying a
//! recorded input macro — then records what happened. See
//! `docs/benchmark.md` at the repository root for the full guide.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod build_identity;
mod config_snapshot;
mod dxgi_vram;
mod hardware;
mod input_macro;
mod kerosene_addon_plugin;
mod metrics;
mod presentmon;
mod process_util;
mod run_record;
mod scene_templates;
mod settings_ini;
mod ui;
mod vendor;
mod vicehook_plugin;
mod window_util;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([900.0, 600.0])
            .with_title("ViceBench"),
        persist_window: true,
        ..Default::default()
    };

    eframe::run_native(
        "ViceBench",
        options,
        Box::new(|cc| Ok(Box::new(app::App::new(cc)))),
    )
}
