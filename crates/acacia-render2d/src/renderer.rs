//! `SpriteRenderer` component, `PivotMode` enum, and `SpriteRendererFlags`
//! newtype.
//!
//! Compose with `Transform2D` / `WorldTransform2D` for placement and
//! with an optional effective-sprite override (see
//! [`crate::effective_sprite`]) such as `acacia-animation2d`'s `SpriteAnimator`
//! for frame-based playback.

use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::ToGlam;
use acacia_core::{Color, Vector2};
use acacia_ecs::Component;
use acacia_loader::Handle;
use acacia_render::material::MaterialInstance;

use crate::sprite_asset::Sprite;
use crate::sprite_mask::SpriteMaskInteraction;

/// Bit constants for [`SpriteRendererFlags`].
pub const FLAG_VISIBLE: u8 = 0b0000_0001;
pub const FLAG_FLIP_X: u8 = 0b0000_0010;
pub const FLAG_FLIP_Y: u8 = 0b0000_0100;
pub const FLAG_USE_ASSET_PIVOT: u8 = 0b0000_1000;
// Bits 0b0001_0000 .. 0b1000_0000 reserved.

/// One-byte bitfield for the renderer's boolean flags.
///
/// Wrapper around `u8` so users cannot accidentally `|=` the wrong bit.
/// Access is through the [`SpriteRenderer`] builder / accessor methods, or
/// through the `set_*` / `get_*` methods below for advanced cases.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(transparent)]
pub struct SpriteRendererFlags(pub u8);

impl SpriteRendererFlags {
    /// Default flags: visible, no flip, use the asset's pivot.
    pub const DEFAULT: Self = Self(FLAG_VISIBLE | FLAG_USE_ASSET_PIVOT);

    #[inline]
    pub fn get(self, bit: u8) -> bool {
        (self.0 & bit) != 0
    }

    #[inline]
    pub fn set(&mut self, bit: u8, value: bool) {
        if value {
            self.0 |= bit;
        } else {
            self.0 &= !bit;
        }
    }
}

/// How a [`SpriteRenderer`] maps its sprite texture across world space.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum SpriteDrawMode {
    /// Draw the sprite at its natural size (`rect.size() / pixels_per_unit`),
    /// using the sprite's polygon mesh when one is present.
    #[default]
    Simple = 0,
    /// 9-slice the sprite across [`SpriteRenderer::size`] keeping border insets
    /// at fixed world thickness and stretching the interior.
    Sliced = 1,
    /// Tile the sprite across [`SpriteRenderer::size`], keeping non-zero 9-slice
    /// borders fixed and repeating edges and interior tiles with cropped UVs.
    Tiled = 2,
}

impl SpriteDrawMode {
    /// Stable serialized name of this draw mode.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Simple => "Simple",
            Self::Sliced => "Sliced",
            Self::Tiled => "Tiled",
        }
    }

    /// Parse a draw mode from its canonical name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "Simple" => Some(Self::Simple),
            "Sliced" => Some(Self::Sliced),
            "Tiled" => Some(Self::Tiled),
            _ => None,
        }
    }
}

/// Per-renderer sampler filter override for a [`SpriteRenderer`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum SpriteFilterMode {
    /// Inherit the sampler filter mode baked into the sprite's [`TextureAtlas`].
    #[default]
    Atlas = 0,
    /// Force point (nearest-neighbour) sampling regardless of atlas setting.
    Nearest = 1,
    /// Force bilinear sampling regardless of atlas setting.
    Linear = 2,
}

impl SpriteFilterMode {
    /// Stable serialized name of this filter mode.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Atlas => "Atlas",
            Self::Nearest => "Nearest",
            Self::Linear => "Linear",
        }
    }

    /// Parse a filter mode from its canonical name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "Atlas" => Some(Self::Atlas),
            "Nearest" => Some(Self::Nearest),
            "Linear" => Some(Self::Linear),
            _ => None,
        }
    }
}

/// Validation failure when configuring a [`SpriteRenderer`].
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum SpriteRendererError {
    /// `size` contains a non-finite or negative component.
    #[error("sprite size components must be finite and non-negative")]
    InvalidSize,
}

/// How the renderer picks the sprite pivot for rendering.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum PivotMode {
    /// Use the pivot baked into the `Sprite` asset (default).
    #[default]
    Asset,
    /// Override the asset's pivot with a runtime value. `Vector2` is normalized
    /// to `[0, 1]` over the sprite's rect, where `(0.5, 0.5)` is centered.
    Override(Vector2),
}

