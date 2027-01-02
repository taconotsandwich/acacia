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

use acacia_core::AssetRef;
use std::collections::HashMap;

use acacia_core::{Asset, AssetId, FilterMode, Rect, Resource, TextureColorSpace, TextureWrapMode, Vector2, Vector4};
#[cfg(feature = "render")]
use acacia_gpu::GpuTextureId;
#[cfg(feature = "render")]
use acacia_image::Texture;
use acacia_loader::Handle;
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// Default `pixels_per_unit` for sprites — matches the pinned 2D convention.
pub const DEFAULT_PIXELS_PER_UNIT: f32 = 100.0;

// ---------------------------------------------------------------------------
// Per-atlas enums (renderer-consumed)
// ---------------------------------------------------------------------------

/// Alpha encoding baked per-atlas. Selects the blend state used by the sprite
/// render feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SpriteAlphaEncoding {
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
    pub(crate) atlas: Handle<TextureAtlas>,
    pub(crate) rect: Rect,
    /// Optional trimmed inner rect for atlas-packed sprites with stripped
    /// transparent margins.
    pub(crate) trim_rect: Option<Rect>,
    pub(crate) pivot: Vector2,
    pub(crate) pixels_per_unit: f32,
    /// 9-slice borders in pixels `(left, bottom, right, top)`.
    pub(crate) border: Option<Vector4>,
    /// Polygon-mode mesh data when the sprite is not a plain quad.
    pub(crate) mesh: Option<SpriteMesh>,
    /// Physics-shape outlines (list of polygon loops). Consumed by
    /// `acacia-physics2d` when it lands.
    pub(crate) physics_shape: Option<Vec<Vec<Vec2>>>,
    /// Optional companion normal map for `acacia-light2d` lighting.
    #[cfg(feature = "render")]
    pub(crate) normal_map: Option<Handle<Texture>>,
    pub(crate) color_space: TextureColorSpace,
    pub(crate) premultiplied: bool,
    pub(crate) filter: FilterMode,
    pub(crate) wrap: TextureWrapMode,
}

impl Sprite {
    pub fn atlas(&self) -> AssetRef<TextureAtlas> {
        AssetRef::new(self.atlas.id())
    }

    pub const fn rect(&self) -> Rect {
        self.rect
    }

    pub const fn trim_rect(&self) -> Option<Rect> {
        self.trim_rect
    }

    pub const fn pivot(&self) -> Vector2 {
        self.pivot
    }

    pub const fn pixels_per_unit(&self) -> f32 {
        self.pixels_per_unit
    }

    pub const fn border(&self) -> Option<Vector4> {
        self.border
    }

    pub const fn premultiplied(&self) -> bool {
        self.premultiplied
    }

    pub const fn filter(&self) -> FilterMode {
        self.filter
    }

    pub const fn wrap(&self) -> TextureWrapMode {
        self.wrap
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
#[derive(Debug, Clone)]
pub struct TextureAtlas {
    /// Stable identity across re-imports. The importer guarantees the same
    /// `key` resolves to the same `AssetId(TextureAtlas)`.
    pub(crate) key: String,
    /// Asset-layer handle to the packed atlas image. Set by
    /// `TextureAtlasLoader` from the stored `AssetId`. `None` when the atlas
    /// is constructed directly (e.g., renderer tests that upload to GPU
    /// without going through the asset system).
    #[cfg(feature = "render")]
    pub(crate) texture: Option<Handle<Texture>>,
    /// GPU texture handle. `None` until the GPU upload has completed;
    /// rendering checks this each frame. Omitted from data-only builds.
    #[cfg(feature = "render")]
    pub(crate) gpu_texture: Option<GpuTextureId>,
    /// The stored `AssetId` of the packed atlas image, kept in every feature
    /// set so metadata-only builds still know which texture the atlas names.
    pub(crate) source_texture: AssetId,
    /// Per-sprite rects in pixel coordinates (atlas-relative).
    pub(crate) sprites: Vec<AtlasSpriteEntry>,
    /// Lookup index `name → position in sprites`. Built by the importer.
    pub(crate) sprites_by_name: HashMap<String, u32>,
    /// Atlas texture width in pixels.
    pub(crate) width: u32,
    /// Atlas texture height in pixels.
    pub(crate) height: u32,
    /// Sampler filter mode baked at import time.
    pub(crate) filter_mode: FilterMode,
    /// Alpha encoding baked at import time.
    pub(crate) alpha_mode: SpriteAlphaEncoding,
}

impl Default for TextureAtlas {
    fn default() -> Self {
        Self {
            key: String::new(),
            #[cfg(feature = "render")]
            texture: None,
            #[cfg(feature = "render")]
            gpu_texture: None,
            source_texture: AssetId::default(),
            sprites: Vec::new(),
            sprites_by_name: HashMap::new(),
            width: 0,
            height: 0,
            filter_mode: FilterMode::Linear,
            alpha_mode: SpriteAlphaEncoding::default(),
        }
    }
}

impl TextureAtlas {
    pub const fn width(&self) -> u32 {
        self.width
    }

    pub const fn height(&self) -> u32 {
        self.height
    }

    pub const fn filter_mode(&self) -> FilterMode {
        self.filter_mode
    }

    pub fn sprite_count(&self) -> usize {
        self.sprites.len()
    }

    /// The packed atlas image asset, or `None` when the atlas has no image
    /// asset reference.
    #[cfg(feature = "render")]
    pub fn texture(&self) -> Option<AssetRef<Texture>> {
        self.texture.as_ref().map(|handle| AssetRef::new(handle.id()))
    }

    /// The names of every sprite in this atlas, in packed index order.
    pub fn sprite_names(&self) -> Vec<&str> {
        self.sprites.iter().map(|entry| entry.name.as_str()).collect()
    }

    /// The sprite reference at packed `index`, or `None` when out of range.
    pub fn get_by_index(&self, index: usize) -> Option<AssetRef<Sprite>> {
        self.sprites.get(index).map(|entry| AssetRef::new(entry.sprite_id))
    }

    /// The sprite reference named `name`, or `None` when not present.
    pub fn get_by_name(&self, name: &str) -> Option<AssetRef<Sprite>> {
        let index = *self.sprites_by_name.get(name)? as usize;
        self.sprites.get(index).map(|entry| AssetRef::new(entry.sprite_id))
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
    pub rect: Rect,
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
    pub rect: Rect,
    pub trim_rect: Option<Rect>,
    pub pivot: [f32; 2],
    pub pixels_per_unit: f32,
    pub border: Option<[f32; 4]>,
    pub mesh: Option<StoredSpriteMesh>,
    pub physics_shape: Option<Vec<Vec<[f32; 2]>>>,
    pub normal_map: Option<AssetId>,
    pub color_space: TextureColorSpace,
    pub premultiplied: bool,
    pub filter: FilterMode,
    pub wrap: TextureWrapMode,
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
    pub alpha_mode: SpriteAlphaEncoding,
}

/// On-disk per-sprite atlas entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredAtlasEntry {
    pub name: String,
    pub sprite_id: AssetId,
    pub rect: Rect,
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
