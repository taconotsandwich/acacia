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

/// Playback direction for a sprite animation.
///
/// Ping-pong directions reach the far endpoint and then return without
/// replaying that turning frame. Each authored repeat is one traversal, so
/// successive ping-pong repeats alternate direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackDirection {
    /// Frames `[0..N)` in order.
    #[default]
    Forward,
    /// First traversal is forward; each subsequent traversal reverses.
    PingPong,
    /// Frames `[N-1..=0]` per cycle.
    Reverse,
    /// First traversal is reverse; each subsequent traversal reverses.
    PingPongReverse,
}

/// Resolve a variable-duration frame sequence at absolute playback `time`.
/// `frame_offsets` contains one start offset per frame plus the traversal end.
/// `repeat_count == 0` means indefinite playback; positive counts clamp to the
/// endpoint reached by the final authored traversal.
pub fn playback_frame_at(
    time: f32,
    frame_offsets: &[f32],
    repeat_count: u32,
    direction: PlaybackDirection,
) -> Option<usize> {
    let timing = validate_frame_offsets(frame_offsets)?;
    if !time.is_finite() {
        return None;
    }
    let cycle_duration = playback_cycle_duration(frame_offsets, direction)?;
    let cycle_time = if repeat_count == 0 {
        time.rem_euclid(cycle_duration)
    } else {
        let playback_duration = playback_repeat_duration(frame_offsets, repeat_count, direction)?;
        if time >= playback_duration {
            return Some(final_frame_index(
                timing.frame_count,
                repeat_count,
                direction,
            ));
        }
        time.max(0.0).rem_euclid(cycle_duration)
    };
    if timing.frame_count == 1 {
        return Some(0);
    }
    let sample_time = match direction {
        PlaybackDirection::Forward => cycle_time,
        PlaybackDirection::Reverse => preceding_time(timing.traversal_duration - cycle_time),
        PlaybackDirection::PingPong if cycle_time < timing.traversal_duration => cycle_time,
        PlaybackDirection::PingPong => {
            let reverse_time = cycle_time - timing.traversal_duration;
            preceding_time(frame_offsets[timing.frame_count - 1] - reverse_time)
        }
        PlaybackDirection::PingPongReverse if cycle_time < timing.traversal_duration => {
            preceding_time(timing.traversal_duration - cycle_time)
        }
        PlaybackDirection::PingPongReverse => {
            frame_offsets[1] + (cycle_time - timing.traversal_duration)
        }
    };
    Some(frame_index_at(frame_offsets, sample_time))
}

/// Shortest repeating duration for indefinite playback.
///
/// Ping-pong playback includes each endpoint once per continuous loop.
pub fn playback_cycle_duration(frame_offsets: &[f32], direction: PlaybackDirection) -> Option<f32> {
    let timing = validate_frame_offsets(frame_offsets)?;
    let duration = match direction {
        PlaybackDirection::Forward | PlaybackDirection::Reverse => timing.traversal_duration,
        PlaybackDirection::PingPong | PlaybackDirection::PingPongReverse
            if timing.frame_count > 1 =>
        {
            timing.traversal_duration + (frame_offsets[timing.frame_count - 1] - frame_offsets[1])
        }
        PlaybackDirection::PingPong | PlaybackDirection::PingPongReverse => {
            timing.traversal_duration
        }
    };
    (duration.is_finite() && duration > 0.0).then_some(duration)
}

/// Total duration of a positive authored repeat count.
///
/// A ping-pong repeat is one directional traversal. `repeat_count == 0` is
/// indefinite and therefore has no finite duration.
pub fn playback_repeat_duration(
    frame_offsets: &[f32],
    repeat_count: u32,
    direction: PlaybackDirection,
) -> Option<f32> {
    if repeat_count == 0 {
        return None;
    }
    let timing = validate_frame_offsets(frame_offsets)?;
    let duration = match direction {
        PlaybackDirection::Forward | PlaybackDirection::Reverse => {
            timing.traversal_duration * repeat_count as f32
        }
        PlaybackDirection::PingPong | PlaybackDirection::PingPongReverse
            if timing.frame_count == 1 =>
        {
            timing.traversal_duration * repeat_count as f32
        }
        PlaybackDirection::PingPong | PlaybackDirection::PingPongReverse => {
            let complete_cycles = repeat_count / 2;
            let tail_duration = if repeat_count % 2 == 1 {
                timing.traversal_duration
            } else if direction == PlaybackDirection::PingPong {
                timing.first_frame_duration
            } else {
                timing.last_frame_duration
            };
            playback_cycle_duration(frame_offsets, direction)? * complete_cycles as f32
                + tail_duration
        }
    };
    (duration.is_finite() && duration > 0.0).then_some(duration)
}

