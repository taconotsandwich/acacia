//! Loaders that bridge on-disk `Stored*` value representations and the runtime
//! `Sprite`, `TextureAtlas`, `AnimationClip2D` types.
//!
//! The pattern mirrors `acacia-material`: deserialize the stored form,
//! resolve every `AssetId` field through `LoadContext::add_dependency`, and
//! wrap each id in a typed [`Handle<T>`] for the runtime struct.
//!
//! Loaders register the *cache* file extension (`sprite`, `atlas`,
//! `sprite-anim`) for binary records written by the importer pipeline, not
//! source files an artist edits.

use acacia_core::AssetId;
use acacia_image::Image;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::Handle;
use glam::{Vec2, Vec4};

use crate::atlas_loader::decode_stored;
use crate::sprite_asset::{
    playback_cycle_duration, playback_repeat_duration, AnimationClip2D, Sprite, SpriteMesh,
    StoredAnimationClip2D, StoredSprite, TextureAtlas,
};

fn parse_atlas_handle(id: AssetId, ctx: &mut LoadContext) -> Handle<TextureAtlas> {
    ctx.add_dependency(id);
    Handle::<TextureAtlas>::new(id)
}

fn parse_image_handle(id: AssetId, ctx: &mut LoadContext) -> Handle<Image> {
    ctx.add_dependency(id);
    Handle::<Image>::new(id)
}

fn parse_sprite_handle(id: AssetId, ctx: &mut LoadContext) -> Handle<Sprite> {
    ctx.add_dependency(id);
    Handle::<Sprite>::new(id)
}

fn parse_optional_image_handle(
    id: Option<AssetId>,
    ctx: &mut LoadContext,
) -> Option<Handle<Image>> {
    id.map(|id| parse_image_handle(id, ctx))
}

/// Loads binary `.sprite` cache records into [`Sprite`].
pub struct SpriteLoader;

impl AssetLoader for SpriteLoader {
    type Asset = Sprite;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Sprite, AssetError> {
        let stored: StoredSprite = decode_stored(bytes)?;

        let atlas = parse_atlas_handle(stored.atlas, ctx);
        let normal_map = parse_optional_image_handle(stored.normal_map, ctx);
        let mesh = stored.mesh.map(|m| SpriteMesh {
            vertices: m
                .vertices
                .into_iter()
                .map(|v| Vec2::new(v[0], v[1]))
                .collect(),
            uvs: m.uvs.into_iter().map(|v| Vec2::new(v[0], v[1])).collect(),
            indices: m.indices,
        });
        let physics_shape = stored.physics_shape.map(|loops| {
            loops
                .into_iter()
                .map(|loop_pts| {
                    loop_pts
                        .into_iter()
                        .map(|v| Vec2::new(v[0], v[1]))
                        .collect()
                })
                .collect()
        });
        let border = stored.border.map(|b| Vec4::new(b[0], b[1], b[2], b[3]));

        Ok(Sprite {
            atlas,
            rect: stored.rect,
            trim_rect: stored.trim_rect,
            pivot: Vec2::new(stored.pivot[0], stored.pivot[1]),
            pixels_per_unit: stored.pixels_per_unit,
            border,
            mesh,
            physics_shape,
            normal_map,
            color_space: stored.color_space,
            premultiplied: stored.premultiplied,
            filter: stored.filter,
            wrap: stored.wrap,
        })
    }

    fn extensions(&self) -> &[&str] {
        // `.sprite` is the cache file extension, not the source extension.
        &["sprite"]
    }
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
    use crate::rect2::Rect2;
    use acacia_loader::server::AssetServer;

    fn load_stored<T: serde::Serialize>(stored: &T) -> Vec<u8> {
        let value = acacia_binary::to_value(stored).expect("serialize stored");
        acacia_binary::binary_value::encode(&value)
    }

