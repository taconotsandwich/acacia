//! Loader bridging on-disk `StoredAnimationClip2D` records and the runtime
//! [`AnimationClip2D`].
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

use crate::PlaybackDirection;
use crate::clip::{
    AnimationClip2D, StoredAnimationClip2D, playback_cycle_duration, playback_repeat_duration,
};

const LEGACY_ANIMATION_CLIP_2D_SCHEMA: u32 = 1;

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct LegacyStoredAnimationClip2D {
    schema: u32,
    frames: Vec<AssetId>,
    frame_durations: Vec<f32>,
    loop_mode: LegacyLoopMode,
    direction: PlaybackDirection,
}

#[derive(serde::Serialize, serde::Deserialize)]
enum LegacyLoopMode {
    Once,
    Loop,
    PingPong,
}

fn parse_sprite_handle(id: AssetId, ctx: &mut LoadContext) -> Handle<Sprite> {
    ctx.add_dependency(id);
    Handle::<Sprite>::new(id)
}

fn decode_animation_clip(bytes: &[u8]) -> Result<StoredAnimationClip2D, AssetError> {
    match decode_stored(bytes) {
        Ok(stored) => Ok(stored),
        Err(canonical_error) => {
            let legacy: LegacyStoredAnimationClip2D =
                decode_stored(bytes).map_err(|_| canonical_error)?;
            if legacy.schema != LEGACY_ANIMATION_CLIP_2D_SCHEMA {
                return Err(AssetError::Deserialize(format!(
                    "unsupported legacy AnimationClip2D schema {}; expected v1",
                    legacy.schema
                )));
            }
            let (repeat_count, direction) = match legacy.loop_mode {
                LegacyLoopMode::Once => (1, legacy.direction),
                LegacyLoopMode::Loop => (0, legacy.direction),
                LegacyLoopMode::PingPong => (
                    0,
                    match legacy.direction {
                        PlaybackDirection::Forward | PlaybackDirection::PingPong => {
                            PlaybackDirection::PingPong
                        }
                        PlaybackDirection::Reverse | PlaybackDirection::PingPongReverse => {
                            PlaybackDirection::PingPongReverse
                        }
                    },
                ),
            };
            Ok(StoredAnimationClip2D {
                frames: legacy.frames,
                frame_durations: legacy.frame_durations,
                repeat_count,
                direction,
            })
        }
    }
}

/// Loads baked binary `.acaciadata` records into [`AnimationClip2D`].
pub struct AnimationClipLoader2D;

impl AssetLoader for AnimationClipLoader2D {
    type Asset = AnimationClip2D;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AnimationClip2D, AssetError> {
        let stored = decode_animation_clip(bytes)?;

        if stored.frame_durations.len() != stored.frames.len() {
            return Err(AssetError::Deserialize(format!(
                "AnimationClip2D has {} frames but {} frame durations",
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
                "AnimationClip2D frame durations must be finite and greater than zero".to_string(),
            ));
        }

        let mut frame_offsets = Vec::with_capacity(stored.frame_durations.len() + 1);
        frame_offsets.push(0.0);
        let mut elapsed = 0.0;
        for duration in &stored.frame_durations {
            elapsed += duration;
            if !elapsed.is_finite() {
                return Err(AssetError::Deserialize(
                    "AnimationClip2D traversal duration must be finite".to_string(),
                ));
            }
            frame_offsets.push(elapsed);
        }
        if !stored.frames.is_empty() {
            playback_cycle_duration(&frame_offsets, stored.direction).ok_or_else(|| {
                AssetError::Deserialize(
                    "AnimationClip2D playback duration must be finite".to_string(),
                )
            })?;
            if stored.repeat_count != 0
                && playback_repeat_duration(&frame_offsets, stored.repeat_count, stored.direction)
                    .is_none()
            {
                return Err(AssetError::Deserialize(
                    "AnimationClip2D playback duration must be finite".to_string(),
                ));
            }
        }

        let frames: Vec<Handle<Sprite>> = stored
            .frames
            .into_iter()
            .map(|id| parse_sprite_handle(id, ctx))
            .collect();

        Ok(AnimationClip2D {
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
