//! The Live tab: scene/run controls up top, four stat cards with trend
//! sparklines, the frame-time graph, and a hitch timeline underneath —
//! "modern sparkline cards" layout.

use eframe::egui::{self, RichText, Ui};
use egui_plot::{Line, Plot, PlotPoints, Points};

use crate::{app::App, ui::theme};

const GRAPH_WINDOW_SAMPLES: usize = 600;

pub fn show(ui: &mut Ui, app: &mut App) {
    readiness_strip(ui, app);
    ui.add_space(6.0);

    if app.config.vodka_root.is_none() && app.config.settings_ini_override.is_none() {
        info_banner(ui, "Point ViceBench at your VODKA folder in App settings to auto-detect settings.ini and build info.");
    }

    chips_and_controls(ui, app);
    ui.add_space(6.0);
    crate::ui::hardware_summary(ui, &app.hardware);
    ui.add_space(theme::SECTION_GAP);

    let samples_tail: Vec<_> = app
        .active_run
        .as_ref()
        .map(|r| r.samples.iter().rev().take(GRAPH_WINDOW_SAMPLES).rev().cloned().collect())
        .unwrap_or_default();

    stat_cards(ui, app, &samples_tail);
    ui.add_space(theme::SECTION_GAP);
    frame_graph_card(ui, app, &samples_tail);
    ui.add_space(theme::SECTION_GAP);
    hitch_timeline_card(ui, app);
}

/// A glance-able "is this actually ready to benchmark" row, so a failed
/// Start says what's missing all at once instead of one warning toast
/// per problem, discovered one at a time.
fn readiness_strip(ui: &mut Ui, app: &App) {
    ui.horizontal_wrapped(|ui| {
        status_pill(ui, "Game", app.monitor.is_attached());
        status_pill(ui, "Scene selected", app.selected_scene.is_some());
        status_pill(ui, "settings.ini", app.settings_path.is_some());
        status_pill(ui, "Frame source", app.monitor.frame_source_kind().is_some());
    });
}

fn status_pill(ui: &mut Ui, label: &str, ok: bool) {
    let color = if ok { theme::COLOR_GOOD } else { theme::COLOR_WARN };
    let symbol = if ok { "\u{25cf}" } else { "\u{25cb}" };
    theme::pill(ui, &format!("{symbol} {label}"), color);
}

fn info_banner(ui: &mut Ui, text: &str) {
    theme::notice(ui, theme::COLOR_ACCENT, 0.12, |ui| {
        ui.label(RichText::new(text).color(theme::COLOR_ACCENT).size(12.5));
    });
    ui.add_space(theme::ROW_GAP);
}

