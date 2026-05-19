//! Asset type definitions: `Sprite`, `TextureAtlas`, `SpriteAnimation`.
//!
//! Foundation defines the data shapes. The sprite-sheet importer
//! (`2d/sprite-import`) populates `TextureAtlas` with packed sprites and emits
//! `Sprite` + `SpriteAnimation` metadata; the sprite renderer (`2d/sprite`)
//! consumes them.
//!
//! These types contain `Handle<T>` fields and follow the same pattern as
//! `LitMaterial` (in `acacia-material`): no `serde` derive — runtime
//! representations, not on-disk. The importer/loader bridges binary persistence
//! and runtime handles.

use std::collections::HashMap;

use acacia_core::{Asset, Resource};
use acacia_gpu::TextureHandle;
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
///
/// `rect` is **not stable** across importer re-runs (the packer may move
/// regions). Only `(atlas.key, sprite_name)` is stable — the importer
/// guarantees `AssetId` stability per name. Serialized scene references must
/// resolve via name, not by stashing a rect.
#[derive(Debug, Clone)]
pub struct Sprite {
    pub atlas: Handle<TextureAtlas>,
    pub rect: Rect2,
    pub pivot: Vec2,
    pub pixels_per_unit: f32,
}

impl Resource for Sprite {}
impl Asset for Sprite {}

/// Sampling filter mode baked per-atlas by the importer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum FilterMode {
    /// Bilinear filtering. Default for general 2D content.
    #[default]
    Linear,
    /// Nearest-neighbor filtering. Default for pixel-art content.
    Nearest,
}

/// Alpha encoding baked per-atlas by the importer. Selects the blend state
/// used by the sprite render feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum AlphaMode {
    /// Premultiplied RGB. Blend = `(One, OneMinusSrcAlpha)`. Default.
    #[default]
    Premultiplied,
    /// Straight (un-multiplied) RGB. Blend = `(SrcAlpha, OneMinusSrcAlpha)`.
    Straight,
}

/// Packed texture atlas — a GPU texture holding multiple sprite rects.
///
/// The importer fills in per-sprite rects, the GPU texture handle, the
/// `key` (stable across re-imports), and the `filter_mode` / `alpha_mode`
/// values baked into the asset header.
#[derive(Debug, Clone, Default)]
pub struct TextureAtlas {
    /// Stable identity across re-imports. The importer guarantees the same
    /// `key` resolves to the same `AssetId(TextureAtlas)`.
    pub key: String,
    /// GPU texture handle. `None` until the importer + GPU upload have
    /// completed; rendering checks this each frame.
    pub texture: Option<TextureHandle>,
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
/// `loop_mode` controls what happens when playback reaches the end.
#[derive(Debug, Clone)]
pub struct SpriteAnimation {
    pub frames: Vec<Handle<Sprite>>,
    /// Per-frame duration in seconds. Used when `frame_offsets` is empty.
    pub frame_duration: f32,
    /// Optional cumulative start times for variable-duration playback. When
    /// non-empty, `frame_offsets[i]` is the start of frame `i` and
    /// `frame_offsets[frames.len()]` is the total clip duration. Otherwise
    /// playback uses `frame_duration` uniformly.
    pub frame_offsets: Vec<f32>,
    pub loop_mode: LoopMode,
}

impl SpriteAnimation {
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
            // Binary search: find the last offset <= time.
            // `frame_offsets[i] <= time < frame_offsets[i + 1]` => frame `i`.
            let last = self.frames.len() - 1;
            let t = time.max(0.0);
            // Iterative search; the SoA length is `frames + 1`.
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

impl Resource for SpriteAnimation {}
impl Asset for SpriteAnimation {}

impl Default for SpriteAnimation {
    fn default() -> Self {
        Self {
            frames: Vec::new(),
            frame_duration: 1.0 / 12.0, // 12fps as a sensible default
            frame_offsets: Vec::new(),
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
        assert!(a.texture.is_none());
        assert!(a.sprites.is_empty());
        assert!(a.sprites_by_name.is_empty());
        assert_eq!(a.width, 0);
        assert_eq!(a.height, 0);
        assert_eq!(a.filter_mode, FilterMode::Linear);
        assert_eq!(a.alpha_mode, AlphaMode::Premultiplied);
        assert_eq!(a.key, "");
    }

    #[test]
    fn texture_atlas_sprite_lookup_by_name() {
        let mut a = TextureAtlas {
            key: "char".to_string(),
            ..Default::default()
        };
        a.sprites.push(AtlasSpriteEntry {
            name: "idle0".to_string(),
            rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
            pivot: Vec2::splat(0.5),
        });
        a.sprites_by_name.insert("idle0".to_string(), 0);

        let entry = a.sprite("idle0").expect("entry by name");
        assert_eq!(entry.name, "idle0");
        assert!(a.sprite("missing").is_none());
    }

    #[test]
    fn uniform_animation_samples_via_frame_duration() {
        let anim = SpriteAnimation {
            frames: vec![
                Handle::<Sprite>::new(acacia_core::AssetId::new()),
                Handle::<Sprite>::new(acacia_core::AssetId::new()),
                Handle::<Sprite>::new(acacia_core::AssetId::new()),
            ],
            frame_duration: 0.25,
            frame_offsets: Vec::new(),
            loop_mode: LoopMode::Loop,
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
        let anim = SpriteAnimation {
            frames: vec![
                Handle::<Sprite>::new(acacia_core::AssetId::new()),
                Handle::<Sprite>::new(acacia_core::AssetId::new()),
                Handle::<Sprite>::new(acacia_core::AssetId::new()),
            ],
            frame_duration: 0.0,
            // 0.1s, 0.5s, 0.1s — total 0.7s
            frame_offsets: vec![0.0, 0.1, 0.6, 0.7],
            loop_mode: LoopMode::Loop,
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
        let anim = SpriteAnimation::default();
        assert_eq!(anim.frame_at(0.0), 0);
        assert_eq!(anim.frame_at(1.0), 0);
    }
}
