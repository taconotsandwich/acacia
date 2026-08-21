use acacia_animation2d::PlaybackDirection;
use acacia_core::AssetId;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::Handle;
use glam::UVec2;
use serde::{Deserialize, Serialize};

use crate::tilemap_animation::{AnimationClip, TilemapAnimationFrame};
use crate::TileData;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTilemapAnimationFrame {
    pub tile_data: AssetId,
    pub width: u32,
    pub height: u32,
    pub duration: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredAnimationClip {
    pub frames: Vec<StoredTilemapAnimationFrame>,
    pub repeat_count: u32,
    pub direction: PlaybackDirection,
}

pub struct AnimationClipLoader;

impl AssetLoader for AnimationClipLoader {
    type Asset = AnimationClip;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AnimationClip, AssetError> {
        let value = acacia_binary::binary_value::decode(bytes)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let stored: StoredAnimationClip = acacia_binary::from_value(value)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let mut frames = Vec::with_capacity(stored.frames.len());
        let mut frame_durations = Vec::with_capacity(stored.frames.len());
        for frame in stored.frames {
            ctx.add_dependency(frame.tile_data);
            frames.push(TilemapAnimationFrame::new(
                Handle::<TileData>::new(frame.tile_data),
                UVec2::new(frame.width, frame.height),
            ));
            frame_durations.push(frame.duration);
        }
        AnimationClip::new(
            frames,
            frame_durations,
            stored.repeat_count,
            stored.direction,
        )
        .map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[cfg(test)]
#[path = "tests/tilemap_animation_loader/mod.rs"]
mod tests;
