//! The Scenes tab: record a real driving/walkthrough lap once by hand,
//! save it, then pick it on the Dashboard to replay automatically for
//! every later benchmark run.

use eframe::egui::{self, RichText, Ui};

use crate::{
    app::{App, MessageKind},
    scene_templates::SCENE_TEMPLATES,
    ui::theme,
};

pub fn show(ui: &mut Ui, app: &mut App) {
    if let Some(err) = app.input.listener_error() {
        theme::notice(ui, theme::COLOR_BAD, 0.14, |ui| {
            ui.label(RichText::new(err).color(theme::COLOR_BAD).size(12.5));
        });
        ui.add_space(theme::ROW_GAP);
    }

    recorder_card(ui, app);
    ui.add_space(theme::SECTION_GAP);
    ui.horizontal(|ui| {
        theme::section_title(ui, "Saved scenes");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Install reference scene pack").on_hover_text("Adds the bundled community reference scenes (if this build ships any) to the list below, alongside anything you've recorded yourself.").clicked() {
                app.install_reference_pack();
            }
        });
    });
    ui.add_space(6.0);
    scene_list(ui, app);
}

fn recorder_card(ui: &mut Ui, app: &mut App) {
    theme::panel_card(ui).show(ui, |ui| {
        ui.label(RichText::new("Record a new scene").strong());
        theme::wrapped(
            ui,
            "Stage the scene first, however you like \u{2014} use Kerosene's own menu to spawn a vehicle, equip \
             weapons, flip on god mode, whatever this scene calls for. Once you're set up, press Start recording: \
             every key press, mouse move and click from that point on is captured with its timing and replayed \
             exactly the same way on every benchmark run, so repeated runs compare like for like.",
            theme::COLOR_MUTED_TEXT,
            ui.available_width(),
        );
        ui.add_space(8.0);

        if app.config.vicehook_plugin_dir.is_some() {
            let mut overlay_on = app.plugin_overlay_on;
            if ui
                .checkbox(&mut overlay_on, "Show position overlay in-game")
                .on_hover_text("A small on-screen readout of your current coordinates, from ViceBenchNatives — handy while walking/driving to a scene's start spot.")
                .changed()
            {
                app.set_plugin_overlay(overlay_on);
            }
            ui.add_space(6.0);
        }

        if !app.input.is_recording() && app.pending_macro.is_none() {
            template_picker(ui, app);
            ui.add_space(8.0);
        }

        if let Some(label) = app.input.hotkey_label() {
            ui.label(RichText::new(format!("Hotkey: press {label} anywhere to start/stop — no need to switch back to this window.")).size(11.0).color(theme::COLOR_MUTED_TEXT));
            ui.add_space(6.0);
        }

        if app.pending_macro.is_some() {
            let event_summary = app.pending_macro.as_ref().map(|m| format!("{:.0}s · {} events", m.duration_ms as f64 / 1000.0, m.events.len())).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.label("Name:");
                ui.add(egui::TextEdit::singleline(&mut app.recording_name).desired_width(220.0));
                ui.label(RichText::new(event_summary).color(theme::COLOR_MUTED_TEXT));
            });
            ui.horizontal(|ui| {
                ui.label("Category (optional):");
                if let Some(pending) = &mut app.pending_macro {
                    ui.add(egui::TextEdit::singleline(&mut pending.category).hint_text("e.g. Driving, Mayhem, Crowd").desired_width(200.0));
                }
            });
            ui.add_space(6.0);

            egui::CollapsingHeader::new("Advanced setup").default_open(false).show(ui, |ui| {
                ui.add_space(2.0);
                ui.label(RichText::new("Starting checkpoint").size(12.0));
                if let Some(pending) = &mut app.pending_macro {
                    ui.add(egui::TextEdit::singleline(&mut pending.starting_checkpoint).hint_text("e.g. Kerosene bookmark: Highway Loop Start").desired_width(f32::INFINITY))
                        .on_hover_text(
                            "What has to be true right before you press Start, so a later run — yours or someone \
                             else's — matches. A short recipe for anything \"Starting state\" below doesn't capture.",
                        );
                }
                ui.add_space(8.0);

                ui.label(RichText::new("Requires").size(12.0));
                let mut requires_text = app.pending_macro.as_ref().map(|m| m.requires_mods.join(", ")).unwrap_or_default();
                let requires_response = ui
                    .add(egui::TextEdit::singleline(&mut requires_text).hint_text("e.g. Kerosene").desired_width(f32::INFINITY))
                    .on_hover_text("Third-party tools a later run of this scene depends on. Comma-separated — shown to anyone who loads this scene.");
                if requires_response.changed() {
                    if let Some(pending) = &mut app.pending_macro {
                        pending.requires_mods = requires_text.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                    }
                }
                ui.add_space(10.0);

                ui.label(RichText::new("Starting state").size(12.0));
                theme::wrapped(
                    ui,
                    "Capture what you just set up so this scene applies it automatically next run, instead of \
                     needing it redone by hand every time.",
                    theme::COLOR_MUTED_TEXT,
                    ui.available_width(),
                );
                ui.add_space(4.0);

                let vicehook_dir = app.config.vicehook_plugin_dir.clone();
                let kerosene_dir = app.config.kerosene_addon_dir.clone();
                ui.horizontal(|ui| {
                    let position_btn = ui
                        .add_enabled(vicehook_dir.is_some(), egui::Button::new("Capture position"))
                        .on_hover_text("Stand where this scene should start, then click this.")
                        .on_disabled_hover_text("Set a GTA VI mods folder in App settings first.");
                    if position_btn.clicked() {
                        if let Some(dir) = &vicehook_dir {
                            match crate::vicehook_plugin::get_position(dir) {
                                Ok((x, y, z, heading)) => {
                                    if let Some(pending) = &mut app.pending_macro {
                                        let state = pending.scene_state.get_or_insert_with(Default::default);
                                        state.x = x;
                                        state.y = y;
                                        state.z = z;
                                        state.heading = heading;
                                    }
                                    app.notify("Position captured.", MessageKind::Info);
                                }
                                Err(e) => app.notify(format!("Couldn't capture position: {e:#}"), MessageKind::Error),
                            }
                        }
                    }

                    let weapon_btn = ui
                        .add_enabled(vicehook_dir.is_some(), egui::Button::new("Capture weapon"))
                        .on_hover_text("Equip the weapon this scene should start with, then click this.")
                        .on_disabled_hover_text("Set a GTA VI mods folder in App settings first.");
                    if weapon_btn.clicked() {
                        if let Some(dir) = &vicehook_dir {
                            match crate::vicehook_plugin::get_weapon(dir) {
                                Ok(hash) => {
                                    if let Some(pending) = &mut app.pending_macro {
                                        pending.scene_state.get_or_insert_with(Default::default).weapon_hash = Some(hash);
                                    }
                                    app.notify("Weapon captured.", MessageKind::Info);
                                }
                                Err(e) => app.notify(format!("Couldn't capture weapon: {e:#}"), MessageKind::Error),
                            }
                        }
                    }

                    let vehicle_btn = ui
                        .add_enabled(kerosene_dir.is_some(), egui::Button::new("Capture vehicle"))
                        .on_hover_text("Spawn the vehicle this scene should start in, with Kerosene's own Vehicle Spawner, then click this.")
                        .on_disabled_hover_text("Set a Kerosene addon folder in App settings first.");
                    if vehicle_btn.clicked() {
                        if let Some(dir) = &kerosene_dir {
                            match crate::kerosene_addon_plugin::capture_vehicle(dir) {
                                Ok(key) => {
                                    if let Some(pending) = &mut app.pending_macro {
                                        pending.scene_state.get_or_insert_with(Default::default).vehicle_model_key = Some(key);
                                    }
                                    app.notify("Vehicle captured.", MessageKind::Info);
                                }
                                Err(e) => app.notify(format!("Couldn't capture vehicle: {e:#}"), MessageKind::Error),
                            }
                        }
                    }

                    let has_state = app.pending_macro.as_ref().is_some_and(|m| m.scene_state.is_some());
                    if ui.add_enabled(has_state, egui::Button::new("Clear")).on_hover_text("Clears everything captured here for this scene.").clicked() {
                        if let Some(pending) = &mut app.pending_macro {
                            pending.scene_state = None;
                        }
                    }
                });

                if let Some(pending) = &mut app.pending_macro {
                    if let Some(state) = &mut pending.scene_state {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "x {:.1}  y {:.1}  z {:.1}  heading {:.3}{}{}",
                                state.x,
                                state.y,
                                state.z,
                                state.heading,
                                state.weapon_hash.map(|h| format!("  \u{2022}  weapon {h:#x}")).unwrap_or_default(),
                                state.vehicle_model_key.map(|k| format!("  \u{2022}  vehicle {k:#x}")).unwrap_or_default(),
                            ))
                            .color(theme::COLOR_MUTED_TEXT)
                            .size(11.0),
                        );
                        ui.horizontal(|ui| {
                            ui.label("Weather id:");
                            ui.add(egui::TextEdit::singleline(&mut state.weather).hint_text("e.g. am_clear — optional").desired_width(140.0));
                            ui.checkbox(&mut state.weather_frozen, "Frozen");
                            ui.checkbox(&mut state.clear_wanted_level, "Clear wanted level");
                            ui.checkbox(&mut state.invincible, "God mode")
                                .on_hover_text("Set by hand — there's no way to read this back from the game, so \"Capture\" can't fill it in for you.");
                        });
                    }
                }
            });
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                let name_ok = !app.recording_name.trim().is_empty();
                if ui.add_enabled(name_ok, egui::Button::new("Save scene").fill(theme::COLOR_ACCENT)).clicked() {
                    if let Some(mut to_save) = app.pending_macro.clone() {
                        to_save.name = app.recording_name.trim().to_string();
                        match to_save.save(&app.config.scenes_dir_abs()) {
                            Ok(()) => {
                                app.pending_macro = None;
                                app.recording_name.clear();
                                app.refresh_scenes();
                                app.notify("Scene saved.", MessageKind::Info);
                            }
                            Err(e) => app.notify(format!("Couldn't save the scene: {e:#}"), MessageKind::Error),
                        }
                    }
                }
                if ui.button("Discard").clicked() {
                    app.pending_macro = None;
                }
                if app.input.is_playing() {
                    if ui.add(egui::Button::new("Stop preview").fill(theme::COLOR_WARN)).clicked() {
                        app.input.stop_playback();
                    }
                } else if ui.button("Preview…").clicked() {
                    if let Some(pending) = app.pending_macro.clone() {
                        if app.monitor.is_attached() {
                            let hwnd = app.monitor.pid().and_then(crate::window_util::find_window_for_pid);
                            app.input.play(pending, std::time::Duration::from_secs_f64(app.config.pre_roll_s), None, hwnd);
                            app.notify("Replaying the recording once — watch it, then come back here to save or discard.", MessageKind::Info);
                        } else {
                            app.notify("Launch the game first — Preview replays the recording into it, same as a real run.", MessageKind::Warn);
                        }
                    }
                }
                if !name_ok {
                    ui.label(RichText::new("Name it before saving.").color(theme::COLOR_WARN).size(12.0));
                }
            });
        } else if app.input.is_recording() {
            let elapsed = app.input.recording_elapsed().as_secs_f32();
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 5.0, theme::COLOR_BAD);
                ui.label(RichText::new(format!("Recording… {elapsed:.0}s, {} events", app.input.recorded_event_count())).strong());
            });
            ui.add_space(6.0);
            if ui.add(egui::Button::new("Stop recording").fill(theme::COLOR_BAD)).clicked() {
                let macro_ = app.input.stop_recording(String::new());
                if macro_.events.is_empty() {
                    app.notify("No input was captured — make sure VODKA (or any window) had focus while recording.", MessageKind::Warn);
                } else {
                    app.pending_macro = Some(macro_);
                    app.apply_selected_template();
                }
            }
        } else if ui.add(egui::Button::new("Start recording").fill(theme::COLOR_ACCENT)).clicked() {
            app.input.start_recording();
        }
    });
}

