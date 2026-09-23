//! `SpriteRenderer` component, `PivotMode` enum, and `SpriteRendererFlags`
//! newtype.
//!
//! Compose with `LocalTransform2D` / `GlobalTransform2D` for placement and
//! with an optional effective-sprite override (see
//! [`crate::effective_sprite`]) such as `acacia-animation2d`'s `Animator2D`
//! for frame-based playback.

use acacia_ecs::Component;
use acacia_loader::Handle;
use glam::Vec2;

use crate::sprite_asset::Sprite;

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

/// How the renderer picks the sprite pivot for rendering.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum PivotMode {
    /// Use the pivot baked into the `Sprite` asset (default).
    #[default]
    Asset,
    /// Override the asset's pivot with a runtime value. `Vec2` is normalized
    /// to `[0, 1]` over the sprite's rect, where `(0.5, 0.5)` is centered.
    Override(Vec2),
}

/// Per-entity sprite renderer.
///
/// Compose with `GlobalTransform2D` for placement. Optionally compose with a
/// component that registers an effective-sprite override — `Animator2D` in
/// `acacia-animation2d` — whose resolved sprite replaces `self.sprite` at
/// collect time without mutating this component.
///
/// **Pivot storage**: when `flags.use_asset_pivot()` is true, the `pivot`
/// field is ignored and the renderer uses `sprite.get().unwrap().pivot`.
/// When false, `pivot` is used as a normalized override over the sprite's
/// rect. Use [`SpriteRenderer::with_pivot`] to set this safely.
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
pub struct SpriteRenderer {
    pub sprite: Handle<Sprite>,
    /// Normalized pivot override in `[0, 1]` over the rect, used only when
    /// `flags.get(FLAG_USE_ASSET_PIVOT)` is false.
    pub pivot: Vec2,
    /// sRGB tint multiplier. `[1.0; 4]` = no tint.
    pub color: [f32; 4],
    /// sRGB fill colour; alpha is the fill amount. `[0.0; 4]` = no fill.
    pub fill: [f32; 4],
    pub sort_layer: u8,
    pub order_in_layer: i16,
    pub flags: SpriteRendererFlags,
}

impl SpriteRenderer {
    /// New renderer with the given sprite. Defaults to visible, white tint,
    /// no fill, asset-baked pivot, layer 0 / order 0.
    pub fn new(sprite: Handle<Sprite>) -> Self {
        Self {
            sprite,
            pivot: Vec2::splat(0.5),
            color: [1.0; 4],
            fill: [0.0; 4],
            sort_layer: 0,
            order_in_layer: 0,
            flags: SpriteRendererFlags::DEFAULT,
        }
    }

    pub fn with_color(mut self, c: [f32; 4]) -> Self {
        self.color = c;
        self
    }

    pub fn with_fill(mut self, fill: [f32; 4]) -> Self {
        self.fill = fill;
        self
    }

    pub fn with_flip(mut self, x: bool, y: bool) -> Self {
        self.flags.set(FLAG_FLIP_X, x);
        self.flags.set(FLAG_FLIP_Y, y);
        self
    }

    pub fn with_visible(mut self, visible: bool) -> Self {
        self.flags.set(FLAG_VISIBLE, visible);
        self
    }

    pub fn with_sort_layer(mut self, layer: u8) -> Self {
        self.sort_layer = layer;
        self
    }

    pub fn with_order(mut self, order: i16) -> Self {
        self.order_in_layer = order;
        self
    }

    pub fn with_pivot(mut self, mode: PivotMode) -> Self {
        match mode {
            PivotMode::Asset => {
                self.flags.set(FLAG_USE_ASSET_PIVOT, true);
            }
            PivotMode::Override(p) => {
                self.flags.set(FLAG_USE_ASSET_PIVOT, false);
                self.pivot = p;
            }
        }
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
}

#[cfg(test)]
#[path = "tests/renderer/mod.rs"]
mod tests;

impl acacia_ecs::EnableableComponent for SpriteRenderer {}
