//! The History tab: every past run, a per-run detail graph, and a
//! Compare view across any runs you check — built around the one
//! question a project with many releases actually asks: "did this build
//! help?"

use eframe::egui::{self, RichText, Ui};
use egui_plot::{Bar, BarChart, Line, Plot, PlotPoints};

use crate::{
    app::{App, MessageKind},
    run_record::{RunRecord, Stats},
    ui::theme,
};

pub fn show(ui: &mut Ui, app: &mut App) {
    ui.horizontal(|ui| {
        theme::section_title(ui, &format!("{} runs recorded", app.history.len()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Refresh").clicked() {
                app.refresh_history();
            }
            if ui.button("Import run\u{2026}").clicked() {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    match app.run_store.import(&dir) {
                        Ok(_) => {
                            app.refresh_history();
                            app.notify("Run imported.", MessageKind::Info);
                        }
                        Err(e) => app.notify(format!("Couldn't import that folder: {e:#}"), MessageKind::Error),
                    }
                }
            }
            if ui.button("Import folder of runs\u{2026}").clicked() {
                if let Some(parent) = rfd::FileDialog::new().pick_folder() {
                    match app.run_store.import_many(&parent) {
                        Ok((imported, failures)) => {
                            app.refresh_history();
                            if failures.is_empty() {
                                app.notify(format!("Imported {imported} run(s)."), MessageKind::Info);
                            } else {
                                app.notify(format!("Imported {imported} run(s), {} skipped.", failures.len()), MessageKind::Warn);
                            }
                        }
                        Err(e) => app.notify(format!("Couldn't read that folder: {e:#}"), MessageKind::Error),
                    }
                }
            }
            if ui.button("Export all as CSV\u{2026}").clicked() {
                if let Some(path) = rfd::FileDialog::new().set_file_name("vicebench-runs.csv").add_filter("CSV", &["csv"]).save_file() {
                    match crate::run_record::RunStore::export_all_csv(&app.history, &path) {
                        Ok(()) => app.notify(format!("Every run exported to {}", path.display()), MessageKind::Info),
                        Err(e) => app.notify(format!("Couldn't write that CSV: {e:#}"), MessageKind::Error),
                    }
                }
            }
        });
    });
    ui.label(
        RichText::new(
            "Import a run (or a whole folder of them someone shared) to compare their hardware or build against \
             yours. A fair comparison needs the same scene macro, started from the same place in the game \
             — mismatches are flagged below when two compared runs claim the same scene but don't actually match.",
        )
        .size(11.0)
        .color(theme::COLOR_MUTED_TEXT),
    );
    ui.add_space(8.0);

    if app.history.is_empty() {
        theme::panel_card(ui).show(ui, |ui| {
            ui.label(RichText::new("No runs yet — finish a benchmark on the Dashboard tab and it will show up here.").color(theme::COLOR_MUTED_TEXT));
        });
        return;
    }

    egui::ScrollArea::vertical().max_height(ui.available_height() * 0.55).show(ui, |ui| {
        for record in app.history.clone() {
            run_row(ui, app, &record);
            ui.add_space(6.0);
        }
    });

    ui.add_space(theme::SECTION_GAP);

    if let Some(id) = app.history_detail.clone() {
        detail_panel(ui, app, &id);
        ui.add_space(theme::SECTION_GAP);
    }

    if app.history_selected_ids.len() >= 2 {
        compare_panel(ui, app);
    } else {
        theme::panel_card(ui).show(ui, |ui| {
            ui.label(RichText::new("Check two or more runs above to compare builds side by side.").color(theme::COLOR_MUTED_TEXT));
        });
    }
}

