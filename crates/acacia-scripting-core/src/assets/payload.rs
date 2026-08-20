use std::sync::Arc;

use acacia_loader::{Bytes, Text};

use super::error::AssetOpError;
use super::registry::loaded_asset;

/// The loaded binary asset a handle stands for.
pub fn binary_asset(handle: u64) -> Result<Arc<Bytes>, AssetOpError> {
    loaded_asset::<Bytes>(handle).ok_or(AssetOpError::NotLoaded("BinaryAsset"))
}

/// The byte length of the loaded binary asset a handle stands for.
pub fn binary_asset_len(handle: u64) -> Result<usize, AssetOpError> {
    Ok(binary_asset(handle)?.bytes.len())
}

/// The loaded text asset a handle stands for.
pub fn text_asset(handle: u64) -> Result<Arc<Text>, AssetOpError> {
    loaded_asset::<Text>(handle).ok_or(AssetOpError::NotLoaded("TextAsset"))
}
