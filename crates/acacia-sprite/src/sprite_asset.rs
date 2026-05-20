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
//! and runtime handles. The `Stored*` siblings below carry the on-disk
//! representations that the loader deserialises.

use acacia_core::{Asset, AssetId, Resource};
use acacia_image::Image;
use acacia_loader::Handle;
use glam::{Vec2, Vec4};
use serde::{Deserialize, Serialize};

use crate::rect2::Rect2;
use crate::LoopMode;

/// Default `pixels_per_unit` for sprites — matches the pinned 2D convention.
pub const DEFAULT_PIXELS_PER_UNIT: f32 = 100.0;

// ---------------------------------------------------------------------------
// Filter / wrap / colour-space enums
// ---------------------------------------------------------------------------

/// GPU sampler filter mode for a sprite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpriteFilter {
    /// Nearest-neighbour sampling, the canonical pixel-art choice.
    #[default]
    Nearest,
    /// Bilinear sampling for smoother content (UI, scaled artwork).
    Linear,
}

/// GPU sampler wrap mode for a sprite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpriteWrap {
    /// Clamp UV outside `[0, 1]` to the edge texel.
    #[default]
    Clamp,
    /// Tile.
    Repeat,
    /// Mirror at each unit boundary.
    Mirror,
}

/// Colour space of the source pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorSpace {
    /// 8-bit gamma-encoded sRGB; the default for diffuse content.
    #[default]
    Srgb,
    /// Already-linear data (normal maps, single-channel masks, HDR).
    Linear,
}

/// Playback direction for a sprite animation. Layered on top of [`LoopMode`]:
/// `loop_mode` controls whether playback stops or restarts at the end;
/// `direction` controls the per-cycle traversal order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackDirection {
    /// Frames `[0..N)` in order.
    #[default]
    Forward,
    /// `[0..N-1]` then `[N-2..0]` per cycle.
    PingPong,
    /// Frames `[N-1..=0]` per cycle.
    Reverse,
}

// ---------------------------------------------------------------------------
// Runtime types (no serde — these hold Handle<T>)
// ---------------------------------------------------------------------------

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
    /// Optional trimmed inner rect for atlas-packed sprites with stripped
    /// transparent margins.
    pub trim_rect: Option<Rect2>,
    pub pivot: Vec2,
    pub pixels_per_unit: f32,
    /// 9-slice borders in pixels `(left, bottom, right, top)`.
    pub border: Option<Vec4>,
    /// Polygon-mode mesh data when the sprite is not a plain quad.
    pub mesh: Option<SpriteMesh>,
    /// Physics-shape outlines (list of polygon loops). Consumed by
    /// `acacia-physics2d` when it lands.
    pub physics_shape: Option<Vec<Vec<Vec2>>>,
    /// Optional companion normal map for `acacia-light2d` lighting.
    pub normal_map: Option<Handle<Image>>,
    pub color_space: ColorSpace,
    pub premultiplied: bool,
    pub filter: SpriteFilter,
    pub wrap: SpriteWrap,
}

impl Resource for Sprite {}
impl Asset for Sprite {}

/// CPU-side polygon mesh used when a sprite is sliced into a triangulated
/// polygon (`mode = "polygon"` in the importer).
#[derive(Debug, Clone)]
pub struct SpriteMesh {
    pub vertices: Vec<Vec2>,
    pub uvs: Vec<Vec2>,
    pub indices: Vec<u16>,
}

/// Packed texture atlas — a GPU texture holding multiple sprite rects.
///
/// Foundation defines a minimal shape; the sprite-sheet importer fills in
/// per-sprite rects and the texture handle. Replaces the Step-0 `texture: u64`
/// placeholder with a proper `Handle<Image>`.
#[derive(Debug, Clone)]
pub struct TextureAtlas {
    /// GPU texture handle for the packed atlas image. Resolved by the
    /// `TextureAtlasLoader` from the stored `AssetId`.
    pub texture: Handle<Image>,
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
    pub sprite_id: AssetId,
    pub rect: Rect2,
    pub pivot: Vec2,
}

/// Frame-based sprite animation. `frames` is the in-order sequence of sprite
/// handles; `frame_duration` is per-frame in seconds; `loop_mode` controls
/// what happens when playback reaches the end; `direction` controls the
/// per-cycle traversal order.
#[derive(Debug, Clone)]
pub struct SpriteAnimation {
    pub frames: Vec<Handle<Sprite>>,
    pub frame_duration: f32,
    pub loop_mode: LoopMode,
    pub direction: PlaybackDirection,
}

impl Resource for SpriteAnimation {}
impl Asset for SpriteAnimation {}

impl Default for SpriteAnimation {
    fn default() -> Self {
        Self {
            frames: Vec::new(),
            frame_duration: 1.0 / 12.0, // 12fps as a sensible default
            loop_mode: LoopMode::Loop,
            direction: PlaybackDirection::Forward,
        }
    }
}

// ---------------------------------------------------------------------------
// Stored types — serde-friendly, hold AssetId references
// ---------------------------------------------------------------------------