fn run_row(ui: &mut Ui, app: &mut App, record: &RunRecord) {
    theme::panel_card(ui).show(ui, |ui| {
        ui.horizontal(|ui| {
            let mut checked = app.history_selected_ids.contains(&record.id);
            if ui.checkbox(&mut checked, "").changed() {
                if checked {
                    app.history_selected_ids.insert(record.id.clone());
                } else {
                    app.history_selected_ids.remove(&record.id);
                    if app.history_baseline_id.as_deref() == Some(record.id.as_str()) {
                        app.history_baseline_id = None;
                    }
                }
            }

            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&record.scene_name).strong());
                    theme::pill(ui, &record.build.short(), theme::COLOR_ACCENT);
                    if let Some(summary) = &record.launch_summary {
                        theme::pill(ui, summary, theme::COLOR_MUTED_TEXT);
                    }
                    if let Some(driver) = &record.driver_version {
                        theme::pill(ui, driver, theme::COLOR_MUTED_TEXT);
                    }
                    if !record.scene_starting_checkpoint.is_empty() {
                        theme::pill(ui, &format!("starts at: {}", record.scene_starting_checkpoint), theme::COLOR_ACCENT);
                    }
                    for m in &record.scene_requires_mods {
                        theme::pill(ui, &format!("requires {m}"), theme::COLOR_WARN);
                    }
                });
                ui.label(RichText::new(format_timestamp(&record.started_at)).size(11.5).color(theme::COLOR_MUTED_TEXT));
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Delete").clicked() {
                    if app.run_store.delete(&record.id).is_ok() {
                        app.refresh_history();
                        app.history_selected_ids.remove(&record.id);
                    }
                }
                if ui.button("Open folder").clicked() {
                    app.run_store.open_in_file_explorer(&record.id);
                }
                if ui.button("Repeat").on_hover_text("Sets this scene, duration, build tag and driver on the Dashboard, ready to confirm and Start — doesn't start it for you.").clicked() {
                    app.repeat_run(record);
                }
                if ui.button("Export\u{2026}").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        match app.run_store.export(&record.id, &dir) {
                            Ok(path) => app.notify(format!("Exported to {}", path.display()), MessageKind::Info),
                            Err(e) => app.notify(format!("Couldn't export: {e:#}"), MessageKind::Error),
                        }
                    }
                }
                let viewing = app.history_detail.as_deref() == Some(record.id.as_str());
                if ui.selectable_label(viewing, "Graph").clicked() {
                    app.history_detail = if viewing { None } else { Some(record.id.clone()) };
                    // Only ever one run's raw samples/hitches need to be
                    // resident at a time (the detail panel below reloads
                    // whichever one is open from disk on demand) — without
                    // this, browsing through many runs in one session would
                    // keep every one of them in memory for good.
                    app.history_samples_cache.clear();
                    app.history_hitches_cache.clear();
                }
                ui.add_space(8.0);
                stat_chip(ui, "hitches", &record.stats.hitch_count.to_string(), record.stats.hitch_count > 0);
                stat_chip(ui, "1% low", &format!("{:.0}", record.stats.low_1pct_fps), false);
                stat_chip(ui, "avg fps", &format!("{:.0}", record.stats.avg_fps), false);
            });
        });
    });
}

fn stat_chip(ui: &mut Ui, label: &str, value: &str, warn: bool) {
    ui.vertical(|ui| {
        let title = ui.label(RichText::new(label).size(10.0).color(theme::COLOR_MUTED_TEXT));
        if let Some(tip) = stat_label_tooltip(label) {
            title.on_hover_text(tip);
        }
        ui.label(RichText::new(value).size(14.0).strong().color(if warn { theme::COLOR_WARN } else { ui.visuals().text_color() }));
    });
    ui.add_space(10.0);
}

