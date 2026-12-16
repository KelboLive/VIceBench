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

        // A recording runs in the background on a global hotkey, with no
        // window of its own, so this is the one place (besides the HUD)
        // that says it's still going — easy to otherwise forget about
        // once you've alt-tabbed into the game.
        if app.input.is_recording() {
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            let elapsed = app.input.recording_elapsed().as_secs() as u32;
            let blink = (ui.input(|i| i.time) * 2.0).sin() > 0.0;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            if blink {
                ui.painter().circle_filled(rect.center(), 4.0, theme::COLOR_BAD);
            }
            ui.label(
                RichText::new(format!("Recording… {}:{:02}", elapsed / 60, elapsed % 60))
                    .strong()
                    .color(theme::COLOR_BAD)
                    .size(12.5),
            );
        }
    });
    ui.add_space(6.0);
}

/// A thin, three-step "getting started" strip: point at VODKA, get a
/// scene, run a benchmark. Shows only while at least one step is
/// incomplete, highlights whichever one is next, and disappears for good
/// once all three are done or the person dismisses it — low floor for a
/// first run, invisible to everyone past it.
fn onboarding_steps(app: &App) -> [(&'static str, bool, Tab); 3] {
    [
        ("Point vicebench at your VODKA folder", app.config.vodka_root.is_some(), Tab::AppSettings),
        ("Record or install a scene", !app.scenes.is_empty(), Tab::Scenes),
        ("Run a benchmark", !app.history.is_empty(), Tab::Dashboard),
    ]
}

/// Locks in a permanent dismissal the moment all three steps are done, so
/// the banner never flickers back on later (e.g. if history were ever
/// cleared). Call once per frame, before deciding whether to show it.
pub fn onboarding_tick(app: &mut App) {
    if !app.config.onboarding_dismissed && onboarding_steps(app).iter().all(|(_, done, _)| *done) {
        app.config.onboarding_dismissed = true;
        app.config.save();
    }
}

/// Whether `onboarding_banner` has anything to show — call this first so
/// the caller can skip allocating a panel for it at all once it's done,
/// rather than showing an empty strip forever after setup.
pub fn onboarding_visible(app: &App) -> bool {
    !app.config.onboarding_dismissed
}

pub fn onboarding_banner(ui: &mut Ui, app: &mut App) {
    let steps = onboarding_steps(app);
    let next_tab = steps.iter().find(|(_, done, _)| !done).map(|(_, _, tab)| *tab);

    theme::notice(ui, theme::COLOR_ACCENT, 0.10, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Getting started").strong());
            ui.add_space(10.0);
            for (label, done, tab) in steps {
                let color = if done { theme::COLOR_GOOD } else { theme::COLOR_MUTED_TEXT };
                let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                if done {
                    ui.painter().circle_filled(rect.center(), 4.0, color);
                } else {
                    ui.painter().circle_stroke(rect.center(), 4.0, egui::Stroke::new(1.3_f32, color));
                }
                let text = if done { RichText::new(label).color(color).strikethrough() } else { RichText::new(label).color(color) };
                if ui.add(egui::Label::new(text).sense(egui::Sense::click())).clicked() && !done {
                    app.tab = tab;
                }
                ui.add_space(12.0);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("✕").on_hover_text("Hide this — won't show again").clicked() {
                    app.config.onboarding_dismissed = true;
                    app.config.save();
                }
                if let Some(tab) = next_tab {
                    if ui.button("Next step").clicked() {
                        app.tab = tab;
                    }
                }
            });
        });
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
    ui.painter().add(egui::Shape::line(points, egui::Stroke::new(1.5_f32, color)));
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
