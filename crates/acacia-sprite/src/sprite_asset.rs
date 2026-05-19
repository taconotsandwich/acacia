//! Asset type definitions: `Sprite`, `TextureAtlas`, `SpriteAnimation`.
//!
//! Foundation defines only the data shapes. The sprite-sheet importer
//! (`2d/sprite-import`) populates `TextureAtlas` with packed sprites and emits
//! `Sprite` + `SpriteAnimation` metadata; the sprite renderer (`2d/sprite`)
//! consumes them.
//!
//! These types contain `Handle<T>` fields and follow the same pattern as
//! `LitMaterial` (in `acacia-material`): no `serde` derive — runtime
//! representations, not on-disk. The importer/loader bridges binary persistence
//! and runtime handles.

use acacia_core::{Asset, Resource};
use acacia_loader::Handle;
use glam::Vec2;

use crate::rect2::Rect2;
use crate::LoopMode;

/// Default `pixels_per_unit` for sprites — matches the pinned 2D convention.
pub const DEFAULT_PIXELS_PER_UNIT: f32 = 100.0;

/// One frame within a packed `TextureAtlas`.
///
/// `rect` is in pixel coordinates within the atlas texture. `pivot` is
/// normalized to `(0..1)` over the rect, where `(0.5, 0.5)` is the center.
/// `pixels_per_unit` scales the sprite to world units: a 100-pixel wide sprite
/// at `pixels_per_unit = 100` is 1 world unit wide.
#[derive(Debug, Clone)]
pub struct Sprite {
    pub atlas: Handle<TextureAtlas>,
    pub rect: Rect2,
    pub pivot: Vec2,
    pub pixels_per_unit: f32,
}

impl Resource for Sprite {}
impl Asset for Sprite {}

/// Packed texture atlas — a GPU texture holding multiple sprite rects.
///
/// Foundation defines a minimal shape; the sprite-sheet importer fills in
/// per-sprite rects and the texture handle.
#[derive(Debug, Clone, Default)]
pub struct TextureAtlas {
    /// Native GPU texture handle. Zero means "no texture bound yet" (e.g., the
    /// importer hasn't run). Concrete typing arrives with `2d/sprite-import`.
    pub texture: u64,
    /// Per-sprite rects in pixel coordinates (atlas-relative).
    pub sprites: Vec<AtlasSpriteEntry>,
    /// Atlas texture width in pixels.
    pub width: u32,
    /// Atlas texture height in pixels.
    pub height: u32,
}

impl Resource for TextureAtlas {}
impl Asset for TextureAtlas {}

/// Per-sprite metadata stored on an atlas. Used by the importer to record
/// where each sprite lives within the packed texture.
#[derive(Debug, Clone)]
pub struct AtlasSpriteEntry {
    pub name: String,
    pub rect: Rect2,
    pub pivot: Vec2,
}

/// Frame-based sprite animation. `frames` is the in-order sequence of sprite
/// handles; `frame_duration` is per-frame in seconds; `loop_mode` controls
/// what happens when playback reaches the end.
#[derive(Debug, Clone)]
pub struct SpriteAnimation {
    pub frames: Vec<Handle<Sprite>>,
    pub frame_duration: f32,
    pub loop_mode: LoopMode,
}

impl Resource for SpriteAnimation {}
impl Asset for SpriteAnimation {}

impl Default for SpriteAnimation {
    fn default() -> Self {
        Self {
            frames: Vec::new(),
            frame_duration: 1.0 / 12.0, // 12fps as a sensible default
            loop_mode: LoopMode::Loop,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_pixels_per_unit_matches_spec() {
        assert_eq!(DEFAULT_PIXELS_PER_UNIT, 100.0);
    }

    #[test]
    fn texture_atlas_default_is_empty() {
        let a = TextureAtlas::default();
        assert_eq!(a.texture, 0);
        assert!(a.sprites.is_empty());
        assert_eq!(a.width, 0);
        assert_eq!(a.height, 0);
    }
}