fn detail_panel(ui: &mut Ui, app: &mut App, id: &str) {
    let Some(record) = app.history.iter().find(|r| r.id == id).cloned() else { return };
    if !app.history_samples_cache.contains_key(id) {
        if let Ok(samples) = app.run_store.load_samples(id) {
            app.history_samples_cache.insert(id.to_string(), samples);
        }
        if let Ok(hitches) = app.run_store.load_hitches(id) {
            app.history_hitches_cache.insert(id.to_string(), hitches);
        }
    }

    theme::panel_card(ui).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} — {}", record.scene_name, record.build.short())).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Copy summary").clicked() {
                    ui.output_mut(|o| o.copied_text = run_summary_text(&record));
                }
            });
        });
        ui.add_space(4.0);
        crate::ui::hardware_summary(ui, &record.hardware);
        ui.add_space(6.0);

        if let Some(samples) = app.history_samples_cache.get(id).filter(|s| s.len() > 1).cloned() {
            ui.horizontal(|ui| {
                if ui.selectable_label(!app.history_show_histogram, "Time series").clicked() {
                    app.history_show_histogram = false;
                }
                if ui.selectable_label(app.history_show_histogram, "Distribution").clicked() {
                    app.history_show_histogram = true;
                }
            });
            ui.add_space(4.0);
            if app.history_show_histogram {
                let chart = frame_time_histogram(&samples);
                Plot::new(format!("history_hist_{id}")).height(160.0).allow_scroll(false).allow_zoom(false).allow_drag(false).show(ui, |plot_ui| {
                    plot_ui.bar_chart(chart);
                });
            } else {
                let t0 = samples.first().unwrap().t_ms as f64;
                let points: PlotPoints = samples.iter().map(|s| [(s.t_ms as f64 - t0) / 1000.0, s.frame_ms]).collect();
                Plot::new(format!("history_plot_{id}")).height(160.0).allow_scroll(false).allow_zoom(false).allow_drag(false).show(ui, |plot_ui| {
                    plot_ui.line(Line::new(points).name("frame time").color(theme::COLOR_ACCENT));
                });
            }
        } else {
            ui.label(RichText::new("No per-frame samples saved for this run.").color(theme::COLOR_MUTED_TEXT));
        }

        ui.add_space(8.0);
        stats_grid(ui, &record.stats);

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("Settings at the time of this run:");
        });
        ui.horizontal_wrapped(|ui| {
            if record.settings_snapshot.is_empty() {
                ui.label(RichText::new("everything at default").color(theme::COLOR_MUTED_TEXT).size(12.0));
            }
            for (key, value) in &record.settings_snapshot {
                theme::pill(ui, &format!("{key}={value}"), theme::COLOR_MUTED_TEXT);
            }
        });
    });
}

/// Buckets a run's frame times into a fixed number of bins and renders
/// them as a bar chart — a distribution often says "how janky is this"
/// more plainly than the raw time series: a tight single hump reads as
/// smooth, a long tail or a second hump reads as stutter, independent of
/// exactly when in the run it happened.
fn frame_time_histogram(samples: &[crate::metrics::Snapshot]) -> BarChart {
    const BINS: usize = 28;
    let values: Vec<f64> = samples.iter().map(|s| s.frame_ms).collect();
    let min = values.iter().copied().fold(f64::MAX, f64::min);
    let max = values.iter().copied().fold(f64::MIN, f64::max);
    let span = (max - min).max(0.5);
    let bin_width = span / BINS as f64;

    let mut counts = vec![0u64; BINS];
    for v in &values {
        let idx = (((v - min) / span) * BINS as f64) as usize;
        counts[idx.min(BINS - 1)] += 1;
    }

    let bars: Vec<Bar> = counts
        .iter()
        .enumerate()
        .map(|(i, &count)| {
            let center = min + (i as f64 + 0.5) * bin_width;
            Bar::new(center, count as f64).width(bin_width * 0.9)
        })
        .collect();
    BarChart::new(bars).color(theme::COLOR_ACCENT).name("frame time distribution")
}

fn stat_label_tooltip(label: &str) -> Option<&'static str> {
    match label {
        "1% low" => Some("Average FPS of the slowest 1% of frames — a better stutter indicator than the average."),
        "0.1% low" => Some("Average FPS of the slowest 0.1% of frames — the worst-case tail, heavily weighted toward hitches."),
        "frame p50" => Some("Median frame time: half of all frames were faster than this."),
        "frame p95" => Some("95th percentile frame time: only 5% of frames were slower than this."),
        "frame p99" => Some("99th percentile frame time: only 1% of frames were slower — close to the worst typical frame."),
        "hitches" => Some("Frames flagged as stutters: slower than both a fixed floor and a multiple of the recent rolling-median frame time."),
        _ => None,
    }
}

