use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use acacia_navigation_core::tiled::{TiledNavMesh3D, TiledNavMeshQuery3D};
use acacia_navigation_core::{TileCoord, TileSource, TileStreamingPolicy};

struct TiledEntry {
    /// The owning tiled navmesh. Tile load/unload mutations go through
    /// [`TiledNavMesh3D`]'s interior locks; the `Arc` is stable across the
    /// lifetime of the registry entry so other holders (e.g.
    /// [`acacia_navigation_core::NavigationWorld::tiled_navmeshes`]) sharing the same `Arc`
    /// observe every mutation in place.
    tiled: Arc<TiledNavMesh3D>,
    /// Cached query engine over `tiled`. Reused across find_path calls; the
    /// `Arc<TiledNavMesh3D>` it carries is the same one as the entry's, so
    /// tile-set updates take effect for the query without recreating it.
    query: Arc<TiledNavMeshQuery3D>,
}

struct TiledRegistry {
    next_id: u64,
    entries: HashMap<u64, TiledEntry>,
}

impl TiledRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            entries: HashMap::new(),
        }
    }
}

fn registry() -> &'static Mutex<TiledRegistry> {
    static REG: OnceLock<Mutex<TiledRegistry>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(TiledRegistry::new()))
}

fn lock_registry() -> std::sync::MutexGuard<'static, TiledRegistry> {
    match registry().lock() {
        Ok(g) => g,
        Err(poison) => poison.into_inner(),
    }
}

pub(super) fn insert_new_tiled(tile_size: f32, agent_type_id: u32) -> u64 {
    let tiled = TiledNavMesh3D::new(tile_size, agent_type_id);
    let arc = Arc::new(tiled);
    let query = Arc::new(TiledNavMeshQuery3D::new(arc.clone()));
    let mut reg = lock_registry();
    let id = reg.next_id;
    reg.next_id = reg.next_id.checked_add(1).unwrap_or(1);
    reg.entries.insert(id, TiledEntry { tiled: arc, query });
    id
}

pub(super) fn remove_tiled(handle: u64) {
    let mut reg = lock_registry();
    reg.entries.remove(&handle);
}

pub(super) fn tiled(handle: u64) -> Option<Arc<TiledNavMesh3D>> {
    let reg = lock_registry();
    reg.entries.get(&handle).map(|entry| entry.tiled.clone())
}

pub(super) fn query(handle: u64) -> Option<Arc<TiledNavMeshQuery3D>> {
    let reg = lock_registry();
    reg.entries.get(&handle).map(|entry| entry.query.clone())
}

pub(super) fn load_tile_from_bytes(handle: u64, bytes: &[u8]) -> Option<Result<TileCoord, ()>> {
    let reg = lock_registry();
    let entry = reg.entries.get(&handle)?;
    // Mutate the shared TiledNavMesh3D in place via its interior lock. The
    // generation counter advances on success, so every observer holding the
    // same `Arc<TiledNavMesh3D>` (e.g. NavigationWorld::tiled_navmeshes) sees
    // the new tile set on the next read.
    Some(entry.tiled.load_tile_from_bytes(bytes).map_err(|_| ()))
}

pub(super) fn unload_tile(handle: u64, x: i32, z: i32) -> Option<bool> {
    let reg = lock_registry();
    let entry = reg.entries.get(&handle)?;
    Some(entry.tiled.unload_tile(TileCoord::new(x, z)))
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
