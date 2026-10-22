use acacia_app::App;
use acacia_ui_paint::{ResolvedUiImage, UiImageResolveContext, UiImageResolvers};

use crate::{Sprite, TextureAtlas};

pub fn register_ui_integration(app: &mut App) {
    if app.world.get_resource::<UiImageResolvers>().is_none() {
        app.add_resource(UiImageResolvers::new());
    }
    app.world
        .resource_mut::<UiImageResolvers>()
        .register(resolve_sprite_ui_image);
}

pub fn resolve_sprite_ui_image(context: &mut UiImageResolveContext<'_>) -> Option<ResolvedUiImage> {
    let handle = context
        .asset_server
        .load_key::<Sprite>(context.key())
        .ok()?;
    let sprite = handle.get()?;
    let (atlas, image) = resolve_sprite_dependencies(context.asset_server, &sprite)?;
    if !context.is_uploaded() && !context.upload_texture(&image) {
        return None;
    }
    Some(sprite_ui_image_uv(&sprite, &atlas))
}

fn resolve_sprite_dependencies(
    server: &acacia_loader::AssetServer,
    sprite: &Sprite,
) -> Option<(
    std::sync::Arc<TextureAtlas>,
    std::sync::Arc<acacia_image::Texture>,
)> {
    let atlas = server.load::<TextureAtlas>(sprite.atlas.id()).get()?;
    let texture = atlas.texture.as_ref()?;
    let image = server.load::<acacia_image::Texture>(texture.id()).get()?;
    Some((atlas, image))
}

fn sprite_ui_image_uv(sprite: &Sprite, atlas: &TextureAtlas) -> ResolvedUiImage {
    let atlas_width = atlas.width.max(1) as f32;
    let atlas_height = atlas.height.max(1) as f32;
    ResolvedUiImage {
        uv_min: [
            sprite.rect.min.x / atlas_width,
            sprite.rect.min.y / atlas_height,
        ],
        uv_max: [
            sprite.rect.max.x / atlas_width,
            sprite.rect.max.y / atlas_height,
        ],
        // Natural (unpacked) source size in pixels, from the sprite's atlas rect.
        // Nine-slice batches use this to turn pixel `border-image-slice` insets
        // into source UV fractions.
        size_px: [
            (sprite.rect.max.x - sprite.rect.min.x).max(0.0),
            (sprite.rect.max.y - sprite.rect.min.y).max(0.0),
        ],
    }
}

#[cfg(test)]
#[path = "tests/ui_integration/mod.rs"]
mod tests;