/// A single run's stats as plain text, for a quick one-off share
/// (Discord/Fluxer, a PR comment) without opening the full Compare view.
fn run_summary_text(record: &RunRecord) -> String {
    let s = &record.stats;
    let mut out = format!(
        "{} — {} ({})\n{:.1} avg fps, {:.1} 1% low, {:.1} 0.1% low\nframe time p50 {:.1} ms, p95 {:.1} ms, p99 {:.1} ms\n{} hitches (worst {:.0} ms)\navg CPU (proc) {:.0}%, avg VRAM {:.0} MB, avg RAM {:.0} MB\n",
        record.scene_name,
        record.build.short(),
        format_timestamp(&record.started_at),
        s.avg_fps,
        s.low_1pct_fps,
        s.low_0_1pct_fps,
        s.frame_ms_p50,
        s.frame_ms_p95,
        s.frame_ms_p99,
        s.hitch_count,
        s.worst_hitch_ms,
        s.avg_cpu_process_percent,
        s.avg_vram_mb,
        s.avg_ram_process_mb,
    );
    if let Some(driver) = &record.driver_version {
        out.push_str(&format!("driver: {driver}\n"));
    }
    if !record.scene_starting_checkpoint.is_empty() {
        out.push_str(&format!("scene starts at: {}\n", record.scene_starting_checkpoint));
    }
    out
}

fn stats_grid(ui: &mut Ui, stats: &Stats) {
    egui::Grid::new("stats_grid").num_columns(4).spacing([18.0, 4.0]).show(ui, |ui| {
        let cell = |ui: &mut Ui, label: &str, value: String| {
            ui.vertical(|ui| {
                let title = ui.label(RichText::new(label).size(10.5).color(theme::COLOR_MUTED_TEXT));
                if let Some(tip) = stat_label_tooltip(label) {
                    title.on_hover_text(tip);
                }
                ui.label(RichText::new(value).strong());
            });
        };
        cell(ui, "avg fps", format!("{:.1}", stats.avg_fps));
        cell(ui, "1% low", format!("{:.1}", stats.low_1pct_fps));
        cell(ui, "0.1% low", format!("{:.1}", stats.low_0_1pct_fps));
        cell(ui, "frame p50", format!("{:.1} ms", stats.frame_ms_p50));
        ui.end_row();
        cell(ui, "frame p95", format!("{:.1} ms", stats.frame_ms_p95));
        cell(ui, "frame p99", format!("{:.1} ms", stats.frame_ms_p99));
        cell(ui, "hitches", format!("{} (worst {:.0} ms)", stats.hitch_count, stats.worst_hitch_ms));
        cell(ui, "avg cpu (proc)", format!("{:.0}%", stats.avg_cpu_process_percent));
        ui.end_row();
        cell(ui, "avg vram", format!("{:.0} MB", stats.avg_vram_mb));
        cell(ui, "peak vram", format!("{:.0} MB", stats.peak_vram_mb));
        cell(ui, "avg ram", format!("{:.0} MB", stats.avg_ram_process_mb));
        cell(ui, "duration", format!("{:.0}s", stats.duration_s));
    });
}

/// Metrics shown in Compare, in display order, with whether a *lower*
/// value is the improvement (frame time, hitches) or a *higher* one is
/// (fps, etc.) — this is what decides whether a delta paints green or
/// red, not just its sign.
fn compare_metrics() -> Vec<(&'static str, fn(&Stats) -> f64, bool)> {
    vec![
        ("Avg FPS", |s| s.avg_fps, true),
        ("1% low FPS", |s| s.low_1pct_fps, true),
        ("0.1% low FPS", |s| s.low_0_1pct_fps, true),
        ("Frame time p50 (ms)", |s| s.frame_ms_p50, false),
        ("Frame time p95 (ms)", |s| s.frame_ms_p95, false),
        ("Frame time p99 (ms)", |s| s.frame_ms_p99, false),
        ("Hitches", |s| s.hitch_count as f64, false),
        ("Avg CPU, process (%)", |s| s.avg_cpu_process_percent as f64, false),
        ("Avg VRAM (MB)", |s| s.avg_vram_mb, false),
        ("Avg RAM, process (MB)", |s| s.avg_ram_process_mb, false),
    ]
}

/// The spread of avg-fps across any *other* runs in the whole history
/// that share this run's build and scene — "how much does a repeat of
/// the same build vary", shown so a one-off faster run isn't mistaken
/// for a real improvement.
fn noise_band(app: &App, record: &RunRecord) -> Option<(f64, f64)> {
    let repeats: Vec<f64> = app
        .history
        .iter()
        .filter(|r| r.scene_name == record.scene_name && r.build.same_build(&record.build))
        .map(|r| r.stats.avg_fps)
        .collect();
    if repeats.len() < 2 {
        return None;
    }
    let min = repeats.iter().copied().fold(f64::MAX, f64::min);
    let max = repeats.iter().copied().fold(f64::MIN, f64::max);
    Some((min, max))
}

