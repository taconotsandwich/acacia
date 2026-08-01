//! Loaders that bridge on-disk `Stored*` value representations and the runtime
//! `Sprite` and `TextureAtlas` types.
//!
//! The pattern mirrors `acacia-material`: deserialize the stored form,
//! resolve every `AssetId` field through `LoadContext::add_dependency`, and
//! wrap each id in a typed [`Handle<T>`] for the runtime struct.
//!
//! Loaders register the *cache* file extension (`sprite`, `atlas`) for binary
//! records written by the importer pipeline, not source files an artist edits.
//! The `.sprite-anim` clip loader lives in `acacia-animation2d`.

use acacia_core::AssetId;
use acacia_image::Image;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::Handle;
use glam::{Vec2, Vec4};

use crate::atlas_loader::decode_stored;
use crate::sprite_asset::{Sprite, SpriteMesh, StoredSprite, TextureAtlas};

fn parse_atlas_handle(id: AssetId, ctx: &mut LoadContext) -> Handle<TextureAtlas> {
    ctx.add_dependency(id);
    Handle::<TextureAtlas>::new(id)
}

fn parse_image_handle(id: AssetId, ctx: &mut LoadContext) -> Handle<Image> {
    ctx.add_dependency(id);
    Handle::<Image>::new(id)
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
    fn asset_server_accepts_sprite_loader_registration() {
        // Smoke test: registering the sprite and atlas loaders against an
        // AssetServer must not panic. Full Loaded-state transitions for
        // assets with dependencies are exercised in the importer pipeline
        // tests where the dependency graph is fully wired.
        let mut server = AssetServer::new();
        server.register_loader(SpriteLoader);
        crate::register_texture_atlas_data_loaders(&mut server);
        let _ = server;
    }
}
