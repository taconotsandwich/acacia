//! Loader bridging on-disk `StoredSpriteAnimationClip` records and the runtime
//! [`SpriteAnimationClip`].
//!
//! Same pattern as `acacia-render2d`'s sprite loaders: deserialize the stored
//! form, resolve every `AssetId` field through `LoadContext::add_dependency`,
//! and wrap each id in a typed [`Handle<T>`]. The loader registers the canonical
//! `acaciadata` extension and decodes baked binary records written by the
//! importer pipeline.

use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_render2d::atlas_loader::decode_stored;
use acacia_render2d::sprite_asset::Sprite;

use crate::clip::{
    SpriteAnimationClip, StoredSpriteAnimationClip, playback_cycle_duration,
    playback_repeat_duration,
};

fn parse_sprite_handle(id: AssetId, ctx: &mut LoadContext) -> Handle<Sprite> {
    ctx.add_dependency(id);
    Handle::<Sprite>::new(id)
}

/// Loads baked binary `.acaciadata` records into [`SpriteAnimationClip`].
pub struct SpriteAnimationClipLoader;

impl AssetLoader for SpriteAnimationClipLoader {
    type Asset = SpriteAnimationClip;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<SpriteAnimationClip, AssetError> {
        let stored: StoredSpriteAnimationClip = decode_stored(bytes)?;

        if stored.frame_durations.len() != stored.frames.len() {
            return Err(AssetError::Deserialize(format!(
                "SpriteAnimationClip has {} frames but {} frame durations",
                stored.frames.len(),
                stored.frame_durations.len()
            )));
        }
        if stored
            .frame_durations
            .iter()
            .any(|duration| !duration.is_finite() || *duration <= 0.0)
        {
            return Err(AssetError::Deserialize(
                "SpriteAnimationClip frame durations must be finite and greater than zero"
                    .to_string(),
            ));
        }

        let mut frame_offsets = Vec::with_capacity(stored.frame_durations.len() + 1);
        frame_offsets.push(0.0);
        let mut elapsed = 0.0;
        for duration in &stored.frame_durations {
            elapsed += duration;
            if !elapsed.is_finite() {
                return Err(AssetError::Deserialize(
                    "SpriteAnimationClip traversal duration must be finite".to_string(),
                ));
            }
            frame_offsets.push(elapsed);
        }
        if !stored.frames.is_empty() {
            playback_cycle_duration(&frame_offsets, stored.direction).ok_or_else(|| {
                AssetError::Deserialize(
                    "SpriteAnimationClip playback duration must be finite".to_string(),
                )
            })?;
            if stored.repeat_count != 0
                && playback_repeat_duration(&frame_offsets, stored.repeat_count, stored.direction)
                    .is_none()
            {
                return Err(AssetError::Deserialize(
                    "SpriteAnimationClip playback duration must be finite".to_string(),
                ));
            }
        }

        let frames: Vec<Handle<Sprite>> = stored
            .frames
            .into_iter()
            .map(|id| parse_sprite_handle(id, ctx))
            .collect();

        Ok(SpriteAnimationClip {
            frames,
            frame_offsets,
            repeat_count: stored.repeat_count,
            direction: stored.direction,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[cfg(test)]
#[path = "tests/loader/mod.rs"]
mod tests;
