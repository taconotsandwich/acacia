//! Asset type definitions: `Sprite`, `TextureAtlas`, `AnimationClip2D`.
//!
//! Foundation defines the data shapes. The sprite-sheet importer
//! (`feature/sprite-pipeline`) populates `TextureAtlas` with packed sprites
//! and emits `Sprite` + `AnimationClip2D` metadata; the sprite renderer
//! (`feature/sprite-rendering`) consumes them.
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
use acacia_image::Image;
use acacia_loader::Handle;
use glam::{Vec2, Vec4};
use serde::{Deserialize, Serialize};

use crate::rect2::Rect2;
use crate::LoopMode;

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
    pub normal_map: Option<Handle<Image>>,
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
    pub texture: Option<Handle<Image>>,
    /// GPU texture handle. `None` until the GPU upload has completed;
    /// rendering checks this each frame. Omitted from data-only builds.
    #[cfg(feature = "render")]
    pub gpu_texture: Option<TextureHandle>,
    /// Authored source texture identity retained by metadata-only builds.
    #[cfg(not(feature = "render"))]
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

/// Frame-based sprite animation.
///
/// Sampling has two paths:
/// - `frame_offsets` empty → uniform `frame_duration` per frame (O(1) sampling).
/// - `frame_offsets` non-empty → SoA with cumulative start times; `length =
///   frames.len() + 1`, last entry = total duration. O(log n) binary search.
///
/// `loop_mode` controls what happens when playback reaches the end;
/// `direction` controls the per-cycle traversal order.
#[derive(Debug, Clone)]
pub struct AnimationClip2D {
    pub frames: Vec<Handle<Sprite>>,
    /// Per-frame duration in seconds. Used when `frame_offsets` is empty.
    pub frame_duration: f32,
    /// Optional cumulative start times for variable-duration playback. When
    /// non-empty, `frame_offsets[i]` is the start of frame `i` and
    /// `frame_offsets[frames.len()]` is the total clip duration. Otherwise
    /// playback uses `frame_duration` uniformly.
    pub frame_offsets: Vec<f32>,
    pub loop_mode: LoopMode,
    pub direction: PlaybackDirection,
}

impl AnimationClip2D {
    /// Total clip duration in seconds.
    pub fn total_duration(&self) -> f32 {
        if let Some(&total) = self.frame_offsets.last() {
            return total;
        }
        self.frame_duration.max(0.0) * self.frames.len() as f32
    }