/// Per-entity sprite renderer.
///
/// Compose with `WorldTransform2D` for placement. Optionally compose with a
/// component that registers an effective-sprite override — `SpriteAnimator` in
/// `acacia-animation2d` — whose resolved sprite replaces `self.sprite` at
/// collect time without mutating this component.
///
/// **Pivot storage**: when `flags.use_asset_pivot()` is true, the `pivot`
/// field is ignored and the renderer uses `sprite.get().unwrap().pivot`.
/// When false, `pivot` is used as a normalized override over the sprite's
/// rect. Use [`SpriteRenderer::with_pivot_mode`] to set this safely.
///
/// **Tint colour space**: `color` is interpreted as sRGB. The shader decodes
/// sRGB → linear, multiplies, blends; the project's swapchain is sRGB so the
/// final output is gamma-correct.
///
/// **Fill**: `fill` is an sRGB colour whose alpha is the fill amount. The
/// shader mixes the tinted texel colour toward `fill`'s RGB by that amount
/// and keeps the texel's alpha mask, so a full fill paints the sprite's
/// silhouette a solid colour. Tint RGB does not multiply the fill; tint
/// alpha still fades it.
///
/// **Flip semantics**: texture-flip (UV swap). The sprite's world anchor
/// does not move when flipped, so child entities and physics colliders stay
/// put.
#[derive(Debug, Clone, Component)]
#[component(enableable)]
pub struct SpriteRenderer {
    pub(crate) sprite: Handle<Sprite>,
    /// Normalized pivot override in `[0, 1]` over the rect, used only when
    /// `flags.get(FLAG_USE_ASSET_PIVOT)` is false.
    pub(crate) pivot: Vector2,
    /// sRGB tint multiplier. [`Color::WHITE`] = no tint.
    pub(crate) color: Color,
    /// sRGB fill colour; alpha is the fill amount. [`Color::CLEAR`] = no fill.
    pub(crate) fill: Color,
    pub(crate) sort_layer: SortLayer,
    pub(crate) sort_order: SortOrder,
    pub(crate) flags: SpriteRendererFlags,
    pub(crate) draw_mode: SpriteDrawMode,
    /// Target world-unit dimensions used by [`SpriteDrawMode::Sliced`] and
    /// [`SpriteDrawMode::Tiled`]. Stored and round-tripped in `Simple` mode.
    pub(crate) size: Vector2,
    pub(crate) filter_mode: SpriteFilterMode,
    pub(crate) mask_interaction: SpriteMaskInteraction,
    pub(crate) material: Option<Handle<MaterialInstance>>,
}

impl SpriteRenderer {
    /// New renderer with the given sprite. Defaults to visible, white tint,
    /// no fill, asset-baked pivot, sort layer 0 / sort order 0, `Simple` draw
    /// mode, unit target size `(1, 1)`, `Atlas` filter mode, `None` mask
    /// interaction, and no custom material override.
    pub fn new(sprite: Handle<Sprite>) -> Self {
        Self {
            sprite,
            pivot: Vector2::splat(0.5),
            color: Color::WHITE,
            fill: Color::CLEAR,
            sort_layer: SortLayer::new(0),
            sort_order: SortOrder::new(0),
            flags: SpriteRendererFlags::DEFAULT,
            draw_mode: SpriteDrawMode::Simple,
            size: Vector2::ONE,
            filter_mode: SpriteFilterMode::Atlas,
            mask_interaction: SpriteMaskInteraction::None,
            material: None,
        }
    }

    pub fn sprite(&self) -> &Handle<Sprite> {
        &self.sprite
    }

    pub fn set_sprite(&mut self, sprite: Handle<Sprite>) {
        self.sprite = sprite;
    }

    pub const fn color(&self) -> Color {
        self.color
    }

    pub fn set_color(&mut self, color: Color) {
        self.color = color;
    }

    pub fn with_color(mut self, c: Color) -> Self {
        self.color = c;
        self
    }

    pub const fn fill(&self) -> Color {
        self.fill
    }

    pub fn set_fill(&mut self, fill: Color) {
        self.fill = fill;
    }

    pub fn with_fill(mut self, fill: Color) -> Self {
        self.fill = fill;
        self
    }

    pub fn with_flip(mut self, x: bool, y: bool) -> Self {
        self.flags.set(FLAG_FLIP_X, x);
        self.flags.set(FLAG_FLIP_Y, y);
        self
    }

