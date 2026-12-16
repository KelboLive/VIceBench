//! Shared layout constants and small building blocks so every tab uses
//! the same card size, spacing, corner radius and type scale. Nothing in
//! the rest of `ui::*` should hand-roll a `Frame` or font size directly —
//! route it through here so the whole app stays visually consistent.

use eframe::egui::{self, Color32, FontId, Margin, RichText, Rounding, Stroke, Ui};

pub const CARD_RADIUS: f32 = 10.0;
pub const CARD_PAD: f32 = 14.0;
pub const SECTION_GAP: f32 = 12.0;
pub const ROW_GAP: f32 = 8.0;
/// Vertical inner margin used by `tile_card` (top + bottom separately,
/// matching `Margin::symmetric`'s second argument) — kept as its own
/// constant, not reused from `CARD_PAD`, since a stat tile is deliberately
/// snugger than a full `panel_card`. `STAT_CARD_MIN_HEIGHT` below is
/// defined in terms of it so the two can never drift apart again.
pub const TILE_PAD_V: f32 = 10.0;
pub const STAT_CARD_MIN_HEIGHT: f32 = 92.0;

pub const COLOR_GOOD: Color32 = Color32::from_rgb(29, 158, 117);
pub const COLOR_WARN: Color32 = Color32::from_rgb(239, 159, 39);
pub const COLOR_BAD: Color32 = Color32::from_rgb(226, 75, 74);
pub const COLOR_ACCENT: Color32 = Color32::from_rgb(55, 138, 221);
pub const COLOR_MUTED_TEXT: Color32 = Color32::from_gray(140);

/// A card tinted for the app's own visible frame (slightly raised from
/// the window background), used for every ordinary content card.
pub fn panel_card(ui: &Ui) -> egui::Frame {
    let visuals = ui.visuals();
    egui::Frame::none()
        .rounding(Rounding::same(CARD_RADIUS))
        .inner_margin(Margin::same(CARD_PAD))
        .fill(visuals.extreme_bg_color.gamma_multiply(if visuals.dark_mode { 1.6 } else { 1.0 }))
        .stroke(Stroke::new(1.0, visuals.widgets.noninteractive.bg_stroke.color))
}

/// A quieter, flatter tile for small stat tiles inside a card (so a grid
/// of numbers doesn't nest border-on-border).
pub fn tile_card(ui: &Ui) -> egui::Frame {
    let visuals = ui.visuals();
    egui::Frame::none()
        .rounding(Rounding::same(CARD_RADIUS))
        .inner_margin(Margin::symmetric(12.0, TILE_PAD_V))
        .fill(visuals.faint_bg_color)
}

pub fn section_title(ui: &mut Ui, text: &str) -> egui::Response {
    ui.label(RichText::new(text).font(FontId::proportional(13.0)).color(COLOR_MUTED_TEXT))
}

pub fn big_number(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(FontId::proportional(22.0)).strong());
}

/// A small rounded status/info pill, used for "needs restart", "launch
/// option", source-mode and similar short tags — always the same shape
/// wherever it appears.
pub fn pill(ui: &mut Ui, text: &str, color: Color32) -> egui::Response {
    egui::Frame::none()
        .rounding(Rounding::same(999.0))
        .inner_margin(Margin::symmetric(8.0, 2.0))
        .fill(color.gamma_multiply(0.18))
        .show(ui, |ui| {
            ui.label(RichText::new(text).font(FontId::proportional(11.0)).color(color));
        })
        .response
}

/// Fixed-width, wrapping label for body/description text, so long
/// descriptions (settings' `about` text, scene notes) never overflow a
/// card's edge and never force a card wider than its neighbors.
pub fn wrapped(ui: &mut Ui, text: &str, color: Color32, max_width: f32) {
    ui.scope(|ui| {
        ui.set_max_width(max_width);
        ui.label(RichText::new(text).size(12.5).color(color));
    });
}

/// A single-line value that shrinks its font slightly rather than
/// overflowing when the surrounding card is narrower than usual (small
/// windows, 2-up layouts on a laptop panel).
pub fn clamped_value(ui: &mut Ui, text: &str, available_width: f32) {
    let size = if available_width < 90.0 { 16.0 } else { 20.0 };
    ui.label(RichText::new(text).font(FontId::proportional(size)).strong());
}

/// A short colored notice banner (warning, info, confirmation) — the one
/// visual recipe used for every "something needs your attention" strip
/// across the app (readiness/checkpoint prompts, the recorder's listener
/// error, template setup notes), so they all share the same padding and
/// corner radius instead of each call site hand-rolling its own `Frame`.
pub fn notice(ui: &mut Ui, color: Color32, tint: f32, add_contents: impl FnOnce(&mut Ui)) -> egui::InnerResponse<()> {
    egui::Frame::none()
        .fill(color.gamma_multiply(tint))
        .rounding(Rounding::same(CARD_RADIUS))
        .inner_margin(Margin::symmetric(12.0, 8.0))
        .show(ui, add_contents)
}
