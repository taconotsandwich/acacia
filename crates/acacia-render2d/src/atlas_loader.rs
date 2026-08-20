//! GPU-independent texture-atlas loading.
//!
//! The atlas metadata is needed by tilemap simulation even when presentation
//! is disabled. Headless builds keep the authored texture dependency in the
//! asset graph, but load it as an opaque marker instead of decoding pixels.

#[cfg(not(feature = "render"))]
use acacia_core::{Asset, Resource};
#[cfg(feature = "render")]
use acacia_image::Texture;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::server::AssetServer;
#[cfg(feature = "render")]
use acacia_loader::Handle;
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
mod tests {
    use super::*;
    use crate::rect2::Rect2;
    use acacia_core::AssetId;

    #[test]
    fn loader_preserves_atlas_metadata_and_texture_dependency() {
        let texture_id = AssetId::new();
        let sprite_id = AssetId::new();
        let stored = StoredTextureAtlas {
            texture: texture_id,
            width: 256,
            height: 128,
            key: "world".to_string(),
            sprites: vec![crate::sprite_asset::StoredAtlasEntry {
                name: "ground".to_string(),
                sprite_id,
                rect: Rect2::new(Vec2::ZERO, Vec2::new(32.0, 32.0)),
                pivot: [0.5, 0.5],
            }],
            filter_mode: crate::sprite_asset::FilterMode::default(),
            alpha_mode: crate::sprite_asset::AlphaMode::default(),
        };
        let bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(stored).unwrap());
        let mut ctx = LoadContext::new(AssetId::new());

        let atlas = TextureAtlasLoader.load(&bytes, &mut ctx).unwrap();

        assert_eq!(ctx.dependencies, vec![texture_id]);
        #[cfg(feature = "render")]
        assert_eq!(atlas.texture.as_ref().map(Handle::id), Some(texture_id));
        #[cfg(not(feature = "render"))]
        assert_eq!(atlas.source_texture, texture_id);
        assert_eq!(atlas.key, "world");
        assert_eq!(atlas.width, 256);
        assert_eq!(atlas.height, 128);
        assert_eq!(atlas.sprites[0].sprite_id, sprite_id);
    }
}