    pub fn set_flip_x(&mut self, x: bool) {
        self.flags.set(FLAG_FLIP_X, x);
    }

    pub fn set_flip_y(&mut self, y: bool) {
        self.flags.set(FLAG_FLIP_Y, y);
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.flags.set(FLAG_VISIBLE, visible);
    }

    pub fn with_visible(mut self, visible: bool) -> Self {
        self.flags.set(FLAG_VISIBLE, visible);
        self
    }

    pub const fn sort_layer(&self) -> SortLayer {
        self.sort_layer
    }

    pub fn set_sort_layer(&mut self, sort_layer: SortLayer) {
        self.sort_layer = sort_layer;
    }

    pub fn with_sort_layer(mut self, sort_layer: SortLayer) -> Self {
        self.sort_layer = sort_layer;
        self
    }

    pub const fn sort_order(&self) -> SortOrder {
        self.sort_order
    }

    pub fn set_sort_order(&mut self, sort_order: SortOrder) {
        self.sort_order = sort_order;
    }

    pub fn with_sort_order(mut self, sort_order: SortOrder) -> Self {
        self.sort_order = sort_order;
        self
    }

    pub fn set_pivot_mode(&mut self, mode: PivotMode) {
        match mode {
            PivotMode::Asset => {
                self.flags.set(FLAG_USE_ASSET_PIVOT, true);
            }
            PivotMode::Override(p) => {
                self.flags.set(FLAG_USE_ASSET_PIVOT, false);
                self.pivot = p;
            }
        }
    }

    pub fn with_pivot_mode(mut self, mode: PivotMode) -> Self {
        self.set_pivot_mode(mode);
        self
    }

    pub fn pivot_mode(&self) -> PivotMode {
        if self.flags.get(FLAG_USE_ASSET_PIVOT) {
            PivotMode::Asset
        } else {
            PivotMode::Override(self.pivot)
        }
    }

    pub fn is_visible(&self) -> bool {
        self.flags.get(FLAG_VISIBLE)
    }

    pub fn flip_x(&self) -> bool {
        self.flags.get(FLAG_FLIP_X)
    }

    pub fn flip_y(&self) -> bool {
        self.flags.get(FLAG_FLIP_Y)
    }

    #[inline]
    pub const fn draw_mode(&self) -> SpriteDrawMode {
        self.draw_mode
    }

    pub fn set_draw_mode(&mut self, mode: SpriteDrawMode) {
        crate::engine::apply_set_draw_mode(self, mode);
    }

    pub fn with_draw_mode(mut self, mode: SpriteDrawMode) -> Self {
        self.set_draw_mode(mode);
        self
    }

    #[inline]
    pub const fn size(&self) -> Vector2 {
        self.size
    }

    pub fn set_size(&mut self, size: Vector2) -> Result<(), SpriteRendererError> {
        let valid = crate::engine::check_set_size(self, size.to_glam())?;
        crate::engine::apply_set_size(self, valid);
        Ok(())
    }

    pub fn with_size(mut self, size: Vector2) -> Result<Self, SpriteRendererError> {
        self.set_size(size)?;
        Ok(self)
    }

    #[inline]
    pub const fn filter_mode(&self) -> SpriteFilterMode {
        self.filter_mode
    }

    pub fn set_filter_mode(&mut self, mode: SpriteFilterMode) {
        crate::engine::apply_set_filter_mode(self, mode);
    }

    pub fn with_filter_mode(mut self, mode: SpriteFilterMode) -> Self {
        self.set_filter_mode(mode);
        self
    }

    #[inline]
    pub const fn mask_interaction(&self) -> SpriteMaskInteraction {
        self.mask_interaction
    }

    pub fn set_mask_interaction(&mut self, interaction: SpriteMaskInteraction) {
        crate::engine::apply_set_mask_interaction(self, interaction);
    }

    #[inline]
    pub const fn with_mask_interaction(mut self, interaction: SpriteMaskInteraction) -> Self {
        self.mask_interaction = interaction;
        self
    }

    pub fn material(&self) -> Option<&Handle<MaterialInstance>> {
        self.material.as_ref()
    }

    pub fn set_material(&mut self, material: Option<Handle<MaterialInstance>>) {
        crate::engine::apply_set_material(self, material);
    }

    pub fn with_material(mut self, material: Option<Handle<MaterialInstance>>) -> Self {
        self.set_material(material);
        self
    }
}

#[cfg(test)]
#[path = "tests/renderer/mod.rs"]
mod tests;
