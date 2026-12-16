//! Settings for ViceBench itself: where VODKA lives, how frame timing
//! is captured, what counts as a stutter, and defaults for new runs.
//! Every field has a one-line explanation beside it, the same way the
//! Game settings tab explains the engine's own options.

use eframe::egui::{self, RichText, Ui};

use crate::{
    app::{App, MessageKind},
    dxgi_vram,
    ui::theme,
};

pub fn show(ui: &mut Ui, app: &mut App) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        hardware_card(ui, app);
        ui.add_space(theme::SECTION_GAP);
        paths_card(ui, app);
        ui.add_space(theme::SECTION_GAP);
        frame_timing_card(ui, app);
        ui.add_space(theme::SECTION_GAP);
        hitch_card(ui, app);
        ui.add_space(theme::SECTION_GAP);
        defaults_card(ui, app);
        ui.add_space(theme::SECTION_GAP);

        if ui.add(egui::Button::new("Save app settings").fill(theme::COLOR_ACCENT)).clicked() {
            apply_and_save(app);
        }
    });
}

fn hardware_card(ui: &mut Ui, app: &mut App) {
    theme::panel_card(ui).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Your hardware").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Refresh").clicked() {
                    app.hardware = crate::hardware::probe(app.config.vram_adapter_index);
                }
            });
        });
        theme::wrapped(
            ui,
            "Recorded with every benchmark run so results stay comparable across different machines — this is what the community Compare view groups and labels runs by.",
            theme::COLOR_MUTED_TEXT,
            ui.available_width(),
        );
        ui.add_space(6.0);
        crate::ui::hardware_summary(ui, &app.hardware);
    });
}

fn field_row(ui: &mut Ui, label: &str, about: &str, add_control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            // Same ratio-with-a-floor approach as game_settings.rs's
            // setting_row, so a narrow window shrinks the control column
            // first rather than crushing the description text to nothing.
            ui.set_width((ui.available_width() * 0.6).max(160.0));
            ui.label(RichText::new(label).strong());
            theme::wrapped(ui, about, theme::COLOR_MUTED_TEXT, ui.available_width());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add_control);
    });
    ui.add_space(8.0);
}

fn path_picker(ui: &mut Ui, path: &mut Option<std::path::PathBuf>, pick_folder: bool, filter_name: &str, filter_ext: &[&str]) {
    let text = path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "not set".to_string());
    ui.label(RichText::new(text).size(12.0));
    if ui.button("Browse…").clicked() {
        let chosen = if pick_folder {
            rfd::FileDialog::new().pick_folder()
        } else {
            rfd::FileDialog::new().add_filter(filter_name, filter_ext).pick_file()
        };
        if let Some(p) = chosen {
            *path = Some(p);
        }
    }
    if path.is_some() && ui.button("Clear").clicked() {
        *path = None;
    }
}

