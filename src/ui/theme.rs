//! Shared layout constants, the neon color palette, fonts and small
//! building blocks so every tab uses the same card size, spacing, corner
//! radius, type scale and color language. Nothing in the rest of `ui::*`
//! should hand-roll a `Frame`, a `Color32` or a font size directly —
//! route it through here so the whole app stays visually consistent.
//!
//! Palette: a near-black violet background with cut-corner-styled cards,
//! one teal accent used for every live value and trend line, and a
//! magenta accent reserved for the one or two things that should stand
//! out from that (the primary action button, a flagged hitch). Deliberately
//! *not* a different hue per stat card — that read as arbitrary rather
//! than meaningful, so every metric shares the same accent now.

use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Margin, RichText, Rounding, Stroke, Ui};

pub const CARD_RADIUS: f32 = 6.0;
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

// --- Palette -----------------------------------------------------------
//
// Backgrounds
pub const COLOR_BG: Color32 = Color32::from_rgb(0x0A, 0x07, 0x12);
pub const COLOR_CARD_BG: Color32 = Color32::from_rgb(0x14, 0x0D, 0x1C);
pub const COLOR_CARD_BORDER: Color32 = Color32::from_rgb(0x2A, 0x1F, 0x38);
pub const COLOR_TILE_BG: Color32 = Color32::from_rgb(0x18, 0x10, 0x22);

// Text
pub const COLOR_TEXT: Color32 = Color32::from_rgb(0xF4, 0xEE, 0xFF);
pub const COLOR_MUTED_TEXT: Color32 = Color32::from_rgb(0x8A, 0x82, 0x96);

// The one accent used for every live metric, sparkline and trend line —
// deliberately singular, see the module doc above.
pub const COLOR_ACCENT: Color32 = Color32::from_rgb(0x4F, 0xE8, 0xD3);
// Reserved for the few things that should read as distinct from an
// ordinary value: the primary call-to-action, a flagged hitch.
pub const COLOR_ACCENT_2: Color32 = Color32::from_rgb(0xE3, 0x5F, 0xC0);

// Status semantics (readiness pills, toasts, errors) stay meaningfully
// colored — this is a different use of color than the stat cards above,
// so it's kept distinct rather than folded into the accent.
pub const COLOR_GOOD: Color32 = Color32::from_rgb(0x39, 0xD9, 0x88);
pub const COLOR_WARN: Color32 = Color32::from_rgb(0xFF, 0xB0, 0x20);
pub const COLOR_BAD: Color32 = Color32::from_rgb(0xFF, 0x4D, 0x6D);

const FONT_DISPLAY: &str = "rajdhani";
const FONT_DISPLAY_BOLD: &str = "rajdhani-bold";

/// Loads the two vendored display/mono fonts (see `assets/fonts/`, each
/// with its own `OFL.txt`) and wires them into egui's family map. Call
/// once, from `App::new`, before anything paints. Body text keeps egui's
/// built-in proportional font — only the numbers that should feel like a
/// telemetry readout, and anything monospaced, get swapped out.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(FONT_DISPLAY.to_owned(), FontData::from_static(include_bytes!("../../assets/fonts/Rajdhani-SemiBold.ttf")));
    fonts.font_data.insert(FONT_DISPLAY_BOLD.to_owned(), FontData::from_static(include_bytes!("../../assets/fonts/Rajdhani-Bold.ttf")));
    fonts.font_data.insert("jetbrains-mono".to_owned(), FontData::from_static(include_bytes!("../../assets/fonts/JetBrainsMono-Variable.ttf")));

    fonts.families.insert(FontFamily::Name(FONT_DISPLAY.into()), vec![FONT_DISPLAY.to_owned()]);
    fonts.families.insert(FontFamily::Name(FONT_DISPLAY_BOLD.into()), vec![FONT_DISPLAY_BOLD.to_owned()]);
    // Replace the default monospace with JetBrains Mono everywhere
    // `FontFamily::Monospace` is already used (build tags, driver strings).
    fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "jetbrains-mono".to_owned());

    ctx.set_fonts(fonts);
}

/// Applies the neon palette to egui's global `Visuals` — window/panel
/// background, selection color, widget strokes. Call once, from
/// `App::new`, right after `install_fonts`. The app is neon-dark only;
/// it doesn't offer a light theme.
pub fn install_visuals(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(COLOR_TEXT);
    visuals.panel_fill = COLOR_BG;
    visuals.window_fill = COLOR_BG;
    visuals.extreme_bg_color = COLOR_CARD_BG;
    visuals.faint_bg_color = COLOR_TILE_BG;
    visuals.selection.bg_fill = COLOR_ACCENT.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0_f32, COLOR_ACCENT);
    visuals.hyperlink_color = COLOR_ACCENT;

    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.bg_stroke = Stroke::new(1.0_f32, COLOR_CARD_BORDER);
        widget.rounding = Rounding::same(CARD_RADIUS);
    }
    visuals.widgets.inactive.bg_fill = COLOR_TILE_BG;
    visuals.widgets.hovered.bg_fill = COLOR_TILE_BG.gamma_multiply(1.4);
    visuals.widgets.active.bg_fill = COLOR_TILE_BG.gamma_multiply(1.4);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, COLOR_TEXT);

    ctx.set_visuals(visuals);
}

/// A card tinted for the app's own visible frame (slightly raised from
/// the window background), used for every ordinary content card.
pub fn panel_card(_ui: &Ui) -> egui::Frame {
    egui::Frame::none()
        .rounding(Rounding::same(CARD_RADIUS))
        .inner_margin(Margin::same(CARD_PAD))
        .fill(COLOR_CARD_BG)
        .stroke(Stroke::new(1.0_f32, COLOR_CARD_BORDER))
}

/// A quieter, flatter tile for small stat tiles inside a card (so a grid
/// of numbers doesn't nest border-on-border) — same card language as
/// `panel_card`, just a touch lighter so four of them in a row still
/// read as distinct tiles.
pub fn tile_card(_ui: &Ui) -> egui::Frame {
    egui::Frame::none()
        .rounding(Rounding::same(CARD_RADIUS))
        .inner_margin(Margin::symmetric(12.0, TILE_PAD_V))
        .fill(COLOR_TILE_BG)
        .stroke(Stroke::new(1.0_f32, COLOR_CARD_BORDER))
}

pub fn section_title(ui: &mut Ui, text: &str) -> egui::Response {
    ui.label(RichText::new(text.to_uppercase()).font(FontId::proportional(11.5)).color(COLOR_MUTED_TEXT))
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
            ui.label(RichText::new(text).font(FontId::new(11.0, FontFamily::Monospace)).color(color));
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
/// windows, 2-up layouts on a laptop panel). Uses the bold display face
/// so a stat reads as a telemetry number rather than ordinary body text.
pub fn clamped_value(ui: &mut Ui, text: &str, available_width: f32) {
    let size = if available_width < 90.0 { 20.0 } else { 26.0 };
    ui.label(RichText::new(text).font(FontId::new(size, FontFamily::Name(FONT_DISPLAY_BOLD.into()))).color(COLOR_ACCENT));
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
