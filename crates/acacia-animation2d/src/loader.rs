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

use crate::clip::{SpriteAnimationClip, StoredSpriteAnimationClip};
use acacia_animation_core::{FrameOffsetsError, build_frame_offsets};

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
        let frame_offsets = build_frame_offsets(&stored.frame_durations, stored.repeat_count, stored.direction)
            .map_err(|err| match err {
                FrameOffsetsError::InvalidDuration { .. } => AssetError::Deserialize(
                    "SpriteAnimationClip frame durations must be finite and greater than zero".to_string(),
                ),
                FrameOffsetsError::Overflow => {
                    AssetError::Deserialize("SpriteAnimationClip playback duration must be finite".to_string())
                }
            })?;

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