    #[test]
    fn sprite_loader_resolves_handle_and_records_dependency() {
        let atlas_id = AssetId::new();
        let stored = crate::sprite_asset::StoredSprite {
            atlas: atlas_id,
            rect: Rect2::new(Vec2::ZERO, Vec2::new(16.0, 16.0)),
            trim_rect: None,
            pivot: [0.5, 0.5],
            pixels_per_unit: 100.0,
            border: None,
            mesh: None,
            physics_shape: None,
            normal_map: None,
            color_space: crate::sprite_asset::ColorSpace::Srgb,
            premultiplied: true,
            filter: crate::sprite_asset::SpriteFilter::Nearest,
            wrap: crate::sprite_asset::SpriteWrap::Clamp,
        };
        let bytes = load_stored(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let sprite = SpriteLoader.load(&bytes, &mut ctx).expect("load sprite");
        assert_eq!(sprite.atlas.id(), atlas_id);
        assert_eq!(ctx.dependencies, vec![atlas_id]);
        assert_eq!(sprite.pivot, Vec2::new(0.5, 0.5));
        assert_eq!(sprite.pixels_per_unit, 100.0);
        assert!(sprite.normal_map.is_none());
    }

    #[test]
    fn sprite_loader_resolves_normal_map_dependency() {
        let atlas_id = AssetId::new();
        let normal_id = AssetId::new();
        let stored = crate::sprite_asset::StoredSprite {
            atlas: atlas_id,
            rect: Rect2::new(Vec2::ZERO, Vec2::new(16.0, 16.0)),
            trim_rect: None,
            pivot: [0.5, 0.5],
            pixels_per_unit: 100.0,
            border: None,
            mesh: None,
            physics_shape: None,
            normal_map: Some(normal_id),
            color_space: crate::sprite_asset::ColorSpace::Srgb,
            premultiplied: true,
            filter: crate::sprite_asset::SpriteFilter::Nearest,
            wrap: crate::sprite_asset::SpriteWrap::Clamp,
        };
        let bytes = load_stored(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let sprite = SpriteLoader.load(&bytes, &mut ctx).expect("load sprite");
        assert_eq!(sprite.atlas.id(), atlas_id);
        assert_eq!(sprite.normal_map.as_ref().map(Handle::id), Some(normal_id));
        assert!(ctx.dependencies.contains(&atlas_id));
        assert!(ctx.dependencies.contains(&normal_id));
    }

    #[test]
    fn animation_clip2d_loader_resolves_handles_and_records_dependencies() {
        let frame_a = AssetId::new();
        let frame_b = AssetId::new();
        let stored = crate::sprite_asset::StoredAnimationClip2D {
            frames: vec![frame_a, frame_b],
            frame_durations: vec![0.125, 0.125],
            repeat_count: 0,
            direction: crate::sprite_asset::PlaybackDirection::Forward,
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
        let stored = crate::sprite_asset::StoredAnimationClip2D {
            frames: vec![frame_a, frame_b, frame_c],
            frame_durations: vec![0.1, 0.2, 0.05],
            repeat_count: 3,
            direction: crate::sprite_asset::PlaybackDirection::Forward,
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
        let stored = crate::sprite_asset::StoredAnimationClip2D {
            frames: vec![frame_a, frame_b],
            frame_durations: vec![0.1, 0.2, 0.3],
            repeat_count: 0,
            direction: crate::sprite_asset::PlaybackDirection::Forward,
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
        let stored = crate::sprite_asset::StoredAnimationClip2D {
            frames: vec![frame],
            frame_durations: vec![0.1],
            repeat_count: 7,
            direction: crate::sprite_asset::PlaybackDirection::PingPongReverse,
        };
        let payload = load_stored(&stored);
        let mut ctx = LoadContext::new(AssetId::new());
        let animation = AnimationClip2DLoader
            .load(&payload, &mut ctx)
            .expect("canonical animation payload");
        assert_eq!(animation.repeat_count, 7);
        assert_eq!(
            animation.direction,
            crate::sprite_asset::PlaybackDirection::PingPongReverse
        );
        assert!((animation.playback_duration().expect("finite") - 0.7).abs() < 1e-6);
    }

    #[test]
    fn animation_clip2d_loader_rejects_nonfinite_authored_repeat_duration() {
        let stored = crate::sprite_asset::StoredAnimationClip2D {
            frames: vec![AssetId::new(), AssetId::new()],
            frame_durations: vec![f32::MAX / 4.0, f32::MAX / 4.0],
            repeat_count: 3,
            direction: crate::sprite_asset::PlaybackDirection::Forward,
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
    fn asset_server_accepts_sprite_loader_registration() {
        // Smoke test: registering all three sprite loaders against an
        // AssetServer must not panic. Full Loaded-state transitions for
        // assets with dependencies are exercised in the importer pipeline
        // tests where the dependency graph is fully wired.
        let mut server = AssetServer::new();
        server.register_loader(SpriteLoader);
        crate::register_texture_atlas_data_loaders(&mut server);
        server.register_loader(AnimationClip2DLoader);
        let _ = server;
    }
}
