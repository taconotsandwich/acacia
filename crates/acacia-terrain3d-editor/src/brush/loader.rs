//! Loading `TerrainData` and listed `.terrain-tile` assets from the project's
//! import store and asset registry.

use std::path::Path;

use acacia_asset::{ImportTarget, ProjectImportStore};
use acacia_core::AssetId;
use acacia_editor::project::{resolve_asset_source_file, source_path_from_registry_path};
use acacia_terrain::engine::terrain3d::{
    terrain_data_heightmap_blob_len, terrain_data_heightmap_resolution, terrain_tile_data_heightmap,
    terrain_tile_data_hole_mask, terrain_tile_data_set_coord,
};
use acacia_terrain::tile_loader::payload::decode_tile;
use acacia_terrain::{TerrainData, TerrainDataLoader};
use glam::UVec2;

use super::{BrushError, LoadedTile};

pub(super) fn load_terrain_data(
    project_dir: &Path,
    store: &ProjectImportStore,
    terrain_data_ref: &str,
) -> Result<TerrainData, BrushError> {
    let entry = if let Ok(id) = terrain_data_ref.parse::<AssetId>() {
        store.registry().lookup(id)
    } else {
        store.registry().lookup_by_path(terrain_data_ref)
    }
    .ok_or_else(|| {
        BrushError::State(format!(
            "TerrainData asset '{terrain_data_ref}' was not found in the project's asset registry."
        ))
    })?;
    let rel_path = source_path_from_registry_path(entry.path());
    if resolve_asset_source_file(project_dir, &rel_path)?.is_none() {
        return Err(BrushError::State(format!(
            "TerrainData source file '{rel_path}' is missing on disk."
        )));
    }
    let output_bytes = store
        .read_output(&ImportTarget::default(), entry.id())
        .map_err(|error| BrushError::State(format!("Failed to read imported TerrainData '{rel_path}': {error}")))?
        .ok_or_else(|| {
            BrushError::State(format!(
                "TerrainData asset '{rel_path}' has no imported output; import it first."
            ))
        })?;
    let stored = TerrainDataLoader::decode_stored(&output_bytes)
        .map_err(|error| BrushError::State(format!("TerrainData asset '{rel_path}' is invalid: {error}")))?;
    TerrainDataLoader::from_stored(stored)
        .map_err(|error| BrushError::State(format!("TerrainData asset '{rel_path}' is invalid: {error}")))
}

pub(super) fn load_listed_tile(
    project_dir: &Path,
    store: &ProjectImportStore,
    terrain_data: &TerrainData,
    coord: [u32; 2],
    tile_id: AssetId,
) -> Result<LoadedTile, BrushError> {
    let entry = store.registry().lookup(tile_id).ok_or_else(|| {
        BrushError::State(format!(
            "Terrain tile ({}, {}) asset '{tile_id}' was not found in the project's asset registry.",
            coord[0], coord[1]
        ))
    })?;
    let rel_path = source_path_from_registry_path(entry.path());
    let abs_path = resolve_asset_source_file(project_dir, &rel_path)?.ok_or_else(|| {
        BrushError::State(format!(
            "Terrain tile ({}, {}) file '{rel_path}' is missing on disk.",
            coord[0], coord[1]
        ))
    })?;
    let original_bytes = std::fs::read(&abs_path).map_err(|error| {
        BrushError::State(format!(
            "Failed to read terrain tile ({}, {}) file '{rel_path}': {error}",
            coord[0], coord[1]
        ))
    })?;
    let mut data = decode_tile(&original_bytes).map_err(|error| {
        BrushError::State(format!(
            "Terrain tile ({}, {}) file '{rel_path}' is corrupt or invalid: {error}",
            coord[0], coord[1]
        ))
    })?;
    let expected_res = terrain_data_heightmap_resolution(terrain_data);
    let actual_res = terrain_tile_data_hole_mask(&data).resolution();
    if actual_res != expected_res {
        return Err(BrushError::State(format!(
            "Terrain tile ({}, {}) file '{rel_path}' has resolution {actual_res}, expected {expected_res}.",
            coord[0], coord[1]
        )));
    }
    let expected_hm_len = terrain_data_heightmap_blob_len(terrain_data);
    let actual_hm_len = terrain_tile_data_heightmap(&data).len();
    if actual_hm_len != expected_hm_len {
        return Err(BrushError::State(format!(
            "Terrain tile ({}, {}) file '{rel_path}' heightmap length {actual_hm_len} \
             does not match expected {expected_hm_len}.",
            coord[0], coord[1]
        )));
    }
    terrain_tile_data_set_coord(&mut data, UVec2::from_array(coord));
    Ok(LoadedTile {
        rel_path,
        original_bytes,
        data,
    })
}