fn paths_card(ui: &mut Ui, app: &mut App) {
    theme::panel_card(ui).show(ui, |ui| {
        ui.label(RichText::new("Paths").strong());
        ui.add_space(6.0);

        field_row(
            ui,
            "VODKA folder",
            "Where vodka.exe / vodka-launcher.exe live. Used to auto-find settings.ini (via launcher-config.json's \
             data folder) and, if it's a git checkout, to tag each run with the commit it was built from. \
             vicebench looks for it in a few common spots on its own first — only set this if it guessed wrong \
             or couldn't find it.",
            |ui| path_picker(ui, &mut app.config.vodka_root, true, "", &[]),
        );

        field_row(
            ui,
            "GTA VI mods folder",
            "Where ViceBenchNatives.asi (vicehook-plugin/) is loaded from, if you've built and \
             installed it. Lets scenes capture and auto-apply their starting position/weather/wanted level instead \
             of the manual \"in position?\" confirmation. Leave empty to keep using the manual confirmation only.",
            |ui| path_picker(ui, &mut app.config.vicehook_plugin_dir, true, "", &[]),
        );

        field_row(
            ui,
            "Kerosene addon folder",
            "Where ViceBenchControl.asi (kerosene-addon/) writes its files from, if you've built \
             and installed it alongside Kerosene itself -- normally mods\\Kerosene\\addons\\io.github.vicebench.control\\. \
             Separate from the GTA VI mods folder above: a different plugin, only for capturing and respawning a \
             vehicle picked with Kerosene's own Vehicle Spawner. Leave empty to skip vehicle capture/auto-spawn only \
             -- everything else above still works without it.",
            |ui| path_picker(ui, &mut app.config.kerosene_addon_dir, true, "", &[]),
        );

        field_row(
            ui,
            "Target process name",
            "The executable this tool watches for CPU, memory and frame timing. The default matches the title \
             VODKA runs; change it only if you've renamed the executable.",
            |ui| {
                ui.add(egui::TextEdit::singleline(&mut app.config.target_exe).desired_width(220.0));
            },
        );

        field_row(
            ui,
            "settings.ini override",
            "Leave unset to use the VODKA folder above. Set this only if settings.ini lives somewhere the launcher \
             config doesn't point to, or you're pointing at a fresh file before the game has created one.",
            |ui| path_picker(ui, &mut app.config.settings_ini_override, false, "ini", &["ini"]),
        );

        field_row(
            ui,
            "Output folder for runs",
            "Where each benchmark's run.json, samples.csv and hitches.csv are saved. Relative paths are resolved \
             next to this tool's own executable.",
            |ui| {
                let mut text = app.config.output_dir.display().to_string();
                if ui.add(egui::TextEdit::singleline(&mut text).desired_width(200.0)).changed() {
                    app.config.output_dir = std::path::PathBuf::from(text);
                }
                if ui.button("Open folder").clicked() {
                    app.run_store.open_root_in_file_explorer();
                }
            },
        );

        field_row(
            ui,
            "Scenes folder",
            "Where recorded input macros (Scenes tab) are saved. Relative paths are resolved next to this tool's \
             own executable.",
            |ui| {
                let mut text = app.config.scenes_dir.display().to_string();
                if ui.add(egui::TextEdit::singleline(&mut text).desired_width(200.0)).changed() {
                    app.config.scenes_dir = std::path::PathBuf::from(text);
                }
            },
        );
    });
}

fn frame_timing_card(ui: &mut Ui, app: &mut App) {
    theme::panel_card(ui).show(ui, |ui| {
        ui.label(RichText::new("Frame timing source").strong());
        ui.add_space(6.0);

        field_row(
            ui,
            "PresentMon executable",
            "Optional, recommended: Intel's PresentMon reads the real per-present timeline from Windows (ETW), \
             giving a far finer-grained frame graph than the fallback below. Not bundled here — download \
             PresentMon-<version>-x64.exe from Intel's PresentMon GitHub releases and point this at it. Left unset, \
             the Dashboard falls back to VODKA's own window-title FPS readout (zero setup, a few updates a second).",
            |ui| path_picker(ui, &mut app.config.presentmon_exe, false, "exe", &["exe"]),
        );

        field_row(
            ui,
            "PresentMon command",
            "How PresentMon is launched: {exe}, {pid} and {out} are filled in automatically. PresentMon's flags \
             changed across its major versions — the default here is for the 2.x console build \
             (--process_id/--output_file); for PresentMon 1.x use the older single-dash flags \
             (-process_id/-output_file) instead.",
            |ui| {
                ui.add(egui::TextEdit::singleline(&mut app.config.presentmon_template).desired_width(260.0));
            },
        );
    });
}

fn hitch_card(ui: &mut Ui, app: &mut App) {
    theme::panel_card(ui).show(ui, |ui| {
        ui.label(RichText::new("Stutter detection").strong());
        ui.add_space(6.0);

        field_row(
            ui,
            "Minimum hitch size",
            "A frame is never called a hitch if it's faster than this, however it compares to recent frames — \
             stops ordinary jitter at very high frame rates from being flagged. In milliseconds.",
            |ui| {
                ui.add(egui::DragValue::new(&mut app.config.hitch_floor_ms).suffix(" ms").range(1.0..=200.0).speed(0.5));
            },
        );

        field_row(
            ui,
            "Hitch multiplier",
            "Beyond the floor above, a frame counts as a hitch once it takes this many times the recent rolling \
             median frame time — so a hitch is judged against the scene's own current pace, not a fixed number. \
             2.0x is a reasonable default; raise it to flag only more severe stutters.",
            |ui| {
                ui.add(egui::DragValue::new(&mut app.config.hitch_multiplier).suffix("x").range(1.1..=10.0).speed(0.1));
            },
        );
    });
}

