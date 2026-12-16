//! The settings.ini editor: every option the engine itself knows about
//! (`vendor::settings_registry::SETTINGS`, a vendored snapshot — see that
//! file's header), grouped, with its real description, a dropdown of
//! only the values it actually accepts, and a badge when a change needs
//! a restart. Nothing here is invented — the label, the description and
//! the choice list all come straight from that registry.

use eframe::egui::{self, RichText, Ui};

use crate::{
    app::{App, MessageKind},
    settings_ini::{self, Page, Setting, When},
    ui::theme,
};

pub fn show(ui: &mut Ui, app: &mut App) {
    header_bar(ui, app);
    ui.add_space(theme::SECTION_GAP);

    if app.settings_path.is_none() {
        theme::panel_card(ui).show(ui, |ui| {
            ui.label(
                RichText::new(
                    "Game settings weren't found yet. Set your VODKA folder in App settings — once the game has \
                     run at least once to create them.",
                )
                .color(theme::COLOR_WARN),
            );
        });
        return;
    }

    let filter = app.settings_filter.to_ascii_lowercase();
    let keep = |s: &'static Setting| -> bool {
        filter.is_empty() || s.label.to_ascii_lowercase().contains(&filter) || s.key.contains(filter.as_str())
    };

    let mut picture: Vec<&'static Setting> = Vec::new();
    let mut hdr: Vec<&'static Setting> = Vec::new();
    let mut experimental: Vec<&'static Setting> = Vec::new();
    for setting in settings_ini::ini_settings() {
        if !keep(setting) {
            continue;
        }
        match (setting.page, setting.key.starts_with("hdr")) {
            (Page::Picture, true) => hdr.push(setting),
            (Page::Picture, false) => picture.push(setting),
            (Page::Untested, _) => experimental.push(setting),
        }
    }

    egui::ScrollArea::vertical().show(ui, |ui| {
        group(ui, app, "Picture", "tested on this layer", &picture);
        ui.add_space(theme::ROW_GAP);
        group(ui, app, "HDR tuning", "only matters with HDR10 on", &hdr);
        ui.add_space(theme::ROW_GAP);
        group(ui, app, "Experimental", "effect on this host not fully confirmed \u{2014} change one at a time", &experimental);
        ui.add_space(theme::ROW_GAP);
        launch_only_note(ui);
    });
}

fn header_bar(ui: &mut Ui, app: &mut App) {
    theme::panel_card(ui).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label("Filter:");
            ui.add(egui::TextEdit::singleline(&mut app.settings_filter).hint_text("e.g. hdr, frame generation, draw scale").desired_width(220.0));
            if let Some(path) = &app.settings_path {
                ui.label(RichText::new("\u{24d8}").color(theme::COLOR_MUTED_TEXT))
                    .on_hover_text(format!("Reads and writes: {}", path.display()));
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let dirty = app.settings_pending != app.settings_values;
                if ui.add_enabled(dirty, egui::Button::new("Save changes").fill(theme::COLOR_ACCENT)).clicked() {
                    save(app);
                }
                if ui.add_enabled(dirty, egui::Button::new("Revert")).clicked() {
                    app.settings_pending = app.settings_values.clone();
                }
                if dirty {
                    theme::pill(ui, "unsaved changes", theme::COLOR_WARN);
                }
            });
        });
    });
}

fn save(app: &mut App) {
    let Some(path) = app.settings_path.clone() else { return };
    match settings_ini::save(&path, &app.settings_pending) {
        Ok(()) => {
            app.settings_values = app.settings_pending.clone();
            app.notify("Saved. Changes marked \u{201c}needs restart\u{201d} apply next time VODKA launches.", MessageKind::Info);
        }
        Err(e) => app.notify(format!("Couldn't save your game settings: {e:#}"), MessageKind::Error),
    }
}

fn group(ui: &mut Ui, app: &mut App, title: &'static str, subtitle: &str, settings: &[&'static Setting]) {
    if settings.is_empty() {
        return;
    }
    let expanded = *app.settings_expanded.get(title).unwrap_or(&false);
    theme::panel_card(ui).show(ui, |ui| {
        let header_clicked = ui
            .horizontal(|ui| {
                let arrow = if expanded { "\u{25be}" } else { "\u{25b8}" };
                let clicked = ui.add(egui::Label::new(RichText::new(format!("{arrow} {title}")).strong()).sense(egui::Sense::click())).clicked();
                ui.label(RichText::new(format!("{} settings, {subtitle}", settings.len())).size(11.5).color(theme::COLOR_MUTED_TEXT));
                clicked
            })
            .inner;
        if header_clicked {
            app.settings_expanded.insert(title, !expanded);
        }

        if expanded {
            ui.add_space(6.0);
            for (i, setting) in settings.iter().copied().enumerate() {
                if i > 0 {
                    ui.separator();
                }
                setting_row(ui, app, setting);
            }
        }
    });
}

fn setting_row(ui: &mut Ui, app: &mut App, setting: &'static Setting) {
    ui.horizontal(|ui| {
        let desc_width = (ui.available_width() * 0.56).max(160.0);
        ui.vertical(|ui| {
            ui.set_width(desc_width);
            ui.label(RichText::new(setting.label).size(14.0));
            theme::wrapped(ui, setting.about, theme::COLOR_MUTED_TEXT, desc_width);
        });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let current = app.settings_pending.get(setting.key).map(String::as_str).unwrap_or("Default").to_string();
            egui::ComboBox::from_id_salt(setting.key).selected_text(&current).show_ui(ui, |ui| {
                let mut selected = current.clone();
                if ui.selectable_value(&mut selected, "Default".to_string(), "Default").clicked() {
                    app.settings_pending.remove(setting.key);
                }
                for choice in setting.choices {
                    if ui.selectable_value(&mut selected, choice.text.to_string(), choice.text).clicked() {
                        app.settings_pending.insert(setting.key.to_string(), choice.text.to_string());
                    }
                }
            });

            if let When::Start(reason) = setting.when {
                theme::pill(ui, "needs restart", theme::COLOR_WARN).on_hover_text(reason);
            }
            if let Some(env) = setting.env {
                theme::pill(ui, &format!("overridable via {env}"), theme::COLOR_MUTED_TEXT);
            }
        });
    });
}

fn launch_only_note(ui: &mut Ui) {
    let launch_only: Vec<&'static Setting> = settings_ini::launch_only_settings().collect();
    if launch_only.is_empty() {
        return;
    }
    theme::panel_card(ui).show(ui, |ui| {
        ui.label(RichText::new("Set at launch, not here").strong());
        theme::wrapped(
            ui,
            "These are passed as a launch option (by the VODKA launcher, or its environment variable) instead \u{2014} change them there.",
            theme::COLOR_MUTED_TEXT,
            ui.available_width(),
        );
        ui.add_space(6.0);
        for setting in launch_only {
            ui.horizontal(|ui| {
                ui.label(RichText::new(setting.label).strong());
                if let Some(env) = setting.env {
                    theme::pill(ui, env, theme::COLOR_MUTED_TEXT);
                }
            });
            theme::wrapped(ui, setting.about, theme::COLOR_MUTED_TEXT, ui.available_width());
        }
    });
}
