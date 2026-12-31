use acacia_app::App;
use acacia_core::Asset;
use acacia_ui_paint::{ResolvedUIImage, UIImageResolveContext, UIImageResolvers};

use crate::{Sprite, TextureAtlas};

pub fn register_ui_integration(app: &mut App) {
    if app.world.get_resource::<UIImageResolvers>().is_none() {
        app.add_resource(UIImageResolvers::new());
    }
    app.world
        .resource_mut::<UIImageResolvers>()
        .register(resolve_sprite_ui_image);
}

/// Resolve a UI image the catalog holds as a sprite, named by key or id, to
/// its rect in its atlas; any other asset is left to the next resolver.
pub fn resolve_sprite_ui_image(context: &mut UIImageResolveContext<'_>) -> Option<ResolvedUIImage> {
    let id = context.asset_id()?;
    if !is_sprite_asset(context.asset_server, id) {
        return None;
    }
    context.claim();
    let sprite = context.asset_server.load::<Sprite>(id).get()?;
    let atlas = context.asset_server.load::<TextureAtlas>(sprite.atlas.id()).get()?;
    if !context.is_uploaded() {
        let gpu_texture = atlas.gpu_texture.or_else(|| {
            context
                .world()
                .get_resource::<crate::SpriteAtlasTextures>()
                .and_then(|atlases| atlases.get(sprite.atlas.id()))
        });
        if !gpu_texture.is_some_and(|handle| context.bind_gpu_texture(handle)) {
            let (_, image) = resolve_sprite_dependencies(context.asset_server, &sprite)?;
            let texture_id = atlas.texture.as_ref()?.id();
            if !context.upload_asset_texture(texture_id, &image) {
                return None;
            }
        }
    }
    Some(sprite_ui_image_uv(&sprite, &atlas))
}

/// Whether `server` knows `id` to be a [`Sprite`] (in its catalog or as a
/// resident asset), regardless of whether loading has finished or failed.
fn is_sprite_asset(server: &acacia_loader::AssetServer, id: acacia_core::AssetId) -> bool {
    server
        .type_name_for_id(id)
        .or_else(|| server.resident_type_name(id))
        .as_deref()
        == Some(Sprite::TYPE_NAME)
}

/// The sprite the catalog holds under `id`, once it is loaded. An id the
/// catalog holds as any other type is not loaded as a sprite, so asking about
/// it leaves no failed sprite behind.
#[cfg(test)]
fn catalog_sprite(server: &acacia_loader::AssetServer, id: acacia_core::AssetId) -> Option<std::sync::Arc<Sprite>> {
    if !is_sprite_asset(server, id) {
        return None;
    }
    server.load::<Sprite>(id).get()
}

fn resolve_sprite_dependencies(
    server: &acacia_loader::AssetServer,
    sprite: &Sprite,
) -> Option<(std::sync::Arc<TextureAtlas>, std::sync::Arc<acacia_image::Texture>)> {
    let atlas = server.load::<TextureAtlas>(sprite.atlas.id()).get()?;
    let texture = atlas.texture.as_ref()?;
    let image = server.load::<acacia_image::Texture>(texture.id()).get()?;
    Some((atlas, image))
}

fn sprite_ui_image_uv(sprite: &Sprite, atlas: &TextureAtlas) -> ResolvedUIImage {
    let atlas_width = atlas.width.max(1) as f32;
    let atlas_height = atlas.height.max(1) as f32;
    ResolvedUIImage {
        uv_min: [sprite.rect.min().x / atlas_width, sprite.rect.min().y / atlas_height],
        uv_max: [sprite.rect.max().x / atlas_width, sprite.rect.max().y / atlas_height],
        // Natural (unpacked) source size in pixels, from the sprite's atlas rect.
        // Nine-slice batches use this to turn pixel `border-image-slice` insets
        // into source UV fractions.
        size_px: [
            (sprite.rect.max().x - sprite.rect.min().x).max(0.0),
            (sprite.rect.max().y - sprite.rect.min().y).max(0.0),
        ],
    }
}

#[cfg(test)]
#[path = "tests/ui_integration/mod.rs"]
mod tests;