fn chips_and_controls(ui: &mut Ui, app: &mut App) {
    theme::panel_card(ui).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            if let Some(scene) = app.selected_scene.and_then(|i| app.scenes.get(i)) {
                theme::pill(ui, &scene.1.name, theme::COLOR_ACCENT);
                if !scene.1.category.is_empty() {
                    theme::pill(ui, &scene.1.category, theme::COLOR_MUTED_TEXT);
                }
            } else {
                theme::pill(ui, "no scene selected", theme::COLOR_WARN);
            }
            for (key, label_prefix) in [("resolution", ""), ("upscaler", ""), ("rt", "rt ")] {
                if let Some(v) = app.settings_values.get(key) {
                    theme::pill(ui, &format!("{label_prefix}{v}"), theme::COLOR_MUTED_TEXT);
                }
            }
            if let Some(run) = &app.active_run {
                ui.add_space(6.0);
                let total = run.target_duration.as_secs();
                let elapsed = run.elapsed().as_secs();
                ui.label(RichText::new(format!("{:02}:{:02} / {:02}:{:02}", elapsed / 60, elapsed % 60, total / 60, total % 60)).size(12.5));
            }
        });

        ui.add_space(8.0);

        ui.horizontal(|ui| {
            ui.label("Scene:");
            let current_label =
                app.selected_scene.and_then(|i| app.scenes.get(i)).map(|(_, m)| m.name.clone()).unwrap_or_else(|| "— choose —".to_string());
            egui::ComboBox::from_id_salt("scene_picker").selected_text(current_label).show_ui(ui, |ui| {
                for (i, (_, m)) in app.scenes.iter().enumerate() {
                    ui.selectable_value(&mut app.selected_scene, Some(i), &m.name);
                }
            });

            ui.add_space(12.0);
            ui.label("Duration:");
            let mut minutes = (app.config.benchmark_duration_s / 60.0) as u32;
            if ui.add(egui::DragValue::new(&mut minutes).suffix(" min").range(1..=60)).changed() {
                app.config.benchmark_duration_s = (minutes as f64) * 60.0;
            }

            ui.add_space(12.0);
            ui.label("Build tag:");
            ui.add(egui::TextEdit::singleline(&mut app.build_label).hint_text("optional, e.g. v0.4.0").desired_width(120.0));

            ui.add_space(8.0);
            ui.label("Driver:");
            ui.add(egui::TextEdit::singleline(&mut app.driver_label).hint_text("optional, e.g. GeForce 581.29").desired_width(140.0));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if app.active_run.is_some() {
                    if ui.add(egui::Button::new(RichText::new("Stop benchmark").color(egui::Color32::WHITE)).fill(theme::COLOR_BAD)).clicked() {
                        app.stop_benchmark(true);
                    }
                } else if !app.checkpoint_confirm_pending && ui.add(egui::Button::new("Start benchmark").fill(theme::COLOR_ACCENT)).clicked() {
                    let checkpoint = app.selected_scene.and_then(|i| app.scenes.get(i)).map(|(_, m)| m.starting_checkpoint.clone()).unwrap_or_default();
                    if checkpoint.trim().is_empty() {
                        app.start_benchmark();
                    } else {
                        app.arm_checkpoint_confirm();
                    }
                }
                ui.add_space(8.0);
                ui.toggle_value(&mut app.hud_enabled, "HUD").on_hover_text("Opens a small always-on-top window with live FPS/frame-time/CPU, so you never have to alt-tab here to check progress.");
            });
        });

        if app.checkpoint_confirm_pending {
            ui.add_space(6.0);
            checkpoint_confirm_row(ui, app);
        }

        if !app.checkpoint_confirm_pending {
            ui.add_space(6.0);
            suite_row(ui, app);
        }

        if let Some(run) = &app.active_run {
            ui.add_space(6.0);
            ui.add(egui::ProgressBar::new(run.progress()).show_percentage());
        }
    });
}

/// Shown instead of starting immediately when the selected scene
/// declares a starting checkpoint — turns that metadata into an actual
/// gate against the single most common cause of a wasted run (starting
/// from the wrong place) rather than just a pill nobody reads.
fn checkpoint_confirm_row(ui: &mut Ui, app: &mut App) {
    theme::notice(ui, theme::COLOR_WARN, 0.14, |ui| {
        let checkpoint = app.selected_scene.and_then(|i| app.scenes.get(i)).map(|(_, m)| m.starting_checkpoint.clone()).unwrap_or_default();
        let scene_name = app.selected_scene.and_then(|i| app.scenes.get(i)).map(|(_, m)| m.name.clone()).unwrap_or_default();
        let prefix = if app.suite_active {
            let position = crate::scene_templates::SCENE_TEMPLATES.len() - app.suite_queue.len();
            format!("Reference suite, scene {position} of {} ({scene_name}): ", crate::scene_templates::SCENE_TEMPLATES.len())
        } else {
            String::new()
        };
        match &app.scene_state_auto_apply_result {
            Some(Ok(())) => {
                ui.label(RichText::new("Starting state applied automatically (position, weather, wanted level) — just double-check it landed right.").color(theme::COLOR_GOOD).size(12.0));
            }
            Some(Err(reason)) => {
                ui.label(RichText::new(format!("Couldn't auto-apply the starting state ({reason}) — set it up manually.")).color(theme::COLOR_WARN).size(12.0));
            }
            None => {}
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{prefix}This scene expects you to start at: {checkpoint} — in position?")).color(theme::COLOR_WARN));
            if ui.add(egui::Button::new("Yes, start").fill(theme::COLOR_ACCENT)).clicked() {
                app.checkpoint_confirm_pending = false;
                app.start_benchmark();
                app.fail_suite_if_start_failed();
            }
            let cancel_label = if app.suite_active { "Cancel suite" } else { "Cancel" };
            if ui.button(cancel_label).clicked() {
                if app.suite_active {
                    app.cancel_suite();
                } else {
                    app.checkpoint_confirm_pending = false;
                }
            }
        });
    });
}