/// On-disk representation of a [`Sprite`]. The loader resolves `atlas` into a
/// runtime [`Handle<TextureAtlas>`] and registers it as a dependency.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredSprite {
    pub atlas: AssetId,
    pub rect: Rect2,
    #[serde(default)]
    pub trim_rect: Option<Rect2>,
    pub pivot: [f32; 2],
    #[serde(default = "default_pixels_per_unit_stored")]
    pub pixels_per_unit: f32,
    #[serde(default)]
    pub border: Option<[f32; 4]>,
    #[serde(default)]
    pub mesh: Option<StoredSpriteMesh>,
    #[serde(default)]
    pub physics_shape: Option<Vec<Vec<[f32; 2]>>>,
    #[serde(default)]
    pub normal_map: Option<AssetId>,
    #[serde(default)]
    pub color_space: ColorSpace,
    #[serde(default = "default_true")]
    pub premultiplied: bool,
    #[serde(default)]
    pub filter: SpriteFilter,
    #[serde(default)]
    pub wrap: SpriteWrap,
}

/// On-disk representation of a [`TextureAtlas`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredTextureAtlas {
    pub texture: AssetId,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub sprites: Vec<StoredAtlasEntry>,
}

/// On-disk per-sprite atlas entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredAtlasEntry {
    pub name: String,
    pub sprite_id: AssetId,
    pub rect: Rect2,
    pub pivot: [f32; 2],
}

/// On-disk polygon mesh for the polygon-mode slicer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredSpriteMesh {
    pub vertices: Vec<[f32; 2]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u16>,
}

/// On-disk representation of a [`SpriteAnimation`]. Frames reference
/// `Sprite` assets by id.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredSpriteAnimation {
    pub frames: Vec<AssetId>,
    #[serde(default = "default_frame_duration")]
    pub frame_duration: f32,
    #[serde(default = "default_loop_mode")]
    pub loop_mode: LoopMode,
    #[serde(default)]
    pub direction: PlaybackDirection,
}

fn default_pixels_per_unit_stored() -> f32 {
    DEFAULT_PIXELS_PER_UNIT
}

fn default_frame_duration() -> f32 {
    1.0 / 12.0
}

fn default_loop_mode() -> LoopMode {
    LoopMode::Loop
}

fn default_true() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_pixels_per_unit_matches_spec() {
        assert_eq!(DEFAULT_PIXELS_PER_UNIT, 100.0);
    }

    #[test]
    fn texture_atlas_has_handle_typed_texture() {
        // Compile-time check: `TextureAtlas.texture` is a `Handle<Image>`,
        // not a `u64`.
        fn assert_typed(atlas: &TextureAtlas) -> &Handle<Image> {
            &atlas.texture
        }
        let atlas = TextureAtlas {
            texture: Handle::<Image>::new(AssetId::new()),
            sprites: Vec::new(),
            width: 0,
            height: 0,
        };
        let _ = assert_typed(&atlas);
    }

    #[test]
    fn stored_sprite_toml_round_trip() {
        let stored = StoredSprite {
            atlas: AssetId::new(),
            rect: Rect2::new(Vec2::ZERO, Vec2::new(16.0, 24.0)),
            trim_rect: None,
            pivot: [0.5, 0.5],
            pixels_per_unit: 100.0,
            border: None,
            mesh: None,
            physics_shape: None,
            normal_map: None,
            color_space: ColorSpace::Srgb,
            premultiplied: true,
            filter: SpriteFilter::Nearest,
            wrap: SpriteWrap::Clamp,
        };
        let toml = toml::to_string(&stored).expect("serialize");
        let parsed: StoredSprite = toml::from_str(&toml).expect("deserialize");
        assert_eq!(parsed.atlas, stored.atlas);
        assert_eq!(parsed.pivot, stored.pivot);
        assert_eq!(parsed.pixels_per_unit, stored.pixels_per_unit);
    }

    #[test]
    fn stored_texture_atlas_toml_round_trip() {
        let sprite_id = AssetId::new();
        let stored = StoredTextureAtlas {
            texture: AssetId::new(),
            width: 256,
            height: 256,
            sprites: vec![StoredAtlasEntry {
                name: "frame_0".to_string(),
                sprite_id,
                rect: Rect2::new(Vec2::ZERO, Vec2::new(32.0, 32.0)),
                pivot: [0.5, 0.5],
            }],
        };
        let toml = toml::to_string(&stored).expect("serialize");
        let parsed: StoredTextureAtlas = toml::from_str(&toml).expect("deserialize");
        assert_eq!(parsed.texture, stored.texture);
        assert_eq!(parsed.sprites.len(), 1);
        assert_eq!(parsed.sprites[0].name, "frame_0");
        assert_eq!(parsed.sprites[0].sprite_id, sprite_id);
    }

    #[test]
    fn stored_sprite_animation_toml_round_trip() {
        let frame_a = AssetId::new();
        let frame_b = AssetId::new();
        let stored = StoredSpriteAnimation {
            frames: vec![frame_a, frame_b],
            frame_duration: 0.125,
            loop_mode: LoopMode::Loop,
            direction: PlaybackDirection::PingPong,
        };
        let toml = toml::to_string(&stored).expect("serialize");
        let parsed: StoredSpriteAnimation = toml::from_str(&toml).expect("deserialize");
        assert_eq!(parsed.frames, vec![frame_a, frame_b]);
        assert_eq!(parsed.frame_duration, 0.125);
        assert_eq!(parsed.direction, PlaybackDirection::PingPong);
    }
}
