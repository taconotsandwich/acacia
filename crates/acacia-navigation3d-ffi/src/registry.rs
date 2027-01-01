use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area_costs::NavAreaCosts;
use std::sync::Arc;

use acacia_ffi_abi::SyncHandleTable;
use acacia_navigation3d::tiled::format::NavMeshTile;
use acacia_navigation3d::tiled::{mesh::TiledNavMesh, query::TiledNavMeshQuery};
use acacia_navigation3d::{TileCoord, TileStreamingPolicy};

static TILED_REGISTRY: SyncHandleTable<Arc<TiledNavMesh>> = SyncHandleTable::new();
static TILED_QUERY_REGISTRY: SyncHandleTable<TiledNavMeshQuery> = SyncHandleTable::new();
static TILE_REGISTRY: SyncHandleTable<Arc<NavMeshTile>> = SyncHandleTable::new();

pub(super) fn insert_new_tiled(tile_size: f32, agent_type_id: NavAgentTypeId) -> u64 {
    insert_tiled(Arc::new(TiledNavMesh::new(tile_size, agent_type_id)))
}

pub(super) fn insert_tiled(tiled: Arc<TiledNavMesh>) -> u64 {
    TILED_REGISTRY.insert(tiled).unwrap_or(0)
}

pub(super) fn remove_tiled(handle: u64) {
    let _ = TILED_REGISTRY.remove(handle);
}

pub(super) fn tiled(handle: u64) -> Option<Arc<TiledNavMesh>> {
    TILED_REGISTRY.with_mut(handle, |entry| entry.clone())
}

pub(super) fn insert_new_query(tiled_handle: u64, costs: &NavAreaCosts) -> u64 {
    let Some(tiled) = tiled(tiled_handle) else {
        return 0;
    };
    TILED_QUERY_REGISTRY
        .insert(TiledNavMeshQuery::with_costs(tiled, costs))
        .unwrap_or(0)
}

pub(super) fn remove_query(handle: u64) {
    let _ = TILED_QUERY_REGISTRY.remove(handle);
}

pub(super) fn with_query_mut<R>(handle: u64, f: impl FnOnce(&mut TiledNavMeshQuery) -> R) -> Option<R> {
    TILED_QUERY_REGISTRY.with_mut(handle, f)
}

pub(super) fn insert_tile(tile: Arc<NavMeshTile>) -> u64 {
    TILE_REGISTRY.insert(tile).unwrap_or(0)
}

pub(super) fn remove_tile(handle: u64) {
    let _ = TILE_REGISTRY.remove(handle);
}

pub(super) fn clone_tile(handle: u64) -> Option<NavMeshTile> {
    TILE_REGISTRY.with_mut(handle, |tile| (**tile).clone())
}

pub(super) fn load_tile(tiled_handle: u64, tile_handle: u64, coord_override: Option<TileCoord>) -> Option<TileCoord> {
    let tiled = tiled(tiled_handle)?;
    let tile = clone_tile(tile_handle)?;
    let coord = coord_override.unwrap_or_else(|| tile.coord());
    tiled.load_tile(coord, tile);
    Some(coord)
}

pub(super) fn unload_tile(handle: u64, x: i32, z: i32) -> Option<bool> {
    let tiled = tiled(handle)?;
    Some(tiled.unload_tile(TileCoord::new(x, z)))
}

pub(super) fn set_streaming_policy(handle: u64, policy: TileStreamingPolicy) -> bool {
    let Some(tiled) = tiled(handle) else {
        return false;
    };
    acacia_navigation3d::engine::tiled_set_streaming_policy(&tiled, policy);
    true
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn set_streaming_source(handle: u64, source: Arc<dyn acacia_navigation3d::TileSource>) -> bool {
    let Some(tiled) = tiled(handle) else {
        return false;
    };
    acacia_navigation3d::engine::tiled_set_streaming_source(&tiled, source);
    true
}