/// One click to run all three `docs/scene-pack.md` reference scenes back
/// to back as one tracked suite, instead of manually re-selecting and
/// re-starting three times.
fn suite_row(ui: &mut Ui, app: &mut App) {
    if app.suite_active {
        ui.horizontal(|ui| {
            let position = crate::scene_templates::SCENE_TEMPLATES.len() - app.suite_queue.len();
            let current = app.selected_scene.and_then(|i| app.scenes.get(i)).map(|(_, m)| m.name.clone()).unwrap_or_default();
            ui.label(RichText::new(format!("Reference suite: scene {position} of {} — running {current}", crate::scene_templates::SCENE_TEMPLATES.len())).strong());
            if ui.add(egui::Button::new("Cancel suite").fill(theme::COLOR_BAD)).clicked() {
                app.cancel_suite();
            }
        });
    } else if app.active_run.is_none() {
        ui.horizontal(|ui| {
            if ui.button(format!("Run full reference suite ({} scenes)", crate::scene_templates::SCENE_TEMPLATES.len())).clicked() {
                app.queue_reference_suite();
            }
            ui.label(RichText::new("Runs the three reference scenes (Fast Highway Driving → Mayhem → Crowded City Walkthrough) back to back; needs all three recorded under exactly those names.").size(11.0).color(theme::COLOR_MUTED_TEXT));
        });
    }
}

fn stat_cards(ui: &mut Ui, app: &App, tail: &[crate::metrics::Snapshot]) {
    let fps_vals: Vec<f64> = tail.iter().map(|s| s.fps).collect();
    let cpu_vals: Vec<f64> = tail.iter().map(|s| s.cpu_process_percent as f64).collect();
    let vram_vals: Vec<f64> = tail.iter().map(|s| s.vram_used_mb).collect();

    let mut sorted_fps = fps_vals.clone();
    sorted_fps.sort_by(f64::total_cmp);
    let low_1pct = if sorted_fps.is_empty() {
        0.0
    } else {
        let n = ((sorted_fps.len() as f64 * 0.01).ceil() as usize).max(1);
        sorted_fps[..n].iter().sum::<f64>() / n as f64
    };

    // All four cards share one accent now (see theme.rs's module doc) —
    // a different color per metric read as arbitrary rather than
    // meaningful, since none of these differences (FPS vs. VRAM, say)
    // map to "good" or "bad".
    let last = tail.last();
    let cols = [
        ("FPS", last.map(|s| format!("{:.1}", s.fps)).unwrap_or_else(|| "—".into()), fps_vals.clone()),
        ("1% low (session)", format!("{low_1pct:.1}"), fps_vals),
        (
            "CPU (proc / sys)",
            last.map(|s| format!("{:.0}% / {:.0}%", s.cpu_process_percent, s.cpu_system_percent)).unwrap_or_else(|| "—".into()),
            cpu_vals,
        ),
        (
            "VRAM / RAM",
            last.map(|s| format!("{:.1} / {:.1} GB", s.vram_used_mb / 1024.0, s.ram_system_used_mb / 1024.0)).unwrap_or_else(|| "—".into()),
            vram_vals,
        ),
    ];

    ui.columns(4, |columns| {
        for (col, (label, value, series)) in columns.iter_mut().zip(cols) {
            theme::tile_card(col).show(col, |ui| {
                ui.set_min_height(theme::STAT_CARD_MIN_HEIGHT - 2.0 * theme::TILE_PAD_V);
                let title = theme::section_title(ui, label);
                if let Some(tip) = stat_card_tooltip(label) {
                    title.on_hover_text(tip);
                }
                theme::clamped_value(ui, &value, ui.available_width());
                ui.add_space(4.0);
                crate::ui::sparkline(ui, &series, theme::COLOR_ACCENT, 22.0);
            });
        }
    });

    let _ = app; // reserved for future per-card thresholds (e.g. VRAM budget line)
}

fn stat_card_tooltip(label: &str) -> Option<&'static str> {
    match label {
        "1% low (session)" => Some(
            "The average frame rate of the slowest 1% of frames since the benchmark started — a better stutter indicator than average FPS, since a high average can hide frequent dips.",
        ),
        "CPU (proc / sys)" => Some("Left: just VODKA's own process. Right: the whole system, all processes."),
        "VRAM / RAM" => Some(
            "VRAM is system-wide for the local memory segment (not strictly per-process) — treat it as an upper bound if anything else is using the GPU. RAM (right) is total system memory used.",
        ),
        _ => None,
    }
}

