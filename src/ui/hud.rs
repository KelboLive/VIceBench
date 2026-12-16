//! A tiny always-on-top overlay window with the live numbers that matter
//! mid-run (FPS, frame time, CPU, hitches, progress), so you don't have
//! to alt-tab back to the main vicebench window just to check whether
//! a benchmark is still going well. Toggled from the Dashboard; drawn as
//! its own `egui` viewport (a real second OS window), not a popup inside
//! the main one.

use eframe::egui::{self, RichText, Ui};

use crate::app::App;

/// An owned copy of just the numbers the HUD shows, captured once per
/// frame before `show_viewport_immediate` is called — the viewport's
/// closure can't hold a live reference back into `App`.
#[derive(Clone)]
pub struct HudSnapshot {
    pub attached: bool,
    pub running: bool,
    pub scene_name: String,
    pub elapsed_s: f32,
    pub target_s: f32,
    pub fps: f64,
    pub frame_ms: f64,
    pub cpu_process_percent: f32,
    pub vram_used_mb: f64,
    pub hitch_count: usize,
}

impl HudSnapshot {
    pub fn capture(app: &App) -> Self {
        match &app.active_run {
            Some(run) => {
                let last = run.samples.last();
                Self {
                    attached: app.monitor.is_attached(),
                    running: true,
                    scene_name: run.scene_name.clone(),
                    elapsed_s: run.elapsed().as_secs_f32(),
                    target_s: run.target_duration.as_secs_f32(),
                    fps: last.map(|s| s.fps).unwrap_or(0.0),
                    frame_ms: last.map(|s| s.frame_ms).unwrap_or(0.0),
                    cpu_process_percent: last.map(|s| s.cpu_process_percent).unwrap_or(0.0),
                    vram_used_mb: last.map(|s| s.vram_used_mb).unwrap_or(0.0),
                    hitch_count: run.hitches.len(),
                }
            }
            None => Self {
                attached: app.monitor.is_attached(),
                running: false,
                scene_name: String::new(),
                elapsed_s: 0.0,
                target_s: 0.0,
                fps: 0.0,
                frame_ms: 0.0,
                cpu_process_percent: 0.0,
                vram_used_mb: 0.0,
                hitch_count: 0,
            },
        }
    }
}

pub fn draw(ui: &mut Ui, s: &HudSnapshot) {
    if !s.running {
        ui.centered_and_justified(|ui| {
            ui.label(RichText::new(if s.attached { "Waiting for a benchmark to start…" } else { "Game not attached" }).color(crate::ui::theme::COLOR_MUTED_TEXT));
        });
        return;
    }

    ui.label(RichText::new(&s.scene_name).strong().size(14.0));
    ui.add_space(4.0);

    egui::Grid::new("hud_grid").num_columns(2).spacing([10.0, 3.0]).show(ui, |ui| {
        ui.label(RichText::new("FPS").size(11.0).color(crate::ui::theme::COLOR_MUTED_TEXT));
        ui.label(RichText::new(format!("{:.1}", s.fps)).strong());
        ui.end_row();

        ui.label(RichText::new("Frame").size(11.0).color(crate::ui::theme::COLOR_MUTED_TEXT));
        ui.label(RichText::new(format!("{:.1} ms", s.frame_ms)).strong());
        ui.end_row();

        ui.label(RichText::new("CPU").size(11.0).color(crate::ui::theme::COLOR_MUTED_TEXT));
        ui.label(RichText::new(format!("{:.0}%", s.cpu_process_percent)).strong());
        ui.end_row();

        ui.label(RichText::new("VRAM").size(11.0).color(crate::ui::theme::COLOR_MUTED_TEXT));
        ui.label(RichText::new(format!("{:.0} MB", s.vram_used_mb)).strong());
        ui.end_row();

        ui.label(RichText::new("Hitches").size(11.0).color(crate::ui::theme::COLOR_MUTED_TEXT));
        let hitch_color = if s.hitch_count == 0 { crate::ui::theme::COLOR_GOOD } else { crate::ui::theme::COLOR_WARN };
        ui.label(RichText::new(s.hitch_count.to_string()).strong().color(hitch_color));
        ui.end_row();
    });

    ui.add_space(6.0);
    let progress = (s.elapsed_s / s.target_s.max(0.001)).clamp(0.0, 1.0);
    ui.add(egui::ProgressBar::new(progress).text(format!("{:.0}s / {:.0}s", s.elapsed_s, s.target_s)));
}
