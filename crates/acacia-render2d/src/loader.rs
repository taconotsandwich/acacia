//! Loaders that bridge on-disk `Stored*` value representations and the runtime
//! `Sprite` and `TextureAtlas` types.
//!
//! The pattern mirrors `acacia-material`: deserialize the stored form,
//! resolve every `AssetId` field through `LoadContext::add_dependency`, and
//! wrap each id in a typed [`Handle<T>`] for the runtime struct.
//!
//! Loaders register the canonical `acaciadata` extension for baked binary
//! records written by the importer pipeline. The animation clip loader lives
//! in `acacia-animation2d`.

use acacia_core::AssetId;
#[cfg(feature = "render")]
use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use glam::{Vec2, Vec4};

use crate::atlas_loader::decode_stored;
use crate::sprite_asset::{Sprite, SpriteMesh, StoredSprite, TextureAtlas};

fn parse_atlas_handle(id: AssetId, ctx: &mut LoadContext) -> Handle<TextureAtlas> {
    ctx.add_dependency(id);
    Handle::<TextureAtlas>::new(id)
}

#[cfg(feature = "render")]
fn parse_image_handle(id: AssetId, ctx: &mut LoadContext) -> Handle<Texture> {
    ctx.add_dependency(id);
    Handle::<Texture>::new(id)
}

#[cfg(feature = "render")]
fn parse_optional_image_handle(
    id: Option<AssetId>,
    ctx: &mut LoadContext,
) -> Option<Handle<Texture>> {
    id.map(|id| parse_image_handle(id, ctx))
}

/// Loads baked binary `.acaciadata` records into [`Sprite`].
pub struct SpriteLoader;

impl AssetLoader for SpriteLoader {
    type Asset = Sprite;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<Sprite, AssetError> {
        let stored: StoredSprite = decode_stored(bytes)?;

        let atlas = parse_atlas_handle(stored.atlas, ctx);
        #[cfg(feature = "render")]
        let normal_map = parse_optional_image_handle(stored.normal_map, ctx);
        #[cfg(not(feature = "render"))]
        if let Some(normal_map) = stored.normal_map {
            ctx.add_dependency(normal_map);
        }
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
            #[cfg(feature = "render")]
            normal_map,
            color_space: stored.color_space,
            premultiplied: stored.premultiplied,
            filter: stored.filter,
            wrap: stored.wrap,
        })
    }

    fn extensions(&self) -> &[&str] {
        // Sprite assets use the canonical baked-asset envelope extension.
        &["acaciadata"]
    }
}

#[cfg(test)]
#[path = "tests/loader/mod.rs"]
mod tests;
