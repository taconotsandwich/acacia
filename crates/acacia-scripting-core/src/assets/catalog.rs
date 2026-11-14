use acacia_core::AssetId;
use acacia_ecs::World;
use acacia_loader::catalog::Catalog;

use super::error::AssetOpError;
use super::{asset_server, asset_server_mut};

/// The catalog type name recorded for an asset id.
pub fn type_name_for_id(world: &World, id: AssetId) -> Result<String, AssetOpError> {
    asset_server(world)?
        .type_name_for_id(id)
        .ok_or(AssetOpError::AssetIdNotFound(id))
}

/// Resolve a catalog key without starting a load.
pub fn id_for_key(world: &World, key: &str) -> Result<AssetId, AssetOpError> {
    asset_server(world)?
        .key_to_id(key)
        .ok_or_else(|| AssetOpError::AssetKeyNotFound(key.to_owned()))
}

/// The first catalog key recorded for an asset id.
pub fn asset_path(world: &World, id: AssetId) -> Result<String, AssetOpError> {
    asset_server(world)?
        .id_to_path(id)
        .ok_or(AssetOpError::AssetIdNotFound(id))
}

/// The bytes an asset is stored as, read from its provider without a load or a
/// handle: what a data asset is decoded from.
pub fn raw_bytes(world: &World, id: AssetId) -> Result<Vec<u8>, AssetOpError> {
    asset_server(world)?
        .fetch_raw_bytes(id)
        .map_err(|error| match error {
            acacia_loader::AssetError::NotFound(_) => AssetOpError::AssetIdNotFound(id),
            error => AssetOpError::Load(error),
        })
}

/// How many catalog dependencies an asset declares.
pub fn dependency_count(world: &World, id: AssetId) -> Result<usize, AssetOpError> {
    Ok(asset_server(world)?.dependencies_of(id).len())
}

/// One of an asset's catalog dependencies.
pub fn dependency_at(world: &World, id: AssetId, index: usize) -> Result<AssetId, AssetOpError> {
    asset_server(world)?
        .dependencies_of(id)
        .get(index)
        .copied()
        .ok_or(AssetOpError::InvalidDependencyIndex)
}

/// How many catalog assets depend on an asset.
pub fn dependent_count(world: &World, id: AssetId) -> Result<usize, AssetOpError> {
    Ok(asset_server(world)?.dependents_of(id).len())
}

/// One of the catalog assets that depend on an asset.
pub fn dependent_at(world: &World, id: AssetId, index: usize) -> Result<AssetId, AssetOpError> {
    asset_server(world)?
        .dependents_of(id)
        .get(index)
        .copied()
        .ok_or(AssetOpError::InvalidDependentIndex)
}

/// How many assets of a catalog type name are resident.
///
/// Counts authored assets loaded from the catalog and anonymous assets minted
/// at runtime alike, so a leak of runtime-created assets shows up here. A
/// well-formed type name no asset uses is not an error: it has none resident.
pub fn resident_count(world: &World, type_name: &str) -> Result<usize, AssetOpError> {
    Ok(asset_server(world)?.resident_count_by_type_name(type_name))
}

/// Add another catalog - downloadable content, a patch - to the server.
pub fn add_catalog(world: &mut World, catalog: impl Catalog + 'static) -> Result<(), AssetOpError> {
    asset_server_mut(world)?.add_catalog(catalog);
    Ok(())
}

/// Unload every cached asset carrying a label, answering how many went.
pub fn unload_label(world: &World, label: &str) -> Result<usize, AssetOpError> {
    Ok(asset_server(world)?.unload_label(label))
}