fn frame_graph_card(ui: &mut Ui, app: &App, tail: &[crate::metrics::Snapshot]) {
    theme::panel_card(ui).show(ui, |ui| {
        ui.horizontal(|ui| {
            theme::section_title(ui, "Frame time, ms");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let source = app
                    .monitor
                    .frame_source_kind()
                    .map(|k| match k {
                        crate::metrics::FrameSourceKind::PresentMon => "source: PresentMon (per-present)",
                        crate::metrics::FrameSourceKind::WindowCaption => "source: window caption (coarse)",
                    })
                    .unwrap_or("source: not attached");
                ui.label(RichText::new(source).size(11.0).color(theme::COLOR_MUTED_TEXT));
            });
        });
        ui.add_space(4.0);

        if tail.len() < 2 {
            ui.add_space(24.0);
            ui.centered_and_justified(|ui| ui.label(RichText::new("No frame data yet — start a benchmark to see the live graph.").color(theme::COLOR_MUTED_TEXT)));
            ui.add_space(24.0);
            return;
        }

        let t0 = tail.first().unwrap().t_ms as f64;
        let line_points: PlotPoints = tail.iter().map(|s| [(s.t_ms as f64 - t0) / 1000.0, s.frame_ms]).collect();
        let hitch_floor = app.config.hitch_floor_ms;
        let hitch_points: Vec<[f64; 2]> = tail
            .iter()
            .filter(|s| s.frame_ms > hitch_floor * app.config.hitch_multiplier)
            .map(|s| [(s.t_ms as f64 - t0) / 1000.0, s.frame_ms])
            .collect();

        Plot::new("frame_time_plot")
            .height(180.0)
            .show_axes([true, true])
            .show_grid(true)
            .allow_scroll(false)
            .allow_zoom(false)
            .allow_drag(false)
            .show(ui, |plot_ui| {
                plot_ui.line(Line::new(line_points).name("frame time").color(theme::COLOR_ACCENT).width(1.8_f32));
                if !hitch_points.is_empty() {
                    plot_ui.points(Points::new(PlotPoints::from(hitch_points)).name("hitches").color(theme::COLOR_ACCENT_2).radius(3.5_f32));
                }
            });
    });
}

fn hitch_timeline_card(ui: &mut Ui, app: &App) {
    theme::panel_card(ui).show(ui, |ui| {
        let (count, worst, samples) = match &app.active_run {
            Some(run) => (run.hitches.len(), run.hitches.iter().map(|h| h.frame_ms).fold(0.0, f64::max), &run.samples),
            None => (0, 0.0, &EMPTY),
        };
        ui.horizontal(|ui| {
            let color = if count == 0 { theme::COLOR_GOOD } else { theme::COLOR_WARN };
            ui.label(RichText::new(format!("{count} hitch{}", if count == 1 { "" } else { "es" })).color(color).strong());
            if count > 0 {
                ui.label(RichText::new(format!("worst {worst:.0} ms")).size(12.0).color(theme::COLOR_MUTED_TEXT));
            }
        });
        ui.add_space(6.0);

        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 18.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, egui::Rounding::same(theme::CARD_RADIUS), ui.visuals().faint_bg_color);
        if let (Some(run), true) = (&app.active_run, !samples.is_empty()) {
            let t0 = run.samples.first().map(|s| s.t_ms).unwrap_or(0) as f64;
            let span = (run.target_duration.as_millis() as f64).max(1.0);
            for h in &run.hitches {
                let frac = ((h.t_ms as f64 - t0) / span).clamp(0.0, 1.0) as f32;
                let x = rect.left() + frac * rect.width();
                let color = if h.frame_ms > app.config.hitch_floor_ms * 3.0 { theme::COLOR_BAD } else { theme::COLOR_WARN };
                ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(x - 1.5, rect.top()), egui::pos2(x + 1.5, rect.bottom())), egui::Rounding::same(2.0), color);
            }
        }
    });
}

const EMPTY: Vec<crate::metrics::Snapshot> = Vec::new();
