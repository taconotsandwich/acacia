//! Loaders that bridge on-disk `Stored*` TOML representations and the runtime
//! `Sprite`, `TextureAtlas`, `AnimationClip2D` types.
//!
//! The pattern mirrors `acacia-material`: deserialize the stored form,
//! resolve every `AssetId` field through `LoadContext::add_dependency`, and
//! wrap each id in a typed [`Handle<T>`] for the runtime struct.
//!
//! Loaders register the *cache* file extension (`sprite`, `atlas`,
//! `sprite-anim`) — these are TOML files written by the importer pipeline,
//! not source files an artist edits.

use acacia_core::AssetId;
use acacia_image::Image;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::Handle;
use glam::{Vec2, Vec4};

use crate::sprite_asset::{
    AnimationClip2D, AtlasSpriteEntry, Sprite, SpriteMesh, StoredAnimationClip2D, StoredSprite,
    StoredTextureAtlas, TextureAtlas,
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

/// Loads `.sprite` TOML cache files into [`Sprite`].
pub struct SpriteLoader;

impl AssetLoader for SpriteLoader {
    type Asset = Sprite;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Sprite, AssetError> {
        let text =
            std::str::from_utf8(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;
        let stored: StoredSprite =
            toml::from_str(text).map_err(|e| AssetError::Deserialize(e.to_string()))?;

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

/// Loads `.atlas` TOML cache files into [`TextureAtlas`].
pub struct TextureAtlasLoader;

impl AssetLoader for TextureAtlasLoader {
    type Asset = TextureAtlas;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<TextureAtlas, AssetError> {
        let text =
            std::str::from_utf8(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;
        let stored: StoredTextureAtlas =
            toml::from_str(text).map_err(|e| AssetError::Deserialize(e.to_string()))?;

        let texture = parse_image_handle(stored.texture, ctx);
        // The atlas stores sprite ids by value. The runtime `AtlasSpriteEntry`
        // keeps the id alongside `name/rect/pivot` for the renderer; we do
        // *not* materialise per-entry `Handle<Sprite>` here because the entries
        // are just metadata describing the packed texture.
        let mut sprites_by_name = std::collections::HashMap::with_capacity(stored.sprites.len());
        let sprites: Vec<AtlasSpriteEntry> = stored
            .sprites
            .into_iter()
            .enumerate()
            .map(|(idx, entry)| {
                sprites_by_name.insert(entry.name.clone(), idx as u32);
                AtlasSpriteEntry {
                    name: entry.name,
                    sprite_id: entry.sprite_id,
                    rect: entry.rect,
                    pivot: Vec2::new(entry.pivot[0], entry.pivot[1]),
                }
            })
            .collect();

        Ok(TextureAtlas {
            key: stored.key,
            texture: Some(texture),
            gpu_texture: None,
            sprites,
            sprites_by_name,
            width: stored.width,
            height: stored.height,
            filter_mode: stored.filter_mode,
            alpha_mode: stored.alpha_mode,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["atlas"]
    }
}

/// Loads `.sprite-anim` TOML cache files into [`AnimationClip2D`].
pub struct AnimationClip2DLoader;

impl AssetLoader for AnimationClip2DLoader {
    type Asset = AnimationClip2D;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AnimationClip2D, AssetError> {
        let text =
            std::str::from_utf8(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;
        let stored: StoredAnimationClip2D =
            toml::from_str(text).map_err(|e| AssetError::Deserialize(e.to_string()))?;

        let frames: Vec<Handle<Sprite>> = stored
            .frames
            .into_iter()
            .map(|id| parse_sprite_handle(id, ctx))
            .collect();

        let frame_offsets = match stored.frame_durations.as_deref() {
            Some(durations) if !durations.is_empty() && durations.len() == frames.len() => {
                let mut offsets = Vec::with_capacity(durations.len() + 1);
                let mut acc = 0.0_f32;
                offsets.push(0.0);
                for d in durations {
                    acc += d.max(0.0);
                    offsets.push(acc);
                }
                offsets
            }
            _ => Vec::new(),
        };

        Ok(AnimationClip2D {
            frames,
            frame_duration: stored.frame_duration,
            frame_offsets,
            loop_mode: stored.loop_mode,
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
        toml::to_string(stored)
            .expect("serialize stored")
            .into_bytes()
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
    fn texture_atlas_loader_resolves_handle_and_records_dependency() {
        let texture_id = AssetId::new();
        let sprite_id = AssetId::new();
        let stored = crate::sprite_asset::StoredTextureAtlas {
            texture: texture_id,
            width: 256,
            height: 256,
            key: String::new(),
            sprites: vec![crate::sprite_asset::StoredAtlasEntry {
                name: "frame_0".to_string(),
                sprite_id,
                rect: Rect2::new(Vec2::ZERO, Vec2::new(32.0, 32.0)),
                pivot: [0.5, 0.5],
            }],
            filter_mode: crate::sprite_asset::FilterMode::default(),
            alpha_mode: crate::sprite_asset::AlphaMode::default(),
        };
        let bytes = load_stored(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let atlas = TextureAtlasLoader
            .load(&bytes, &mut ctx)
            .expect("load atlas");
        let texture = atlas.texture.as_ref().expect("atlas texture handle");
        assert_eq!(texture.id(), texture_id);
        assert_eq!(ctx.dependencies, vec![texture_id]);
        assert_eq!(atlas.sprites.len(), 1);
        assert_eq!(atlas.sprites[0].name, "frame_0");
        assert_eq!(atlas.sprites[0].sprite_id, sprite_id);
        assert_eq!(atlas.sprites_by_name.get("frame_0"), Some(&0));
        assert_eq!(atlas.width, 256);
        assert_eq!(atlas.height, 256);
    }

    #[test]
    fn animation_clip2d_loader_resolves_handles_and_records_dependencies() {
        let frame_a = AssetId::new();
        let frame_b = AssetId::new();
        let stored = crate::sprite_asset::StoredAnimationClip2D {
            frames: vec![frame_a, frame_b],
            frame_duration: 0.125,
            frame_durations: None,
            loop_mode: crate::LoopMode::Loop,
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
        assert_eq!(anim.frame_duration, 0.125);
        assert!(anim.frame_offsets.is_empty());
    }

    #[test]
    fn animation_clip2d_loader_converts_frame_durations_to_offsets() {
        let frame_a = AssetId::new();
        let frame_b = AssetId::new();
        let frame_c = AssetId::new();
        let stored = crate::sprite_asset::StoredAnimationClip2D {
            frames: vec![frame_a, frame_b, frame_c],
            frame_duration: 0.1,
            frame_durations: Some(vec![0.1, 0.2, 0.05]),
            loop_mode: crate::LoopMode::Loop,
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
        assert!((anim.total_duration() - 0.35).abs() < 1e-5);
        // frame_at honors the variable durations.
        assert_eq!(anim.frame_at(0.05), 0);
        assert_eq!(anim.frame_at(0.15), 1);
        assert_eq!(anim.frame_at(0.31), 2);
    }

    #[test]
    fn animation_clip2d_loader_ignores_mismatched_frame_durations() {
        let frame_a = AssetId::new();
        let frame_b = AssetId::new();
        let stored = crate::sprite_asset::StoredAnimationClip2D {
            frames: vec![frame_a, frame_b],
            frame_duration: 0.1,
            // length mismatch (3 durations vs 2 frames) -> falls back to uniform
            frame_durations: Some(vec![0.1, 0.2, 0.3]),
            loop_mode: crate::LoopMode::Loop,
            direction: crate::sprite_asset::PlaybackDirection::Forward,
        };
        let bytes = load_stored(&stored);

        let mut ctx = LoadContext::new(AssetId::new());
        let anim = AnimationClip2DLoader
            .load(&bytes, &mut ctx)
            .expect("load sprite animation");
        assert!(anim.frame_offsets.is_empty());
        assert_eq!(anim.frame_duration, 0.1);
    }

    #[test]
    fn animation_clip2d_loader_accepts_legacy_toml_without_frame_durations() {
        // TOML written before `frame_durations` existed must still deserialize
        // via #[serde(default)].
        let frame_a = AssetId::new();
        let frame_b = AssetId::new();
        let legacy_toml = format!(
            "frames = [\"{frame_a}\", \"{frame_b}\"]\n\
             frame_duration = 0.125\n\
             loop_mode = \"Loop\"\n\
             direction = \"forward\"\n",
        );

        let mut ctx = LoadContext::new(AssetId::new());
        let anim = AnimationClip2DLoader
            .load(legacy_toml.as_bytes(), &mut ctx)
            .expect("legacy toml must still load");
        assert_eq!(anim.frames.len(), 2);
        assert_eq!(anim.frame_duration, 0.125);
        assert!(anim.frame_offsets.is_empty());
    }

    #[test]
    fn asset_server_accepts_sprite_loader_registration() {
        // Smoke test: registering all three sprite loaders against an
        // AssetServer must not panic. Full Loaded-state transitions for
        // assets with dependencies are exercised in the importer pipeline
        // tests where the dependency graph is fully wired.
        let mut server = AssetServer::new();
        server.register_loader(SpriteLoader);
        server.register_loader(TextureAtlasLoader);
        server.register_loader(AnimationClip2DLoader);
        let _ = server;
    }
}
