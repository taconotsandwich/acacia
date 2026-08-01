//! Loader bridging on-disk `StoredAnimationClip2D` records and the runtime
//! [`AnimationClip2D`].
//!
//! Same pattern as `acacia-render2d`'s sprite loaders: deserialize the stored
//! form, resolve every `AssetId` field through `LoadContext::add_dependency`,
//! and wrap each id in a typed [`Handle<T>`]. The registered extension
//! (`sprite-anim`) is the *cache* extension for binary records written by the
//! importer pipeline, not a source file an artist edits.

use acacia_core::AssetId;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::Handle;
use acacia_render2d::atlas_loader::decode_stored;
use acacia_render2d::sprite_asset::Sprite;

use crate::clip::{
    playback_cycle_duration, playback_repeat_duration, AnimationClip2D, StoredAnimationClip2D,
};

fn parse_sprite_handle(id: AssetId, ctx: &mut LoadContext) -> Handle<Sprite> {
    ctx.add_dependency(id);
    Handle::<Sprite>::new(id)
}

/// Loads binary `.sprite-anim` cache records into [`AnimationClip2D`].
pub struct AnimationClip2DLoader;

impl AssetLoader for AnimationClip2DLoader {
    type Asset = AnimationClip2D;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AnimationClip2D, AssetError> {
        let stored: StoredAnimationClip2D = decode_stored(bytes)?;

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
        &["sprite-anim"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::PlaybackDirection;
    use acacia_loader::server::AssetServer;

    fn load_stored<T: serde::Serialize>(stored: &T) -> Vec<u8> {
        let value = acacia_binary::to_value(stored).expect("serialize stored");
        acacia_binary::binary_value::encode(&value)
    }

    #[test]
    fn animation_clip2d_loader_resolves_handles_and_records_dependencies() {
        let frame_a = AssetId::new();
        let frame_b = AssetId::new();
        let stored = StoredAnimationClip2D {
            frames: vec![frame_a, frame_b],
            frame_durations: vec![0.125, 0.125],
            repeat_count: 0,
            direction: PlaybackDirection::Forward,
        };
        let bytes = load_stored(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let anim = AnimationClip2DLoader
            .load(&bytes, &mut ctx)
            .expect("load sprite animation");
        assert_eq!(anim.frames.len(), 2);
        assert_eq!(anim.frames[0].id(), frame_a);
        assert_eq!(anim.frames[1].id(), frame_b);
        assert!(ctx.dependencies.contains(&frame_a));
        assert!(ctx.dependencies.contains(&frame_b));
        assert_eq!(anim.frame_offsets, vec![0.0, 0.125, 0.25]);
        assert_eq!(anim.repeat_count, 0);
    }

    #[test]
    fn animation_clip2d_loader_converts_frame_durations_to_offsets() {
        let frame_a = AssetId::new();
        let frame_b = AssetId::new();
        let frame_c = AssetId::new();
        let stored = StoredAnimationClip2D {
            frames: vec![frame_a, frame_b, frame_c],
            frame_durations: vec![0.1, 0.2, 0.05],
            repeat_count: 3,
            direction: PlaybackDirection::Forward,
        };
        let bytes = load_stored(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let anim = AnimationClip2DLoader
            .load(&bytes, &mut ctx)
            .expect("load sprite animation");

        // Cumulative offsets: 0.0, 0.1, 0.3, 0.35 (last entry = total duration).
        let expected: [f32; 4] = [0.0, 0.1, 0.3, 0.35];
        assert_eq!(anim.frame_offsets.len(), expected.len());
        for (got, want) in anim.frame_offsets.iter().zip(expected.iter()) {
            assert!(
                (got - want).abs() < 1e-5,
                "frame_offsets mismatch: got {got}, want {want}",
            );
        }
        assert!((anim.traversal_duration() - 0.35).abs() < 1e-5);
        assert!((anim.playback_duration().expect("finite") - 1.05).abs() < 1e-5);
        // frame_at honors the variable durations.
        assert_eq!(anim.frame_at(0.05), 0);
        assert_eq!(anim.frame_at(0.15), 1);
        assert_eq!(anim.frame_at(0.31), 2);
    }

    #[test]
    fn animation_clip2d_loader_rejects_mismatched_frame_durations() {
        let frame_a = AssetId::new();
        let frame_b = AssetId::new();
        let stored = StoredAnimationClip2D {
            frames: vec![frame_a, frame_b],
            frame_durations: vec![0.1, 0.2, 0.3],
            repeat_count: 0,
            direction: PlaybackDirection::Forward,
        };
        let bytes = load_stored(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let err = AnimationClip2DLoader
            .load(&bytes, &mut ctx)
            .expect_err("mismatched timing must fail");
        assert!(err.to_string().contains("2 frames but 3 frame durations"));
    }

    #[test]
    fn animation_clip2d_loader_rejects_text_payload() {
        let frame_a = AssetId::new();
        let frame_b = AssetId::new();
        let schema_less_toml = format!(
            "frames = [\"{frame_a}\", \"{frame_b}\"]\n\
             frame_durations = [0.125, 0.125]\n\
             repeat_count = 0\n\
             direction = \"forward\"\n",
        );

        let mut ctx = LoadContext::new(AssetId::new());
        AnimationClip2DLoader
            .load(schema_less_toml.as_bytes(), &mut ctx)
            .expect_err("text payload must be rejected");
    }

    #[test]
    fn animation_clip2d_loader_preserves_ping_pong_reverse_and_repeat_count() {
        let frame = AssetId::new();
        let stored = StoredAnimationClip2D {
            frames: vec![frame],
            frame_durations: vec![0.1],
            repeat_count: 7,
            direction: PlaybackDirection::PingPongReverse,
        };
        let payload = load_stored(&stored);
        let mut ctx = LoadContext::new(AssetId::new());
        let animation = AnimationClip2DLoader
            .load(&payload, &mut ctx)
            .expect("canonical animation payload");
        assert_eq!(animation.repeat_count, 7);
        assert_eq!(animation.direction, PlaybackDirection::PingPongReverse);
        assert!((animation.playback_duration().expect("finite") - 0.7).abs() < 1e-6);
    }

    #[test]
    fn animation_clip2d_loader_rejects_nonfinite_authored_repeat_duration() {
        let stored = StoredAnimationClip2D {
            frames: vec![AssetId::new(), AssetId::new()],
            frame_durations: vec![f32::MAX / 4.0, f32::MAX / 4.0],
            repeat_count: 3,
            direction: PlaybackDirection::Forward,
        };
        let payload = load_stored(&stored);
        let mut ctx = LoadContext::new(AssetId::new());
        let error = AnimationClip2DLoader
            .load(&payload, &mut ctx)
            .expect_err("nonfinite authored repeat duration must fail");
        assert!(error
            .to_string()
            .contains("playback duration must be finite"));
    }

    #[test]
    fn asset_server_accepts_animation_loader_registration() {
        let mut server = AssetServer::new();
        server.register_loader(AnimationClip2DLoader);
        let _ = server;
    }
}
