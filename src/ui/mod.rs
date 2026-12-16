pub mod app_settings;
pub mod dashboard;
pub mod game_settings;
pub mod history;
pub mod hud;
pub mod scenes;
pub mod theme;

use eframe::egui::{self, RichText, Ui};

use crate::{app::{App, MessageKind, Tab}, hardware::HardwareInfo};

pub fn tab_bar(ui: &mut Ui, app: &mut App) {
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        for (tab, label) in [
            (Tab::Dashboard, "Dashboard"),
            (Tab::Scenes, "Scenes"),
            (Tab::History, "History"),
            (Tab::GameSettings, "Game settings"),
            (Tab::AppSettings, "App settings"),
        ] {
            let selected = app.tab == tab;
            let text = if selected { RichText::new(label).strong() } else { RichText::new(label) };
            if ui.selectable_label(selected, text).clicked() {
                app.tab = tab;
            }
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(8.0);
        let (dot, status) = if app.monitor.is_attached() {
            (theme::COLOR_GOOD, format!("Attached · {} (pid {})", app.config.target_exe, app.monitor.pid().unwrap_or(0)))
        } else {
            (theme::COLOR_MUTED_TEXT, format!("Waiting for {}…", app.config.target_exe))
        };
        let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 4.0, dot);
        ui.label(RichText::new(status).color(theme::COLOR_MUTED_TEXT).size(12.5));
    });
    ui.add_space(6.0);
}

pub fn toast(ui: &mut Ui, text: &str, kind: MessageKind) {
    let color = match kind {
        MessageKind::Info => theme::COLOR_ACCENT,
        MessageKind::Warn => theme::COLOR_WARN,
        MessageKind::Error => theme::COLOR_BAD,
    };
    egui::Frame::none()
        .fill(color.gamma_multiply(0.14))
        .rounding(egui::Rounding::same(theme::CARD_RADIUS))
        .inner_margin(egui::Margin::symmetric(12.0, 8.0))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(color).size(12.5));
        });
    ui.add_space(6.0);
}

/// A simple sparkline used inside stat cards and the frame-time graph's
/// small previews. `values` are plotted left-to-right, oldest to newest.
pub fn sparkline(ui: &mut Ui, values: &[f64], color: egui::Color32, height: f32) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    if values.len() < 2 {
        return;
    }
    let min = values.iter().copied().fold(f64::MAX, f64::min);
    let max = values.iter().copied().fold(f64::MIN, f64::max);
    let span = (max - min).max(1e-6);
    let points: Vec<egui::Pos2> = values
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let x = rect.left() + (i as f32 / (values.len() - 1) as f32) * rect.width();
            let y = rect.bottom() - ((v - min) / span) as f32 * rect.height();
            egui::pos2(x, y)
        })
        .collect();
    ui.painter().add(egui::Shape::line(points, egui::Stroke::new(1.5, color)));
}

/// A compact, consistent hardware summary line — used on Dashboard, App
/// settings and every History run's detail so "what ran this" is always
/// one glance away, never buried in a JSON file.
pub fn hardware_summary(ui: &mut Ui, hw: &HardwareInfo) {
    ui.horizontal_wrapped(|ui| {
        theme::pill(ui, &format!("CPU: {} ({} cores)", hw.cpu_name, hw.logical_cores), theme::COLOR_MUTED_TEXT);
        theme::pill(ui, &format!("GPU: {} ({:.0} MB VRAM)", hw.gpu_name, hw.gpu_vram_total_mb), theme::COLOR_MUTED_TEXT);
        theme::pill(ui, &format!("RAM: {:.0} GB", hw.ram_total_mb / 1024.0), theme::COLOR_MUTED_TEXT);
        theme::pill(ui, &hw.os, theme::COLOR_MUTED_TEXT);
    });
}
