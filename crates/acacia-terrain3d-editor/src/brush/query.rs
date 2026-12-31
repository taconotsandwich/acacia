//! Read-only world-space raycast query for `Acacia.Editor.Session.Terrain3D.Query`.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use acacia_asset::ProjectImportStore;
use acacia_editor::project_capabilities::editor_package_capabilities_for_project;
use acacia_editor::state::Node;
use acacia_terrain::TileSampleData;
use acacia_terrain::engine::terrain3d::{
    terrain_data_heightmap_format, terrain_data_heightmap_resolution, terrain_data_tiles, terrain_tile_data_heightmap,
    terrain_tile_data_hole_mask,
};
use glam::Vec3;

use super::frame::{compose_node_world_matrix, read_terrain_component_from_nodes};
use super::loader::{load_listed_tile, load_terrain_data};
use super::{BrushError, LoadedTile};
use crate::raycast::{TerrainWorldRaycastHit, raycast_terrain_world};

/// Validated query parameters for `Acacia.Editor.Session.Terrain3D.Query`.
#[derive(Clone, Debug, PartialEq)]
pub struct TerrainQuery {
    pub node_id: String,
    pub origin: Vec3,
    pub direction: Vec3,
    pub max_distance: f32,
}

/// Evaluate `query` against the target `Terrain3D` node's authored `TerrainData`
/// and listed `.terrain-tile` assets under `project_dir`.
pub(crate) fn query_terrain(
    project_path: &str,
    world_document_path: Option<&str>,
    nodes: &[Arc<Node>],
    query: &TerrainQuery,
) -> Result<Option<TerrainWorldRaycastHit>, BrushError> {
    if project_path.trim().is_empty() {
        return Err(BrushError::State("No project is open.".into()));
    }
    let project_dir = Path::new(project_path);
    if !editor_package_capabilities_for_project(project_dir).can_create_terrain3d {
        return Err(BrushError::State(
            "3D terrain queries require the acacia-terrain3d package to be enabled in this project.".into(),
        ));
    }
    let (terrain_data_ref, world_origin_xz) =
        read_terrain_component_from_nodes(world_document_path, nodes, &query.node_id)?;
    let world_matrix = compose_node_world_matrix(nodes, &query.node_id)?;
    let store = ProjectImportStore::open(project_dir)
        .map_err(|error| BrushError::State(format!("Failed to open project import store: {error}")))?;
    let terrain_data = load_terrain_data(project_dir, &store, &terrain_data_ref)?;

    let listed_tiles = terrain_data_tiles(&terrain_data);
    let mut loaded: BTreeMap<[u32; 2], LoadedTile> = BTreeMap::new();
    for (&coord, &tile_id) in listed_tiles {
        let tile = load_listed_tile(project_dir, &store, &terrain_data, coord, tile_id)?;
        loaded.insert(coord, tile);
    }

    let format = terrain_data_heightmap_format(&terrain_data);
    let resolution = terrain_data_heightmap_resolution(&terrain_data);
    Ok(raycast_terrain_world(
        &terrain_data,
        world_matrix,
        world_origin_xz,
        query.origin,
        query.direction,
        query.max_distance,
        |coord| {
            loaded.get(&[coord.x, coord.y]).map(|tile| TileSampleData {
                heightmap: terrain_tile_data_heightmap(&tile.data),
                format,
                resolution,
                hole_mask: Some(terrain_tile_data_hole_mask(&tile.data)),
            })
        },
    ))
}
