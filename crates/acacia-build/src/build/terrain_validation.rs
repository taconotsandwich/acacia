//! Build-time validation of packed `acacia.terrain.terraindata` assets.
//!
//! Terrain tiles are streamed on demand by `AssetId` rather than listed in
//! `TerrainData`'s eager `CatalogEntry::dependencies`. Content-group packing
//! therefore validates every tile a packed `TerrainData` lists:
//! 1. The tile must be packed in the catalog.
//! 2. Its packed asset type must be `acacia.terrain.tiledata`.
//! 3. It must live in the terrain's own content group or in an `always_loaded`
//!    content group that is always installed alongside it.

use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_loader::catalog::{CatalogEntry, GroupDescriptor, GroupId};

use crate::error::{BuildError, ContentGroupBuildError};

#[cfg(feature = "acacia-terrain3d")]
const TERRAIN_DATA_TYPE: &str = "acacia.terrain.terraindata";
const TERRAIN_TILE_TYPE: &str = "acacia.terrain.tiledata";

pub(super) struct PackedTerrainTileRef {
    coord: [u32; 2],
    tile: AssetId,
}

pub(super) struct PackedTerrainData {
    asset_id: AssetId,
    path: String,
    group_name: String,
    tiles: Vec<PackedTerrainTileRef>,
}

#[cfg(feature = "acacia-terrain3d")]
pub(super) fn collect_packed_terrain_data(
    path: &str,
    asset_id: AssetId,
    group_name: &str,
    type_name: &str,
    bytes: &[u8],
) -> Result<Option<PackedTerrainData>, BuildError> {
    if type_name != TERRAIN_DATA_TYPE {
        return Ok(None);
    }
    let value =
        acacia_binary::binary_value::decode(bytes).map_err(|error| ContentGroupBuildError::DecodeTerrainData {
            path: path.to_owned(),
            asset_id,
            message: error.to_string(),
        })?;
    let stored: acacia_terrain::StoredTerrainData =
        acacia_binary::from_value(value).map_err(|error| ContentGroupBuildError::DecodeTerrainData {
            path: path.to_owned(),
            asset_id,
            message: error.to_string(),
        })?;
    acacia_terrain::validate_stored_terrain_data(&stored).map_err(|error| {
        ContentGroupBuildError::DecodeTerrainData {
            path: path.to_owned(),
            asset_id,
            message: error.to_string(),
        }
    })?;
    let tiles = stored
        .tiles
        .into_iter()
        .map(|entry| PackedTerrainTileRef {
            coord: entry.coord,
            tile: entry.tile,
        })
        .collect();
    Ok(Some(PackedTerrainData {
        asset_id,
        path: path.to_owned(),
        group_name: group_name.to_owned(),
        tiles,
    }))
}

#[cfg(not(feature = "acacia-terrain3d"))]
pub(super) fn collect_packed_terrain_data(
    _path: &str,
    _asset_id: AssetId,
    _group_name: &str,
    _type_name: &str,
    _bytes: &[u8],
) -> Result<Option<PackedTerrainData>, BuildError> {
    Ok(None)
}

pub(super) fn validate_packed_terrain_tiles(
    terrains: &[PackedTerrainData],
    entries: &[CatalogEntry],
    groups: &[GroupDescriptor],
    group_names: &HashMap<GroupId, String>,
) -> Result<(), BuildError> {
    if terrains.is_empty() {
        return Ok(());
    }
    let entries_by_id: HashMap<AssetId, &CatalogEntry> = entries.iter().map(|entry| (entry.asset_id, entry)).collect();
    let groups_by_id: HashMap<GroupId, &GroupDescriptor> = groups.iter().map(|group| (group.id, group)).collect();

    for terrain in terrains {
        for tile in &terrain.tiles {
            let Some(tile_entry) = entries_by_id.get(&tile.tile).copied() else {
                return Err(ContentGroupBuildError::TerrainTileNotPacked {
                    terrain_path: terrain.path.clone(),
                    terrain_id: terrain.asset_id,
                    coord: tile.coord,
                    tile_id: tile.tile,
                }
                .into());
            };
            if tile_entry.type_name != TERRAIN_TILE_TYPE {
                return Err(ContentGroupBuildError::TerrainTileTypeMismatch {
                    terrain_path: terrain.path.clone(),
                    terrain_id: terrain.asset_id,
                    coord: tile.coord,
                    tile_id: tile.tile,
                    expected: TERRAIN_TILE_TYPE,
                    actual: tile_entry.type_name.clone(),
                }
                .into());
            }
            let tile_group_name = group_names
                .get(&tile_entry.content_group)
                .map(String::as_str)
                .unwrap_or("<unknown>");
            let tile_always_loaded = groups_by_id
                .get(&tile_entry.content_group)
                .is_some_and(|group| group.always_loaded);
            if tile_group_name != terrain.group_name && !tile_always_loaded {
                let tile_path = tile_entry
                    .keys
                    .first()
                    .map(String::as_str)
                    .unwrap_or("<no catalog key>");
                return Err(ContentGroupBuildError::TerrainTileIncompatibleGroup {
                    terrain_path: terrain.path.clone(),
                    terrain_id: terrain.asset_id,
                    terrain_group: terrain.group_name.clone(),
                    coord: tile.coord,
                    tile_id: tile.tile,
                    tile_path: tile_path.to_owned(),
                    tile_group: tile_group_name.to_owned(),
                }
                .into());
            }
        }
    }
    Ok(())
}
