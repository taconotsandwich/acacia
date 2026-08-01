//! `SpriteRenderer2D` component, `PivotMode` enum, and `SpriteRendererFlags`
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
/// Access is through the [`SpriteRenderer2D`] builder / accessor methods, or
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
/// rect. Use [`SpriteRenderer2D::with_pivot`] to set this safely.
///
/// **Tint colour space**: `color` is interpreted as sRGB. The shader decodes
/// sRGB → linear, multiplies, blends; the project's swapchain is sRGB so the
/// final output is gamma-correct.
///
/// **Flip semantics**: texture-flip (UV swap). The sprite's world anchor
/// does not move when flipped, so child entities and physics colliders stay
/// put.
#[derive(Debug, Clone, Component)]
pub struct SpriteRenderer2D {
    pub sprite: Handle<Sprite>,
    /// Normalized pivot override in `[0, 1]` over the rect, used only when
    /// `flags.get(FLAG_USE_ASSET_PIVOT)` is false.
    pub pivot: Vec2,
    /// sRGB tint multiplier. `[1.0; 4]` = no tint.
    pub color: [f32; 4],
    pub sort_layer: u8,
    pub order_in_layer: i16,
    pub flags: SpriteRendererFlags,
}

impl SpriteRenderer2D {
    /// New renderer with the given sprite. Defaults to visible, white tint,
    /// asset-baked pivot, layer 0 / order 0.
    pub fn new(sprite: Handle<Sprite>) -> Self {
        Self {
            sprite,
            pivot: Vec2::splat(0.5),
            color: [1.0; 4],
            sort_layer: 0,
            order_in_layer: 0,
            flags: SpriteRendererFlags::DEFAULT,
        }
    }

    pub fn with_color(mut self, c: [f32; 4]) -> Self {
        self.color = c;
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
mod tests {
    use super::*;
    use acacia_core::AssetId;

    fn dummy_sprite() -> Handle<Sprite> {
        Handle::<Sprite>::new(AssetId::new())
    }

    #[test]
    fn new_defaults_are_visible_with_asset_pivot_and_white_tint() {
        let r = SpriteRenderer2D::new(dummy_sprite());
        assert!(r.is_visible());
        assert!(!r.flip_x());
        assert!(!r.flip_y());
        assert_eq!(r.pivot_mode(), PivotMode::Asset);
        assert_eq!(r.color, [1.0; 4]);
        assert_eq!(r.sort_layer, 0);
        assert_eq!(r.order_in_layer, 0);
    }

    #[test]
    fn builder_sets_flags_and_state() {
        let r = SpriteRenderer2D::new(dummy_sprite())
            .with_color([0.5, 0.5, 1.0, 0.8])
            .with_flip(true, true)
            .with_visible(false)
            .with_sort_layer(2)
            .with_order(-3);
        assert!(!r.is_visible());
        assert!(r.flip_x());
        assert!(r.flip_y());
        assert_eq!(r.color, [0.5, 0.5, 1.0, 0.8]);
        assert_eq!(r.sort_layer, 2);
        assert_eq!(r.order_in_layer, -3);
    }

    #[test]
    fn pivot_mode_override_round_trip() {
        let r = SpriteRenderer2D::new(dummy_sprite())
            .with_pivot(PivotMode::Override(Vec2::new(0.25, 0.75)));
        assert_eq!(r.pivot_mode(), PivotMode::Override(Vec2::new(0.25, 0.75)));
        assert!(!r.flags.get(FLAG_USE_ASSET_PIVOT));
    }

    #[test]
    fn pivot_mode_asset_round_trip() {
        let r = SpriteRenderer2D::new(dummy_sprite())
            .with_pivot(PivotMode::Override(Vec2::new(0.25, 0.75)))
            .with_pivot(PivotMode::Asset);
        assert_eq!(r.pivot_mode(), PivotMode::Asset);
        assert!(r.flags.get(FLAG_USE_ASSET_PIVOT));
    }

    #[test]
    fn flags_set_and_get() {
        let mut f = SpriteRendererFlags::DEFAULT;
        assert!(f.get(FLAG_VISIBLE));
        f.set(FLAG_VISIBLE, false);
        assert!(!f.get(FLAG_VISIBLE));
        f.set(FLAG_FLIP_X, true);
        assert!(f.get(FLAG_FLIP_X));
        assert!(!f.get(FLAG_FLIP_Y));
    }
}