    /// Frame index at the given `time` (clamped to the last frame for `Once`,
    /// the caller is expected to apply `LoopMode` wrapping before calling).
    /// Returns `0` when the clip has no frames.
    pub fn frame_at(&self, time: f32) -> usize {
        if self.frames.is_empty() {
            return 0;
        }
        if !self.frame_offsets.is_empty() {
            let last = self.frames.len() - 1;
            let t = time.max(0.0);
            let mut lo = 0usize;
            let mut hi = self.frames.len();
            while lo + 1 < hi {
                let mid = (lo + hi) / 2;
                if self.frame_offsets[mid] <= t {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            lo.min(last)
        } else {
            let duration = self.frame_duration.max(f32::EPSILON);
            let idx = (time.max(0.0) / duration).floor() as usize;
            idx.min(self.frames.len() - 1)
        }
    }
}

impl Resource for AnimationClip2D {}
impl Asset for AnimationClip2D {}

impl Default for AnimationClip2D {
    fn default() -> Self {
        Self {
            frames: Vec::new(),
            frame_duration: 1.0 / 12.0, // 12fps as a sensible default
            frame_offsets: Vec::new(),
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
    pub key: String,
    #[serde(default)]
    pub sprites: Vec<StoredAtlasEntry>,
    #[serde(default)]
    pub filter_mode: FilterMode,
    #[serde(default)]
    pub alpha_mode: AlphaMode,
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

/// On-disk representation of a [`AnimationClip2D`]. Frames reference
/// `Sprite` assets by id.
///
/// `frame_durations`, when `Some`, holds per-frame durations in seconds and
/// takes precedence over the scalar `frame_duration`. The loader converts it
/// into the runtime's cumulative `frame_offsets` representation. When `None`,
/// playback uses the uniform `frame_duration`. This shape mirrors how
/// authoring tools (e.g. Aseprite) expose timing — per-frame in the file,
/// SoA in the runtime.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredAnimationClip2D {
    pub frames: Vec<AssetId>,
    #[serde(default = "default_frame_duration")]
    pub frame_duration: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_durations: Option<Vec<f32>>,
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
    fn texture_atlas_default_is_empty() {
        let a = TextureAtlas::default();
        #[cfg(feature = "render")]
        assert!(a.texture.is_none());
        #[cfg(feature = "render")]
        assert!(a.gpu_texture.is_none());
        assert!(a.sprites.is_empty());
        assert!(a.sprites_by_name.is_empty());
        assert_eq!(a.width, 0);
        assert_eq!(a.height, 0);
        assert_eq!(a.filter_mode, FilterMode::Linear);
        assert_eq!(a.alpha_mode, AlphaMode::Premultiplied);
        assert_eq!(a.key, "");
    }

    #[cfg(feature = "render")]
    #[test]
    fn texture_atlas_has_handle_typed_texture() {
        let atlas = TextureAtlas {
            texture: Some(Handle::<Image>::new(AssetId::new())),
            ..Default::default()
        };
        assert!(atlas.texture.is_some());
    }

    #[test]
    fn texture_atlas_sprite_lookup_by_name() {
        let mut a = TextureAtlas {
            key: "char".to_string(),
            ..Default::default()
        };
        a.sprites.push(AtlasSpriteEntry {
            name: "idle0".to_string(),
            sprite_id: AssetId::new(),
            rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
            pivot: Vec2::splat(0.5),
        });
        a.sprites_by_name.insert("idle0".to_string(), 0);

        let entry = a.sprite("idle0").expect("entry by name");
        assert_eq!(entry.name, "idle0");
        assert!(a.sprite("missing").is_none());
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
            key: "char".to_string(),
            sprites: vec![StoredAtlasEntry {
                name: "frame_0".to_string(),
                sprite_id,
                rect: Rect2::new(Vec2::ZERO, Vec2::new(32.0, 32.0)),
                pivot: [0.5, 0.5],
            }],
            filter_mode: FilterMode::Nearest,
            alpha_mode: AlphaMode::Straight,
        };
        let toml = toml::to_string(&stored).expect("serialize");
        let parsed: StoredTextureAtlas = toml::from_str(&toml).expect("deserialize");
        assert_eq!(parsed.texture, stored.texture);
        assert_eq!(parsed.key, "char");
        assert_eq!(parsed.sprites.len(), 1);
        assert_eq!(parsed.sprites[0].name, "frame_0");
        assert_eq!(parsed.sprites[0].sprite_id, sprite_id);
        assert_eq!(parsed.filter_mode, FilterMode::Nearest);
        assert_eq!(parsed.alpha_mode, AlphaMode::Straight);
    }

    #[test]
    fn stored_animation_clip2d_toml_round_trip() {
        let frame_a = AssetId::new();
        let frame_b = AssetId::new();
        let stored = StoredAnimationClip2D {
            frames: vec![frame_a, frame_b],
            frame_duration: 0.125,
            frame_durations: None,
            loop_mode: LoopMode::Loop,
            direction: PlaybackDirection::PingPong,
        };
        let toml = toml::to_string(&stored).expect("serialize");
        let parsed: StoredAnimationClip2D = toml::from_str(&toml).expect("deserialize");
        assert_eq!(parsed.frames, vec![frame_a, frame_b]);
        assert_eq!(parsed.frame_duration, 0.125);
        assert!(parsed.frame_durations.is_none());
        assert_eq!(parsed.direction, PlaybackDirection::PingPong);
    }

    #[test]
    fn stored_animation_clip2d_toml_round_trip_with_frame_durations() {
        let frames = vec![AssetId::new(), AssetId::new(), AssetId::new()];
        let stored = StoredAnimationClip2D {
            frames: frames.clone(),
            frame_duration: 0.1,
            frame_durations: Some(vec![0.1, 0.2, 0.05]),
            loop_mode: LoopMode::Loop,
            direction: PlaybackDirection::Forward,
        };
        let toml = toml::to_string(&stored).expect("serialize");
        let parsed: StoredAnimationClip2D = toml::from_str(&toml).expect("deserialize");
        assert_eq!(parsed.frames, frames);
        assert_eq!(parsed.frame_durations, Some(vec![0.1, 0.2, 0.05]));
    }

    #[test]
    fn uniform_animation_samples_via_frame_duration() {
        let anim = AnimationClip2D {
            frames: vec![
                Handle::<Sprite>::new(AssetId::new()),
                Handle::<Sprite>::new(AssetId::new()),
                Handle::<Sprite>::new(AssetId::new()),
            ],
            frame_duration: 0.25,
            frame_offsets: Vec::new(),
            loop_mode: LoopMode::Loop,
            direction: PlaybackDirection::Forward,
        };
        assert!((anim.total_duration() - 0.75).abs() < 1e-6);
        assert_eq!(anim.frame_at(0.0), 0);
        assert_eq!(anim.frame_at(0.20), 0);
        assert_eq!(anim.frame_at(0.30), 1);
        assert_eq!(anim.frame_at(0.50), 2);
        // Clamps to last frame; caller is expected to wrap with LoopMode.
        assert_eq!(anim.frame_at(2.0), 2);
    }

    #[test]
    fn variable_animation_samples_via_frame_offsets() {
        let anim = AnimationClip2D {
            frames: vec![
                Handle::<Sprite>::new(AssetId::new()),
                Handle::<Sprite>::new(AssetId::new()),
                Handle::<Sprite>::new(AssetId::new()),
            ],
            frame_duration: 0.0,
            // 0.1s, 0.5s, 0.1s — total 0.7s
            frame_offsets: vec![0.0, 0.1, 0.6, 0.7],
            loop_mode: LoopMode::Loop,
            direction: PlaybackDirection::Forward,
        };
        assert!((anim.total_duration() - 0.7).abs() < 1e-6);
        assert_eq!(anim.frame_at(0.0), 0);
        assert_eq!(anim.frame_at(0.05), 0);
        assert_eq!(anim.frame_at(0.1), 1);
        assert_eq!(anim.frame_at(0.55), 1);
        assert_eq!(anim.frame_at(0.6), 2);
        assert_eq!(anim.frame_at(0.69), 2);
        // Past end clamps to last frame.
        assert_eq!(anim.frame_at(1.0), 2);
    }

    #[test]
    fn empty_animation_frame_at_returns_zero() {
        let anim = AnimationClip2D::default();
        assert_eq!(anim.frame_at(0.0), 0);
        assert_eq!(anim.frame_at(1.0), 0);
    }
}
