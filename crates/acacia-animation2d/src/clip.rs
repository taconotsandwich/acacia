//! The authored sprite animation clip and its on-disk representation.
//!
//! `SpriteAnimationClip` holds `Handle<Sprite>` frames — runtime handles, not
//! on-disk data — following the same split as `acacia-render2d`'s sprite
//! assets: the `Stored*` sibling carries the serde shape the loader
//! deserialises, and the loader bridges ids into handles.

use acacia_animation_core::{
    ClipTiming, PlaybackDirection, playback_cycle_duration, playback_frame_at, playback_repeat_duration,
};
use acacia_core::{Asset, AssetId, Resource};
use acacia_loader::Handle;
use acacia_render2d::sprite_asset::Sprite;
use serde::{Deserialize, Serialize};

/// Frame-based sprite animation.
///
/// `frame_offsets` contains one cumulative start time per frame plus the
/// traversal end. `repeat_count` is the authored number of traversals (`0`
/// means indefinitely); ping-pong traversals alternate direction.
#[derive(Debug, Clone)]
pub struct SpriteAnimationClip {
    pub(crate) frames: Vec<Handle<Sprite>>,
    /// Cumulative frame start times followed by the traversal end. Its length
    /// is always `frames.len() + 1`.
    pub(crate) frame_offsets: Vec<f32>,
    /// Number of authored traversals. `0` means indefinite playback.
    pub(crate) repeat_count: u32,
    pub(crate) direction: PlaybackDirection,
}

impl SpriteAnimationClip {
    /// Duration of one complete traversal of the authored frame range.
    pub(crate) fn traversal_duration(&self) -> f32 {
        if self.frame_offsets.len() != self.frames.len() + 1 {
            return 0.0;
        }
        playback_cycle_duration(&self.frame_offsets, PlaybackDirection::Forward).unwrap_or(0.0)
    }

    /// Total duration for finite playback. Indefinite clips return `None`.
    pub fn playback_duration(&self) -> Option<f32> {
        if self.frame_offsets.len() != self.frames.len() + 1 {
            return None;
        }
        playback_repeat_duration(&self.frame_offsets, self.repeat_count, self.direction)
    }

    /// Shortest repeating duration for indefinite playback.
    pub(crate) fn cycle_duration(&self) -> f32 {
        if self.frame_offsets.len() != self.frames.len() + 1 {
            return 0.0;
        }
        playback_cycle_duration(&self.frame_offsets, self.direction).unwrap_or(0.0)
    }

    /// Frame index at absolute playback `time`, including traversal direction
    /// and repeat-count semantics. Finite playback clamps to its first or final
    /// frame; indefinite playback wraps. Returns `0` when there are no frames.
    pub(crate) fn frame_at(&self, time: f32) -> usize {
        if self.frames.is_empty() {
            return 0;
        }
        if self.frame_offsets.len() != self.frames.len() + 1 {
            return 0;
        }
        playback_frame_at(time, &self.frame_offsets, self.repeat_count, self.direction).unwrap_or(0)
    }

    /// Timing parameters used by [`ClipTiming::advance`] and [`ClipTiming::progress`].
    pub(crate) fn timing(&self) -> ClipTiming {
        ClipTiming {
            traversal_duration: self.traversal_duration(),
            cycle_duration: self.cycle_duration(),
            playback_duration: self.playback_duration(),
        }
    }
}

impl Resource for SpriteAnimationClip {}
impl Asset for SpriteAnimationClip {
    const TYPE_NAME: &'static str = "acacia.animation2d.spriteanimationclip";
}

impl Default for SpriteAnimationClip {
    fn default() -> Self {
        Self {
            frames: Vec::new(),
            frame_offsets: vec![0.0],
            repeat_count: 0,
            direction: PlaybackDirection::Forward,
        }
    }
}

/// Sole on-disk representation of a [`SpriteAnimationClip`]. Frames reference
/// `Sprite` assets by id and carry one explicit duration each.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredSpriteAnimationClip {
    pub frames: Vec<AssetId>,
    pub frame_durations: Vec<f32>,
    pub repeat_count: u32,
    pub direction: PlaybackDirection,
}

#[cfg(test)]
#[path = "tests/clip/mod.rs"]
mod tests;
