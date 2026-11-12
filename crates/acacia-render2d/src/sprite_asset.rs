//! Asset type definitions: `Sprite`, `TextureAtlas`.
//!
//! Foundation defines the data shapes. The sprite-sheet importer
//! (`feature/sprite-pipeline`) populates `TextureAtlas` with packed sprites
//! and emits `Sprite` metadata; the sprite renderer
//! (`feature/sprite-rendering`) consumes them. The animation clip that
//! sequences these sprites lives in `acacia-animation2d`.
//!
//! These types contain `Handle<T>` fields and follow the same pattern as
//! `LitMaterial` (in `acacia-material`): no `serde` derive — runtime
//! representations, not on-disk. The importer/loader bridges binary persistence
//! and runtime handles. The `Stored*` siblings below carry the on-disk
//! representations that the loader deserialises.

use std::collections::HashMap;

use acacia_core::{Asset, AssetId, Resource};
#[cfg(feature = "render")]
use acacia_gpu::TextureHandle;
#[cfg(feature = "render")]
use acacia_image::Texture;
use acacia_loader::Handle;
use glam::{Vec2, Vec4};
use serde::{Deserialize, Serialize};

use crate::rect2::Rect2;
/// Default `pixels_per_unit` for sprites — matches the pinned 2D convention.
pub const DEFAULT_PIXELS_PER_UNIT: f32 = 100.0;

// ---------------------------------------------------------------------------
// Per-sprite enums (importer-emitted)
// ---------------------------------------------------------------------------

/// Per-sprite GPU sampler filter mode emitted by the importer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpriteFilter {
    /// Nearest-neighbour sampling, the canonical pixel-art choice.
    #[default]
    Nearest,
    /// Bilinear sampling for smoother content (UI, scaled artwork).
    Linear,
}

/// Per-sprite GPU sampler wrap mode emitted by the importer.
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

// ---------------------------------------------------------------------------
// Per-atlas enums (renderer-consumed)
// ---------------------------------------------------------------------------

/// Sampling filter mode baked per-atlas. Selects the sampler the sprite
/// render feature binds when drawing this atlas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FilterMode {
    /// Bilinear filtering. Default for general 2D content.
    #[default]
    Linear,
    /// Nearest-neighbor filtering. Default for pixel-art content.
    Nearest,
}

/// Alpha encoding baked per-atlas. Selects the blend state used by the sprite
/// render feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AlphaMode {
    /// Premultiplied RGB. Blend = `(One, OneMinusSrcAlpha)`. Default.
    #[default]
    Premultiplied,
    /// Straight (un-multiplied) RGB. Blend = `(SrcAlpha, OneMinusSrcAlpha)`.
    Straight,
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
///
/// `rect` is **not stable** across importer re-runs (the packer may move
/// regions). Only `(atlas.key, sprite_name)` is stable — the importer
/// guarantees `AssetId` stability per name. Serialized scene references must
/// resolve via name, not by stashing a rect.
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
    #[cfg(feature = "render")]
    pub normal_map: Option<Handle<Texture>>,
    pub color_space: ColorSpace,
    pub premultiplied: bool,
    pub filter: SpriteFilter,
    pub wrap: SpriteWrap,
}

impl Sprite {
    /// Minimal sprite from an atlas handle + rect + pivot + ppu. Other fields
    /// default to importer-baseline values (no trim, no border, no mesh, no
    /// physics, no normal map; sRGB; premultiplied; nearest+clamp). Intended
    /// for tests and code that builds sprites directly without the importer.
    pub fn from_atlas(
        atlas: Handle<TextureAtlas>,
        rect: Rect2,
        pivot: Vec2,
        pixels_per_unit: f32,
    ) -> Self {
        Self {
            atlas,
            rect,
            trim_rect: None,
            pivot,
            pixels_per_unit,
            border: None,
            mesh: None,
            physics_shape: None,
            #[cfg(feature = "render")]
            normal_map: None,
            color_space: ColorSpace::Srgb,
            premultiplied: true,
            filter: SpriteFilter::Nearest,
            wrap: SpriteWrap::Clamp,
        }
    }
}

