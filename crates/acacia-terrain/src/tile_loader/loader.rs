use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};

use crate::data::TileData;

use super::payload::{TileBlobError, decode_tile};

impl From<TileBlobError> for AssetError {
    fn from(error: TileBlobError) -> Self {
        AssetError::Deserialize(error.to_string())
    }
}

pub struct TileDataLoader;

impl AssetLoader for TileDataLoader {
    type Asset = TileData;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TileData, AssetError> {
        Ok(decode_tile(bytes)?)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}
