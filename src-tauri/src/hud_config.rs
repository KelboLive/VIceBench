//! HUD overlay customization: the corner anchor, the stat tiles, and the
//! persisted appearance config the overlay window reads when it opens.

use serde::{Deserialize, Serialize};

// ── HUD overlay customization ────────────────────────────────────────────

/// Which screen corner the HUD overlay is anchored to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HudCorner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

/// A stat tile the HUD overlay can show. Declaration order is the default
/// arrangement; the persisted [`HudConfig::tiles`] carries the person's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HudTileId {
    Fps,
    Frame,
    Cpu,
    Vram,
    Ram,
    Hitches,
}

impl HudTileId {
    /// All tile ids in default order — the arrangement a fresh config gets,
    /// and the order missing tiles are appended in during `sanitize`.
    pub const ALL: [Self; 6] = [
        Self::Fps,
        Self::Frame,
        Self::Cpu,
        Self::Vram,
        Self::Ram,
        Self::Hitches,
    ];
}

/// One tile in the persisted arrangement: which tile, and whether it shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HudTile {
    pub id: HudTileId,
    pub visible: bool,
}

/// Opacity/scale bounds for the HUD overlay. `sanitize` clamps to these; the
/// App-settings NumberRows hardcode the same numbers on the frontend.
pub const HUD_OPACITY_MIN: f64 = 0.2;
pub const HUD_OPACITY_MAX: f64 = 1.0;
pub const HUD_SCALE_MIN: f64 = 0.5;
pub const HUD_SCALE_MAX: f64 = 2.0;

/// Everything configurable about the HUD overlay's appearance. Lives inside
/// [`crate::app_config::AppConfig`]; the overlay window reads it when it opens,
/// and `save_app_config` re-applies it live — geometry directly, tiles/opacity
/// via the `"hud-config"` event the HUD frontend listens for.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HudConfig {
    pub corner: HudCorner,
    /// 0.2–1.0 — the overlay's opacity. CSS-side: the window itself is
    /// transparent, the content fades with this.
    pub opacity: f64,
    /// 0.5–2.0 — the overlay's scale. The window is resized to
    /// `base × scale` and the content is CSS-scaled to match.
    pub scale: f64,
    /// Whether the overlay shows the two graphics pills (upscaler + mode,
    /// frame generation + generator). A plain bool, so `sanitize` needs no
    /// clamping; a config saved before this shipped deserializes to the
    /// default (shown) via the struct-level `#[serde(default)]`.
    pub show_graphics: bool,
    /// Tile arrangement + visibility, in display order.
    pub tiles: Vec<HudTile>,
}

impl Default for HudConfig {
    fn default() -> Self {
        Self {
            corner: HudCorner::default(),
            opacity: 1.0,
            scale: 1.0,
            show_graphics: true,
            tiles: HudTileId::ALL
                .iter()
                .map(|&id| HudTile { id, visible: true })
                .collect(),
        }
    }
}
