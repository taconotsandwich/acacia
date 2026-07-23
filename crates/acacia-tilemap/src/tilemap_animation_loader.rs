use acacia_core::AssetId;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::Handle;
use acacia_render2d::PlaybackDirection;
use glam::UVec2;
use serde::{Deserialize, Serialize};

use crate::tilemap_animation::{TilemapAnimationClip, TilemapAnimationFrame};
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
pub struct StoredTilemapAnimationClip {
    pub frames: Vec<StoredTilemapAnimationFrame>,
    pub repeat_count: u32,
    pub direction: PlaybackDirection,
}

pub struct TilemapAnimationClipLoader;

impl AssetLoader for TilemapAnimationClipLoader {
    type Asset = TilemapAnimationClip;

    fn load(
        &self,
        bytes: &[u8],
        ctx: &mut LoadContext,
    ) -> Result<TilemapAnimationClip, AssetError> {
        let value = acacia_binary::binary_value::decode(bytes)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let stored: StoredTilemapAnimationClip = acacia_binary::from_value(value)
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
        TilemapAnimationClip::new(
            frames,
            frame_durations,
            stored.repeat_count,
            stored.direction,
        )
        .map_err(|error| AssetError::Deserialize(error.to_string()))
    }

    fn extensions(&self) -> &[&str] {
        &["tilemap-anim"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(stored: &StoredTilemapAnimationClip) -> Vec<u8> {
        let value = acacia_binary::to_value(stored).expect("serialize stored clip");
        acacia_binary::binary_value::encode(&value)
    }

    fn stored() -> StoredTilemapAnimationClip {
        StoredTilemapAnimationClip {
            frames: vec![
                StoredTilemapAnimationFrame {
                    tile_data: AssetId::new(),
                    width: 4,
                    height: 3,
                    duration: 0.1,
                },
                StoredTilemapAnimationFrame {
                    tile_data: AssetId::new(),
                    width: 8,
                    height: 2,
                    duration: 0.25,
                },
            ],
            repeat_count: 3,
            direction: PlaybackDirection::PingPongReverse,
        }
    }

    #[test]
    fn loader_preserves_order_sizes_durations_and_playback() {
        let stored = stored();
        let mut ctx = LoadContext::new(AssetId::new());
        let loaded = TilemapAnimationClipLoader
            .load(&encode(&stored), &mut ctx)
            .expect("load clip");

        assert_eq!(loaded.frames().len(), 2);
        assert_eq!(
            loaded.frames()[0].tile_data().id(),
            stored.frames[0].tile_data
        );
        assert_eq!(loaded.frames()[0].size(), UVec2::new(4, 3));
        assert_eq!(loaded.frame_offsets(), &[0.0, 0.1, 0.35]);
        assert_eq!(
            loaded.frames()[1].tile_data().id(),
            stored.frames[1].tile_data
        );
        assert_eq!(loaded.frames()[1].size(), UVec2::new(8, 2));
        assert_eq!(loaded.repeat_count(), 3);
        assert_eq!(loaded.direction(), PlaybackDirection::PingPongReverse);
        assert!((loaded.playback_duration().expect("finite") - 0.7).abs() < 1e-6);
        assert_eq!(loaded.frame_at(0.7), 0);
        assert_eq!(
            ctx.dependencies,
            vec![stored.frames[0].tile_data, stored.frames[1].tile_data]
        );
    }

    #[test]
    fn loader_rejects_text_and_invalid_duration() {
        let mut ctx = LoadContext::new(AssetId::new());
        assert!(TilemapAnimationClipLoader
            .load(b"frames = []", &mut ctx)
            .is_err());

        let mut invalid = stored();
        invalid.frames[0].duration = f32::NAN;
        assert!(TilemapAnimationClipLoader
            .load(&encode(&invalid), &mut LoadContext::new(AssetId::new()))
            .is_err());
    }

    #[test]
    fn stored_shape_rejects_missing_and_unknown_fields() {
        let frame = StoredTilemapAnimationFrame {
            tile_data: AssetId::new(),
            width: 1,
            height: 1,
            duration: 0.1,
        };
        let mut value = acacia_binary::to_value(&StoredTilemapAnimationClip {
            frames: vec![frame],
            repeat_count: 0,
            direction: PlaybackDirection::Forward,
        })
        .unwrap();
        let table = value.as_table_mut().unwrap();
        table.remove("repeat_count");
        assert!(acacia_binary::from_value::<StoredTilemapAnimationClip>(value).is_err());

        let mut value = acacia_binary::to_value(stored()).unwrap();
        value.as_table_mut().unwrap().insert(
            "schema".into(),
            acacia_binary::Value::String("other".into()),
        );
        assert!(acacia_binary::from_value::<StoredTilemapAnimationClip>(value).is_err());
    }

    #[test]
    fn loader_advertises_single_canonical_extension() {
        assert_eq!(TilemapAnimationClipLoader.extensions(), &["tilemap-anim"]);
    }
}