struct FrameTiming {
    frame_count: usize,
    traversal_duration: f32,
    first_frame_duration: f32,
    last_frame_duration: f32,
}

fn validate_frame_offsets(frame_offsets: &[f32]) -> Option<FrameTiming> {
    let frame_count = frame_offsets.len().checked_sub(1)?;
    if frame_count == 0 || frame_offsets.first().copied()? != 0.0 {
        return None;
    }
    for offsets in frame_offsets.windows(2) {
        if !offsets[0].is_finite() || !offsets[1].is_finite() || offsets[1] <= offsets[0] {
            return None;
        }
    }
    let traversal_duration = *frame_offsets.last()?;
    Some(FrameTiming {
        frame_count,
        traversal_duration,
        first_frame_duration: frame_offsets[1],
        last_frame_duration: traversal_duration - frame_offsets[frame_count - 1],
    })
}

fn final_frame_index(frame_count: usize, repeat_count: u32, direction: PlaybackDirection) -> usize {
    let last = frame_count - 1;
    match direction {
        PlaybackDirection::Forward => last,
        PlaybackDirection::Reverse => 0,
        PlaybackDirection::PingPong if repeat_count % 2 == 1 => last,
        PlaybackDirection::PingPong => 0,
        PlaybackDirection::PingPongReverse if repeat_count % 2 == 1 => 0,
        PlaybackDirection::PingPongReverse => last,
    }
}

fn frame_index_at(frame_offsets: &[f32], sample_time: f32) -> usize {
    let frame_count = frame_offsets.len() - 1;
    let mut lo = 0usize;
    let mut hi = frame_count;
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if frame_offsets[mid] <= sample_time {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo.min(frame_count - 1)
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
/// `frame_offsets` contains one cumulative start time per frame plus the
/// traversal end. `repeat_count` is the authored number of traversals (`0`
/// means indefinitely); ping-pong traversals alternate direction.
#[derive(Debug, Clone)]
pub struct AnimationClip2D {
    pub frames: Vec<Handle<Sprite>>,
    /// Cumulative frame start times followed by the traversal end. Its length
    /// is always `frames.len() + 1`.
    pub frame_offsets: Vec<f32>,
    /// Number of authored traversals. `0` means indefinite playback.
    pub repeat_count: u32,
    pub direction: PlaybackDirection,
}

impl AnimationClip2D {
    /// Duration of one complete traversal of the authored frame range.
    pub fn traversal_duration(&self) -> f32 {
        if self.frame_offsets.len() != self.frames.len() + 1 {
            return 0.0;
        }
        validate_frame_offsets(&self.frame_offsets)
            .map(|timing| timing.traversal_duration)
            .unwrap_or(0.0)
    }

    /// Total duration for finite playback. Indefinite clips return `None`.
    pub fn playback_duration(&self) -> Option<f32> {
        if self.frame_offsets.len() != self.frames.len() + 1 {
            return None;
        }
        playback_repeat_duration(&self.frame_offsets, self.repeat_count, self.direction)
    }

    /// Shortest repeating duration for indefinite playback.
    pub fn cycle_duration(&self) -> f32 {
        if self.frame_offsets.len() != self.frames.len() + 1 {
            return 0.0;
        }
        playback_cycle_duration(&self.frame_offsets, self.direction).unwrap_or(0.0)
    }

    /// Frame index at absolute playback `time`, including traversal direction
    /// and repeat-count semantics. Finite playback clamps to its first or final
    /// frame; indefinite playback wraps. Returns `0` when there are no frames.
    pub fn frame_at(&self, time: f32) -> usize {
        if self.frames.is_empty() {
            return 0;
        }
        if self.frame_offsets.len() != self.frames.len() + 1 {
            return 0;
        }
        playback_frame_at(time, &self.frame_offsets, self.repeat_count, self.direction).unwrap_or(0)
    }
}

fn preceding_time(value: f32) -> f32 {
    if value <= 0.0 {
        0.0
    } else {
        f32::from_bits(value.to_bits() - 1)
    }
}

impl Resource for AnimationClip2D {}
impl Asset for AnimationClip2D {}

impl Default for AnimationClip2D {
    fn default() -> Self {
        Self {
            frames: Vec::new(),
            frame_offsets: vec![0.0],
            repeat_count: 0,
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

/// Sole on-disk representation of an [`AnimationClip2D`]. Frames reference
/// `Sprite` assets by id and carry one explicit duration each.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredAnimationClip2D {
    pub frames: Vec<AssetId>,
    pub frame_durations: Vec<f32>,
    pub repeat_count: u32,
    pub direction: PlaybackDirection,
}

#[cfg(test)]
#[path = "sprite_asset_tests.rs"]
mod tests;