fn template_picker(ui: &mut Ui, app: &mut App) {
    ui.label(RichText::new("Recording a reference scene? Pick which one:").size(12.5));
    ui.horizontal_wrapped(|ui| {
        if ui.selectable_label(app.selected_template.is_none(), "Custom (no template)").clicked() {
            app.selected_template = None;
        }
        for (i, tpl) in SCENE_TEMPLATES.iter().enumerate() {
            if ui.selectable_label(app.selected_template == Some(i), tpl.name).clicked() {
                app.selected_template = Some(i);
            }
        }
    });

    if let Some(tpl) = app.selected_template.and_then(|i| SCENE_TEMPLATES.get(i)) {
        ui.add_space(6.0);
        theme::notice(ui, theme::COLOR_ACCENT, 0.08, |ui| {
            theme::wrapped(ui, tpl.targets, theme::COLOR_MUTED_TEXT, ui.available_width());
            ui.add_space(4.0);
            for (i, step) in tpl.checklist.iter().enumerate() {
                ui.label(RichText::new(format!("{}. {step}", i + 1)).size(12.0));
            }
            if !tpl.requires.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for r in tpl.requires {
                        theme::pill(ui, &format!("requires {r}"), theme::COLOR_WARN);
                    }
                });
            }
        });
        ui.label(RichText::new("Do the setup above first, then Start recording (or press the hotkey) and perform it.").size(11.0).color(theme::COLOR_MUTED_TEXT));
    }
}