fn defaults_card(ui: &mut Ui, app: &mut App) {
    theme::panel_card(ui).show(ui, |ui| {
        ui.label(RichText::new("Run defaults").strong());
        ui.add_space(6.0);

        field_row(
            ui,
            "Recording start/stop hotkey",
            "Starts or stops a Scenes recording from anywhere, without switching focus back to this window — so you never have to alt-tab out of the game mid-drive (or mid-fight) just to hit Stop. The key press itself is never recorded into the scene. Clear the box to disable it.",
            |ui| {
                let mut text = app.config.recording_hotkey.clone().unwrap_or_default();
                if ui.add(egui::TextEdit::singleline(&mut text).hint_text("e.g. F10").desired_width(100.0)).changed() {
                    app.config.recording_hotkey = (!text.trim().is_empty()).then_some(text);
                }
            },
        );

        field_row(ui, "Benchmark duration", "How long a run lasts by default (editable per run on the Dashboard tab too). In minutes.", |ui| {
            let mut minutes = (app.config.benchmark_duration_s / 60.0) as u32;
            if ui.add(egui::DragValue::new(&mut minutes).suffix(" min").range(1..=60)).changed() {
                app.config.benchmark_duration_s = minutes as f64 * 60.0;
            }
        });

        field_row(
            ui,
            "Pre-roll before input starts",
            "A short pause after you click Start benchmark, before the recorded scene starts replaying input \u{2014} \
             gives you time to let the game finish loading and for this tool to bring its window to the front.",
            |ui| {
                ui.add(egui::DragValue::new(&mut app.config.pre_roll_s).suffix(" s").range(0.0..=30.0));
            },
        );

        field_row(
            ui,
            "Trim long mid-recording pauses",
            "Opt-in, off by default. Collapses any single gap longer than this with no new keyboard/mouse input — useful if you stepped away mid-recording (adjusting a trainer menu, waiting on a load). Real tradeoff: a long straight stretch where you just hold a key down with no new input looks identical to walking away, so this can clip a legitimate quiet moment too. Set it well above your longest intentional pause, or leave at 0 to disable.",
            |ui| {
                let mut seconds = app.config.mid_recording_idle_trim_s;
                if ui.add(egui::DragValue::new(&mut seconds).suffix(" s").range(0.0..=30.0).speed(0.2)).changed() {
                    app.config.mid_recording_idle_trim_s = seconds.max(0.0);
                }
            },
        );

        field_row(
            ui,
            "Loop the scene to fill the duration",
            "If the recorded scene is shorter than the benchmark duration, repeat it from the start until the \
             duration is reached. Turn off to stop the benchmark as soon as the scene finishes once, whatever the \
             duration says.",
            |ui| {
                ui.checkbox(&mut app.config.loop_scene_to_fill_duration, "");
            },
        );

        field_row(
            ui,
            "GPU for VRAM readings",
            "Which graphics adapter's memory use is shown and recorded. Matters only on a multi-GPU machine \u{2014} \
             pick the one VODKA actually renders on.",
            |ui| {
                let adapters = dxgi_vram::list_adapters().unwrap_or_default();
                let current = adapters.iter().find(|a| a.index == app.config.vram_adapter_index).map(|a| a.name.clone()).unwrap_or_else(|| "unknown".into());
                egui::ComboBox::from_id_salt("vram_adapter").selected_text(current).show_ui(ui, |ui| {
                    for adapter in &adapters {
                        let label = format!("{} ({:.0} MB)", adapter.name, adapter.dedicated_vram_mb);
                        ui.selectable_value(&mut app.config.vram_adapter_index, adapter.index, label);
                    }
                });
            },
        );
    });
}

fn apply_and_save(app: &mut App) {
    app.config.save();
    app.input.set_hotkey(app.config.recording_hotkey.as_deref());
    app.input.set_mid_idle_trim_ms((app.config.mid_recording_idle_trim_s.max(0.0) * 1000.0) as u64);
    app.monitor.set_exe_name(app.config.target_exe.clone());
    app.monitor.set_vram_adapter(app.config.vram_adapter_index);
    app.monitor.set_presentmon(app.config.presentmon_exe.clone(), app.config.presentmon_template.clone());
    app.run_store = crate::run_record::RunStore::new(app.config.output_dir_abs());
    app.refresh_history();
    app.refresh_scenes();
    app.settings_path = app.config.resolve_settings_ini_path();
    if let Some(path) = &app.settings_path {
        app.settings_values = crate::settings_ini::load(path).unwrap_or_default();
        app.settings_pending = app.settings_values.clone();
    }
    app.hardware = crate::hardware::probe(app.config.vram_adapter_index);
    app.notify("App settings saved.", MessageKind::Info);
}
