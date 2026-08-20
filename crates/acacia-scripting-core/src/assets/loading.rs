use acacia_core::AssetId;
use acacia_ecs::World;

use super::asset_server;
use super::error::AssetOpError;
use super::registry::alloc_asset_handle;

/// Load an asset by catalog key, returning the handle that stands for it.
pub fn load_by_key(world: &World, key: &str) -> Result<u64, AssetOpError> {
    let handle = asset_server(world)?.load_by_key_untyped(key)?;
    Ok(alloc_asset_handle(handle))
}

/// Load an asset by its stable id, returning the handle that stands for it.
pub fn load_by_id(world: &World, id: AssetId) -> Result<u64, AssetOpError> {
    let handle = asset_server(world)?.load_by_id_untyped(id)?;
    Ok(alloc_asset_handle(handle))
}

/// Reload an already tracked asset from raw bytes using its registered loader.
pub fn reload_from_bytes(world: &World, id: AssetId, data: &[u8]) -> Result<(), AssetOpError> {
    asset_server(world)?.perform_reload(id, data)?;
    Ok(())
}
