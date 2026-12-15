use std::sync::Arc;

use acacia_navigation3d::tiled::format::NavMeshTile;
use acacia_navigation3d::tiled::{mesh::TiledNavMesh, query::TiledNavMeshQuery};
use acacia_navigation3d::{TileCoord, TileSource, TileStreamingPolicy};
use acacia_scripting_core::abi::SyncHandleTable;

#[derive(Clone)]
struct TiledEntry {
    tiled: Arc<TiledNavMesh>,
    query: Arc<TiledNavMeshQuery>,
}

static TILED_REGISTRY: SyncHandleTable<TiledEntry> = SyncHandleTable::new();
static TILE_REGISTRY: SyncHandleTable<NavMeshTile> = SyncHandleTable::new();

pub(super) fn insert_new_tiled(tile_size: f32, agent_type_id: u32) -> u64 {
    let tiled = Arc::new(TiledNavMesh::new(tile_size, agent_type_id));
    let query = Arc::new(TiledNavMeshQuery::new(tiled.clone()));
    TILED_REGISTRY.insert(TiledEntry { tiled, query }).unwrap_or(0)
}

pub(super) fn remove_tiled(handle: u64) {
    let _ = TILED_REGISTRY.remove(handle);
}

pub(super) fn tiled(handle: u64) -> Option<Arc<TiledNavMesh>> {
    TILED_REGISTRY.with_mut(handle, |entry| entry.tiled.clone())
}

pub(super) fn query(handle: u64) -> Option<Arc<TiledNavMeshQuery>> {
    TILED_REGISTRY.with_mut(handle, |entry| entry.query.clone())
}

pub(super) fn insert_tile(tile: NavMeshTile) -> u64 {
    TILE_REGISTRY.insert(tile).unwrap_or(0)
}

pub(super) fn remove_tile(handle: u64) {
    let _ = TILE_REGISTRY.remove(handle);
}

pub(super) fn clone_tile(handle: u64) -> Option<NavMeshTile> {
    TILE_REGISTRY.with_mut(handle, |tile| tile.clone())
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
    tiled.set_streaming_policy(policy);
    true
}

pub(super) fn set_streaming_source(handle: u64, source: Arc<dyn TileSource>) -> bool {
    let Some(tiled) = tiled(handle) else {
        return false;
    };
    tiled.set_streaming_source(source);
    true
}