fn scene_list(ui: &mut Ui, app: &mut App) {
    if app.scenes.is_empty() {
        theme::panel_card(ui).show(ui, |ui| {
            ui.label(RichText::new("No scenes yet — record one above.").color(theme::COLOR_MUTED_TEXT));
        });
        return;
    }

    let mut delete_index: Option<usize> = None;
    for (i, (path, macro_)) in app.scenes.clone().iter().enumerate() {
        theme::panel_card(ui).show(ui, |ui| {
            ui.horizontal(|ui| {
                let selected = app.selected_scene == Some(i);
                if ui.selectable_label(selected, RichText::new(&macro_.name).strong()).clicked() {
                    app.selected_scene = Some(i);
                }
                if !macro_.category.is_empty() {
                    theme::pill(ui, &macro_.category, theme::COLOR_MUTED_TEXT);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Delete").clicked() {
                        delete_index = Some(i);
                    }
                    ui.label(
                        RichText::new(format!("{:.0}s · {} events", macro_.duration_ms as f64 / 1000.0, macro_.events.len()))
                            .color(theme::COLOR_MUTED_TEXT)
                            .size(12.0),
                    );
                });
            });
            if !macro_.starting_checkpoint.is_empty() || !macro_.requires_mods.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if !macro_.starting_checkpoint.is_empty() {
                        theme::pill(ui, &format!("starts at: {}", macro_.starting_checkpoint), theme::COLOR_ACCENT);
                    }
                    for m in &macro_.requires_mods {
                        theme::pill(ui, &format!("requires {m}"), theme::COLOR_WARN);
                    }
                });
            }
            let _ = path;
        });
        ui.add_space(6.0);
    }

    if let Some(i) = delete_index {
        if let Some((path, _)) = app.scenes.get(i).cloned() {
            let _ = std::fs::remove_file(&path);
            if app.selected_scene == Some(i) {
                app.selected_scene = None;
            }
            app.refresh_scenes();
        }
    }
}
