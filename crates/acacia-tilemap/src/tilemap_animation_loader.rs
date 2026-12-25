use acacia_animation_core::PlaybackDirection;
use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use serde::{Deserialize, Serialize};

use crate::TileData2D;
use crate::tilemap_animation::{TilemapAnimationClip, TilemapAnimationFrame};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTilemapAnimationFrame {
    pub tile_data: AssetId,
    pub duration: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTilemapAnimationClip {
    pub frames: Vec<StoredTilemapAnimationFrame>,
    pub repeat_count: u32,
    pub direction: PlaybackDirection,
}

pub struct TilemapAnimationClipLoader;

impl AssetLoader for TilemapAnimationClipLoader {
    type Asset = TilemapAnimationClip;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<TilemapAnimationClip, AssetError> {
        let value =
            acacia_binary::binary_value::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let stored: StoredTilemapAnimationClip =
            acacia_binary::from_value(value).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let mut frames = Vec::with_capacity(stored.frames.len());
        let mut frame_durations = Vec::with_capacity(stored.frames.len());
        for frame in stored.frames {
            ctx.add_dependency(frame.tile_data);
            frames.push(TilemapAnimationFrame::new(Handle::<TileData2D>::new(frame.tile_data)));
            frame_durations.push(frame.duration);
        }
        TilemapAnimationClip::build(frames, frame_durations, stored.repeat_count, stored.direction)
            .map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[cfg(test)]
#[path = "tests/tilemap_animation_loader/mod.rs"]
mod tests;