/// Checks for the one thing a shared `scene_name` doesn't guarantee: that
/// the compared runs actually replayed the *same* recording. Runs from
/// before `scene_macro_hash` existed have an empty hash and are silently
/// skipped here (nothing to compare them against), not treated as a
/// mismatch of their own.
fn macro_mismatch_warnings(selected: &[RunRecord]) -> Vec<String> {
    let mut by_scene: std::collections::BTreeMap<&str, std::collections::BTreeSet<&str>> = std::collections::BTreeMap::new();
    for r in selected {
        if !r.scene_macro_hash.is_empty() {
            by_scene.entry(r.scene_name.as_str()).or_default().insert(r.scene_macro_hash.as_str());
        }
    }
    by_scene
        .into_iter()
        .filter(|(_, hashes)| hashes.len() > 1)
        .map(|(scene, hashes)| format!("\u{26a0} \"{scene}\": {} of the selected runs claim this scene but replayed different recordings — not a fair comparison.", hashes.len()))
        .collect()
}

/// The handful of settings that change what FPS even means (resolution,
/// upscaler, ray tracing) — flags when the selected runs don't agree, so
/// a settings difference isn't mistaken for a hardware or build
/// difference.
fn settings_parity_warnings(selected: &[RunRecord]) -> Vec<String> {
    const WATCHED: [&str; 3] = ["resolution", "upscaler", "rt"];
    let mut warnings = Vec::new();
    for key in WATCHED {
        let values: std::collections::BTreeSet<&str> =
            selected.iter().filter_map(|r| r.settings_snapshot.get(key)).map(|v| v.as_str()).collect();
        if values.len() > 1 {
            let joined = values.into_iter().collect::<Vec<_>>().join(" vs. ");
            warnings.push(format!("\u{26a0} Selected runs don't agree on \"{key}\": {joined} — their FPS numbers aren't directly comparable."));
        }
    }
    warnings
}

fn compare_panel(ui: &mut Ui, app: &mut App) {
    let mut selected: Vec<RunRecord> = app.history.iter().filter(|r| app.history_selected_ids.contains(&r.id)).cloned().collect();
    selected.sort_by(|a, b| a.started_at.cmp(&b.started_at));

    if app.history_baseline_id.as_deref().is_none_or(|id| !selected.iter().any(|r| r.id == id)) {
        app.history_baseline_id = selected.first().map(|r| r.id.clone());
    }
    let baseline_id = app.history_baseline_id.clone();

    let mut warnings = macro_mismatch_warnings(&selected);
    warnings.extend(settings_parity_warnings(&selected));
    if !warnings.is_empty() {
        theme::notice(ui, theme::COLOR_WARN, 0.14, |ui| {
            for w in &warnings {
                ui.label(RichText::new(w).color(theme::COLOR_WARN).size(12.0));
            }
        });
        ui.add_space(theme::ROW_GAP);
    }

    theme::panel_card(ui).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Compare builds").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Copy as markdown table").clicked() {
                    let text = markdown_table(&selected, baseline_id.as_deref());
                    ui.output_mut(|o| o.copied_text = text);
                    app.notify("Comparison table copied — paste it into release notes or a Discord/Fluxer post.", MessageKind::Info);
                }
            });
        });
        ui.add_space(6.0);

        egui::ScrollArea::horizontal().show(ui, |ui| {
            egui::Grid::new("compare_grid").striped(true).spacing([16.0, 6.0]).show(ui, |ui| {
                ui.label("");
                for record in &selected {
                    ui.vertical(|ui| {
                        let is_baseline = baseline_id.as_deref() == Some(record.id.as_str());
                        if ui.selectable_label(is_baseline, RichText::new("baseline").size(10.0)).clicked() {
                            app.history_baseline_id = Some(record.id.clone());
                        }
                        ui.label(RichText::new(&record.build.short()).strong().size(12.5));
                        ui.label(RichText::new(&record.scene_name).size(11.0).color(theme::COLOR_MUTED_TEXT));
                        if let Some((min, max)) = noise_band(app, record) {
                            ui.label(RichText::new(format!("repeat spread {min:.0}–{max:.0} fps")).size(10.0).color(theme::COLOR_MUTED_TEXT));
                        }
                    });
                }
                ui.end_row();

                let baseline_stats = selected.iter().find(|r| Some(r.id.as_str()) == baseline_id.as_deref()).map(|r| r.stats.clone());
                for (label, get, higher_is_better) in compare_metrics() {
                    ui.label(label);
                    for record in &selected {
                        let value = get(&record.stats);
                        let is_baseline = baseline_id.as_deref() == Some(record.id.as_str());
                        ui.vertical(|ui| {
                            ui.label(RichText::new(format!("{value:.1}")).strong());
                            if !is_baseline && let Some(base) = &baseline_stats {
                                let base_value = get(base);
                                if base_value.abs() > 1e-9 {
                                    let pct = (value - base_value) / base_value * 100.0;
                                    let improved = if higher_is_better { pct > 0.0 } else { pct < 0.0 };
                                    let color = if pct.abs() < 1.0 { theme::COLOR_MUTED_TEXT } else if improved { theme::COLOR_GOOD } else { theme::COLOR_BAD };
                                    ui.label(RichText::new(format!("{pct:+.1}%")).size(11.0).color(color));
                                }
                            }
                        });
                    }
                    ui.end_row();
                }
            });
        });

        shortlog_section(ui, app, &selected);
    });
}

