//! GPU-independent texture-atlas loading.
//!
//! The atlas metadata is needed by tilemap simulation even when presentation
//! is disabled. Headless builds keep the authored texture dependency in the
//! asset graph, but load it as an opaque marker instead of decoding pixels.

#[cfg(not(feature = "render"))]
use acacia_core::{Asset, Resource};
#[cfg(feature = "render")]
use acacia_image::Texture;
#[cfg(feature = "render")]
use acacia_loader::Handle;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::server::AssetServer;
use glam::Vec2;

use crate::sprite_asset::{AtlasSpriteEntry, StoredTextureAtlas, TextureAtlas};

/// Decode an importer-emitted binary `AVAL` cache payload. Shared by the atlas
/// and sprite loaders here and by `acacia-animation2d`'s clip loader (this
/// module is compiled headless, so the helper lives here rather than in the
/// render-only `loader` module).
pub fn decode_stored<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, AssetError> {
    let value = acacia_binary::binary_value::decode(bytes)
        .map_err(|error| AssetError::Deserialize(error.to_string()))?;
    acacia_binary::from_value(value).map_err(|error| AssetError::Deserialize(error.to_string()))
}

/// Loads importer-emitted `.acaciadata` atlas metadata without a renderer.
pub struct TextureAtlasLoader;

impl AssetLoader for TextureAtlasLoader {
    type Asset = TextureAtlas;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<TextureAtlas, AssetError> {
        let stored: StoredTextureAtlas = decode_stored(bytes)?;

        ctx.add_dependency(stored.texture);
        let mut sprites_by_name = std::collections::HashMap::with_capacity(stored.sprites.len());
        let sprites = stored
            .sprites
            .into_iter()
            .enumerate()
            .map(|(index, entry)| {
                sprites_by_name.insert(entry.name.clone(), index as u32);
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
            #[cfg(feature = "render")]
            texture: Some(Handle::<Texture>::new(stored.texture)),
            #[cfg(feature = "render")]
            gpu_texture: None,
            #[cfg(not(feature = "render"))]
            source_texture: stored.texture,
            sprites,
            sprites_by_name,
            width: stored.width,
            height: stored.height,
            filter_mode: stored.filter_mode,
            alpha_mode: stored.alpha_mode,
        })
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

/// Register the atlas metadata loader and its headless-only opaque texture
/// dependency loader.
pub fn register_texture_atlas_data_loaders(server: &mut AssetServer) {
    server.register_loader(TextureAtlasLoader);
    #[cfg(not(feature = "render"))]
    server.register_loader(HeadlessImageDependencyLoader);
}

/// Headless representation of an authored image dependency.
///
/// The short Rust type name intentionally remains `Image`: AssetServer maps
/// that name to the importer's `Texture` catalog type. Pixel bytes are fetched
/// to prove the dependency exists, then discarded because simulation never
/// consumes them.
#[cfg(not(feature = "render"))]
struct Image;

#[cfg(not(feature = "render"))]
impl Resource for Image {}

#[cfg(not(feature = "render"))]
impl Asset for Image {
    const TYPE_NAME: &'static str = "acacia.image.texture";
}

#[cfg(not(feature = "render"))]
struct HeadlessImageDependencyLoader;

#[cfg(not(feature = "render"))]
impl AssetLoader for HeadlessImageDependencyLoader {
    type Asset = Image;

    fn load(&self, _bytes: &[u8], _ctx: &mut LoadContext) -> Result<Image, AssetError> {
        Ok(Image)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata", "png", "jpg", "jpeg", "bmp", "tga", "gif"]
    }
}

#[cfg(test)]
#[path = "tests/atlas_loader/mod.rs"]
mod tests;