impl Resource for Sprite {}
impl Asset for Sprite {
    const TYPE_NAME: &'static str = "acacia.render2d.sprite";
}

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
/// The importer fills in per-sprite rects, the asset-layer image handle, the
/// `key` (stable across re-imports), and the `filter_mode` / `alpha_mode`
/// values baked into the asset header. A separate GPU upload step populates
/// `gpu_texture`; the renderer checks it each frame.
#[derive(Debug, Clone, Default)]
pub struct TextureAtlas {
    /// Stable identity across re-imports. The importer guarantees the same
    /// `key` resolves to the same `AssetId(TextureAtlas)`.
    pub key: String,
    /// Asset-layer handle to the packed atlas image. Set by
    /// `TextureAtlasLoader` from the stored `AssetId`. `None` when the atlas
    /// is constructed directly (e.g., renderer tests that upload to GPU
    /// without going through the asset system).
    #[cfg(feature = "render")]
    pub texture: Option<Handle<Texture>>,
    /// GPU texture handle. `None` until the GPU upload has completed;
    /// rendering checks this each frame. Omitted from data-only builds.
    #[cfg(feature = "render")]
    pub gpu_texture: Option<TextureHandle>,
    /// The stored `AssetId` of the packed atlas image, kept in every feature
    /// set so metadata-only builds still know which texture the atlas names.
    pub source_texture: AssetId,
    /// Per-sprite rects in pixel coordinates (atlas-relative).
    pub sprites: Vec<AtlasSpriteEntry>,
    /// Lookup index `name → position in sprites`. Built by the importer.
    pub sprites_by_name: HashMap<String, u32>,
    /// Atlas texture width in pixels.
    pub width: u32,
    /// Atlas texture height in pixels.
    pub height: u32,
    /// Sampler filter mode baked at import time.
    pub filter_mode: FilterMode,
    /// Alpha encoding baked at import time.
    pub alpha_mode: AlphaMode,
}

impl TextureAtlas {
    /// Look up an atlas entry by name. Returns `None` if the name is not
    /// present in `sprites_by_name`.
    pub fn sprite(&self, name: &str) -> Option<&AtlasSpriteEntry> {
        let idx = *self.sprites_by_name.get(name)? as usize;
        self.sprites.get(idx)
    }
}

impl Resource for TextureAtlas {}
impl Asset for TextureAtlas {
    const TYPE_NAME: &'static str = "acacia.render2d.textureatlas";
}

/// Per-sprite metadata stored on an atlas. Used by the importer to record
/// where each sprite lives within the packed texture.
#[derive(Debug, Clone)]
pub struct AtlasSpriteEntry {
    pub name: String,
    pub sprite_id: AssetId,
    pub rect: Rect2,
    pub pivot: Vec2,
}

// ---------------------------------------------------------------------------
// Stored types — serde-friendly, hold AssetId references
// ---------------------------------------------------------------------------

/// On-disk representation of a [`Sprite`]. The loader resolves `atlas` into a
/// runtime [`Handle<TextureAtlas>`] and registers it as a dependency.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredSprite {
    pub atlas: AssetId,
    pub rect: Rect2,
    pub trim_rect: Option<Rect2>,
    pub pivot: [f32; 2],
    pub pixels_per_unit: f32,
    pub border: Option<[f32; 4]>,
    pub mesh: Option<StoredSpriteMesh>,
    pub physics_shape: Option<Vec<Vec<[f32; 2]>>>,
    pub normal_map: Option<AssetId>,
    pub color_space: ColorSpace,
    pub premultiplied: bool,
    pub filter: SpriteFilter,
    pub wrap: SpriteWrap,
}

/// On-disk representation of a [`TextureAtlas`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTextureAtlas {
    pub texture: AssetId,
    pub width: u32,
    pub height: u32,
    pub key: String,
    pub sprites: Vec<StoredAtlasEntry>,
    pub filter_mode: FilterMode,
    pub alpha_mode: AlphaMode,
}

/// On-disk per-sprite atlas entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredAtlasEntry {
    pub name: String,
    pub sprite_id: AssetId,
    pub rect: Rect2,
    pub pivot: [f32; 2],
}

/// On-disk polygon mesh for the polygon-mode slicer.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredSpriteMesh {
    pub vertices: Vec<[f32; 2]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u16>,
}

#[cfg(test)]
#[path = "tests/sprite_asset/mod.rs"]
mod tests;