/// "What actually changed" between two compared builds, from the VODKA
/// repo's own git history — shown only when there's exactly something to
/// show: two runs selected, both with a known commit, in a local git
/// checkout. Silently absent otherwise (a release install with no `.git`,
/// or more than two runs selected) rather than an empty, confusing box.
fn shortlog_section(ui: &mut Ui, app: &App, selected: &[RunRecord]) {
    let [older, newer] = match selected {
        [a, b] => [a, b],
        _ => return,
    };
    let Some(root) = app.config.vodka_root.as_deref() else { return };
    let (Some(from), Some(to)) = (&older.build.git_commit, &newer.build.git_commit) else { return };
    if from == to {
        return;
    }
    let Some(commits) = crate::build_identity::shortlog_between(root, from, to) else { return };

    ui.add_space(theme::SECTION_GAP);
    ui.label(RichText::new(format!("What changed: {} → {}", older.build.short(), newer.build.short())).strong());
    ui.label(RichText::new(format!("{} commit(s) in the VODKA repo between these two builds.", commits.len())).size(11.0).color(theme::COLOR_MUTED_TEXT));
    ui.add_space(4.0);
    egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
        for line in &commits {
            ui.label(RichText::new(line).size(12.0).monospace());
        }
    });
}

fn markdown_table(selected: &[RunRecord], baseline_id: Option<&str>) -> String {
    let mut out = String::new();
    out.push_str("| Metric |");
    for r in selected {
        out.push_str(&format!(" {} |", r.build.short()));
    }
    out.push('\n');
    out.push_str("|---|");
    for _ in selected {
        out.push_str("---|");
    }
    out.push('\n');

    let baseline_stats = selected.iter().find(|r| Some(r.id.as_str()) == baseline_id).map(|r| r.stats.clone());
    for (label, get, _higher_is_better) in compare_metrics() {
        out.push_str(&format!("| {label} |"));
        for r in selected {
            let value = get(&r.stats);
            let is_baseline = Some(r.id.as_str()) == baseline_id;
            if is_baseline || baseline_stats.is_none() {
                out.push_str(&format!(" {value:.1} |"));
            } else {
                let base_value = get(baseline_stats.as_ref().unwrap());
                let pct = if base_value.abs() > 1e-9 { (value - base_value) / base_value * 100.0 } else { 0.0 };
                out.push_str(&format!(" {value:.1} ({pct:+.1}%) |"));
            }
        }
        out.push('\n');
    }
    out
}

fn format_timestamp(rfc3339: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(rfc3339).map(|t| t.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_else(|_| rfc3339.to_string())
}
