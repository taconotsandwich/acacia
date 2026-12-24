//! GPU-independent texture-atlas loading.
//!
//! Tilemap and terrain simulation need the atlas metadata in a world without
//! presentation too. Such a world keeps the authored texture dependency in the
//! asset graph, but loads it as a texture without pixels.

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
    let value =
        acacia_binary::binary_value::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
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

/// Register the atlas metadata loader and, for a world composed without
/// presentation, a stand-in for the loader of the texture an atlas names.
pub fn register_texture_atlas_data_loaders(server: &mut AssetServer) {
    server.register_loader(TextureAtlasLoader);
    acacia_loader::engine::register_stand_in_loader(server, HeadlessImageDependencyLoader);
}

/// The texture asset of a build without the image crate, which owns the type.
#[cfg(not(feature = "render"))]
struct Image;

#[cfg(not(feature = "render"))]
impl Resource for Image {}

#[cfg(not(feature = "render"))]
impl Asset for Image {
    const TYPE_NAME: &'static str = "acacia.image.texture";
}

/// Loads an atlas's texture as one without pixels. The bytes are fetched to
/// prove the dependency exists, then discarded, because simulation never reads
/// them. A build with the image crate loads that crate's own texture type, so
/// every handle to a texture id has one type.
struct HeadlessImageDependencyLoader;

impl AssetLoader for HeadlessImageDependencyLoader {
    #[cfg(feature = "render")]
    type Asset = Texture;
    #[cfg(not(feature = "render"))]
    type Asset = Image;

    fn load(&self, _bytes: &[u8], _ctx: &mut LoadContext) -> Result<Self::Asset, AssetError> {
        #[cfg(feature = "render")]
        let image = acacia_image::engine::texture_new(0, 0, acacia_image::ImageFormat::Rgba8, Vec::new(), Vec::new());
        #[cfg(not(feature = "render"))]
        let image = Image;
        Ok(image)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata", "png", "jpg", "jpeg", "bmp", "tga", "gif"]
    }
}

#[cfg(test)]
#[path = "tests/atlas_loader/mod.rs"]
mod tests;
