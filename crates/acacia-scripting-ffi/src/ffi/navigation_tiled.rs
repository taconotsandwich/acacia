//! Minimal FFI for [`acacia_navigation::TiledNavMesh`]. Exposes the small
//! surface needed for a script-side host to drive a tiled navmesh: create a
//! container, stream tile blobs in/out, and pathfind across the loaded set.
//!
//! Tiled navmesh instances are tracked in a process-global registry keyed
//! by an opaque `u64` handle so the C# side can hold a single integer
//! reference. The registry uses a [`Mutex`] for thread safety; lookups are
//! short-lived so contention is negligible. Each entry owns an
//! `Arc<TiledNavMeshQuery>` so finds are cheap and lock-free outside the
//! registry boundary.
//!
//! This module deliberately stops short of wiring tiled navmeshes into the
//! ECS world / `NavMeshAgent`. That requires per-agent tile-awareness which
//! is out of scope for v1 of tiled streaming.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use acacia_navigation::tiled::{TiledNavMesh, TiledNavMeshQuery};
use acacia_navigation::TileCoord;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::FfiVec3;
use glam::Vec3;

/// Status codes mirror the existing navigation FFI conventions.
const ERROR_INVALID_ARG: i32 = -2;
const ERROR_INVALID_HANDLE: i32 = -4;
const TRUNCATED: i32 = -1;

struct TiledEntry {
    /// The owning tiled navmesh. Mutated via `Arc::make_mut`-style replace on
    /// load/unload so existing queries see consistent snapshots while new
    /// ones pick up the change.
    tiled: Arc<TiledNavMesh>,
    /// Cached query engine over the current `tiled`. Replaced when the
    /// container is mutated so queries always observe the latest tile set.
    query: Arc<TiledNavMeshQuery>,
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

fn vec3_from_ffi(v: FfiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// Allocate a new tiled navmesh and return its opaque handle. Returns 0 if
/// `tile_size` is not strictly positive.
#[no_mangle]
pub extern "C" fn acacia_tiled_nav_create(tile_size: f32, agent_type_id: u32) -> u64 {
    if !(tile_size > 0.0) {
        set_last_error("tile_size must be > 0");
        return 0;
    }
    let tiled = TiledNavMesh::new(tile_size, agent_type_id);
    let arc = Arc::new(tiled);
    let query = Arc::new(TiledNavMeshQuery::new(arc.clone()));
    let mut reg = lock_registry();
    let id = reg.next_id;
    reg.next_id = reg.next_id.checked_add(1).unwrap_or(1);
    reg.entries.insert(id, TiledEntry { tiled: arc, query });
    id
}

/// Release the tiled navmesh identified by `handle`. No-op when the handle
/// is invalid.
#[no_mangle]
pub extern "C" fn acacia_tiled_nav_destroy(handle: u64) {
    if handle == 0 {
        return;
    }
    let mut reg = lock_registry();
    reg.entries.remove(&handle);
}

/// Load an ATIL-encoded tile blob into the tiled navmesh `handle`. The tile
/// coordinate is taken from the blob. Returns the tile's x coord on success
/// or a negative status code on error (the z coord is recovered by the
/// caller via a separate API if needed; v1 keeps the surface minimal).
///
/// # Safety
///
/// `bytes` must point to `len` readable bytes (or null when `len == 0`).
#[no_mangle]
pub unsafe extern "C" fn acacia_tiled_nav_load_tile_from_bytes(
    handle: u64,
    bytes: *const u8,
    len: u32,
) -> i32 {
    if handle == 0 || bytes.is_null() || len == 0 {
        return ERROR_INVALID_ARG;
    }
    let slice = unsafe { std::slice::from_raw_parts(bytes, len as usize) };
    let mut reg = lock_registry();
    let entry = match reg.entries.get_mut(&handle) {
        Some(e) => e,
        None => return ERROR_INVALID_HANDLE,
    };
    // Clone the inner TiledNavMesh, mutate it, then publish a fresh Arc.
    // Inexpensive: tiles are stored as `Arc<NavMeshTile>` so they reflog
    // rather than copy. Done this way to keep the public API immutable
    // (TiledNavMeshQuery holds an `Arc<TiledNavMesh>` and snapshots are
    // immutable from the query side).
    let mut next: TiledNavMesh =
        TiledNavMesh::new(entry.tiled.tile_size(), entry.tiled.agent_type_id());
    for coord in entry.tiled.loaded_tiles() {
        if let Some(tile) = entry.tiled.tile(coord) {
            next.load_tile(coord, tile.clone());
        }
    }
    let coord = match next.load_tile_from_bytes(slice) {
        Ok(c) => c,
        Err(_) => {
            set_last_error("failed to decode tile blob");
            return ERROR_INVALID_ARG;
        }
    };
    let arc = Arc::new(next);
    let query = Arc::new(TiledNavMeshQuery::new(arc.clone()));
    entry.tiled = arc;
    entry.query = query;
    coord.x
}

/// Unload the tile at `(x, z)` from the tiled navmesh. Returns true if the
/// tile was loaded and is now removed; false if it was not present or the
/// handle is invalid.
#[no_mangle]
pub extern "C" fn acacia_tiled_nav_unload_tile(handle: u64, x: i32, z: i32) -> bool {
    if handle == 0 {
        return false;
    }
    let mut reg = lock_registry();
    let entry = match reg.entries.get_mut(&handle) {
        Some(e) => e,
        None => return false,
    };
    let mut next: TiledNavMesh =
        TiledNavMesh::new(entry.tiled.tile_size(), entry.tiled.agent_type_id());
    let mut existed = false;
    for coord in entry.tiled.loaded_tiles() {
        if coord == TileCoord::new(x, z) {
            existed = true;
            continue;
        }
        if let Some(tile) = entry.tiled.tile(coord) {
            next.load_tile(coord, tile.clone());
        }
    }
    if existed {
        let arc = Arc::new(next);
        let query = Arc::new(TiledNavMeshQuery::new(arc.clone()));
        entry.tiled = arc;
        entry.query = query;
    }
    existed
}

/// Compute a cross-tile path. Mirrors the contract of
/// [`crate::ffi::navigation::acacia_nav_find_path`]: returns the number of
/// waypoints written, [`TRUNCATED`] when the buffer is too small (the slot
/// out_count is still set to the full waypoint count), or a negative status
/// code on error.
///
/// # Safety
///
/// `out_waypoints` may be null when `out_capacity == 0`; otherwise must be
/// valid for `out_capacity` `FfiVec3` elements. Other out-pointers may be
/// null (skipped).
#[no_mangle]
pub unsafe extern "C" fn acacia_tiled_nav_find_path(
    handle: u64,
    start: FfiVec3,
    goal: FfiVec3,
    out_waypoints: *mut FfiVec3,
    out_capacity: u32,
    out_count: *mut u32,
    out_is_complete: *mut u8,
    out_total_length: *mut f32,
) -> i32 {
    if handle == 0 {
        return ERROR_INVALID_HANDLE;
    }
    let query = {
        let reg = lock_registry();
        match reg.entries.get(&handle) {
            Some(e) => e.query.clone(),
            None => return ERROR_INVALID_HANDLE,
        }
    };
    let path = query.find_path(vec3_from_ffi(start), vec3_from_ffi(goal));
    let waypoints = path.waypoints();
    let total = waypoints.len() as u32;
    let writeable = total.min(out_capacity);
    if !out_waypoints.is_null() && writeable > 0 {
        for (i, w) in waypoints.iter().take(writeable as usize).enumerate() {
            unsafe {
                *out_waypoints.add(i) = FfiVec3 {
                    x: w.x,
                    y: w.y,
                    z: w.z,
                };
            }
        }
    }
    if !out_count.is_null() {
        unsafe { *out_count = total };
    }
    if !out_is_complete.is_null() {
        unsafe { *out_is_complete = path.is_complete() as u8 };
    }
    if !out_total_length.is_null() {
        unsafe { *out_total_length = path.total_length() };
    }
    if total > out_capacity {
        TRUNCATED
    } else {
        writeable as i32
    }
}

/// Tile width/height in cells used by the test-grid bake helper. Picked to
/// match the tile_size of 10.0 below (one cell per world unit) so the parent
/// grid below maps cleanly to integer tile coordinates.
const TEST_GRID_TILE_CELLS: usize = 10;
/// Tile_size argument the test-grid bake helper expects callers to pass to
/// [`acacia_tiled_nav_create`]. Hard-coded so the parent grid below covers
/// the full coordinate range without overflow.
const TEST_GRID_TILE_SIZE: f32 = 10.0;
/// Number of tile slots along each axis covered by the parent grid the bake
/// helper carves up. Picked to comfortably cover the cross-tile and
/// buffer-doubling integration scenarios.
const TEST_GRID_TILE_SPAN: usize = 8;

/// Build a single walkable grid tile at `(x, z)` (tile coordinates),
/// serialize it to ATIL bytes, and return a leaked-Box `(ptr, len)` pair.
/// Tiles are carved out of a shared parent grid spanning
/// `[0, TEST_GRID_TILE_SPAN)` along both axes, so any two adjacent tiles
/// produced by this helper agree on their shared-edge portal records.
///
/// Used by the C# test suite as a fixture-generation helper. Caller MUST
/// free the returned pointer with [`acacia_tiled_nav_free_test_bytes`].
/// Returns `null` (and leaves `out_len` at 0) when `(x, z)` lies outside the
/// supported range.
///
/// # Safety
///
/// `out_len` must be a valid writable `*mut u32` (caller-allocated).
#[no_mangle]
pub unsafe extern "C" fn acacia_tiled_nav_bake_test_grid_tile(
    x: i32,
    z: i32,
    out_len: *mut u32,
) -> *mut u8 {
    use acacia_navigation::tiled::{write_tile, NavMeshTile, TileCoord};

    if !out_len.is_null() {
        unsafe { *out_len = 0 };
    }
    if x < 0 || z < 0 || x as usize >= TEST_GRID_TILE_SPAN || z as usize >= TEST_GRID_TILE_SPAN {
        set_last_error("test grid tile coord out of range");
        return std::ptr::null_mut();
    }

    let mesh = build_test_grid_navmesh();
    let tile = NavMeshTile::from_navmesh(&mesh, TileCoord::new(x, z), TEST_GRID_TILE_SIZE);
    let bytes = write_tile(&tile);

    let len = bytes.len() as u32;
    let boxed: Box<[u8]> = bytes.into_boxed_slice();
    let ptr = Box::into_raw(boxed) as *mut u8;
    if !out_len.is_null() {
        unsafe { *out_len = len };
    }
    ptr
}

fn build_test_grid_navmesh() -> acacia_navigation::navmesh::NavMesh {
    use acacia_navigation::area::AREA_WALKABLE;
    use acacia_navigation::bvh::NavBvh;
    use acacia_navigation::navmesh::{NavMesh, NavMeshPolygon};

    let total_cells = TEST_GRID_TILE_SPAN * TEST_GRID_TILE_CELLS;
    let mut vertices: Vec<Vec3> = Vec::with_capacity((total_cells + 1) * (total_cells + 1));
    for gz in 0..=total_cells {
        for gx in 0..=total_cells {
            vertices.push(Vec3::new(gx as f32, 0.0, gz as f32));
        }
    }
    let stride = total_cells + 1;
    let vidx = |x: usize, z: usize| -> u32 { (z * stride + x) as u32 };
    let mut polys: Vec<NavMeshPolygon> = Vec::with_capacity(total_cells * total_cells);
    let mut areas: Vec<u8> = Vec::with_capacity(total_cells * total_cells);
    let pidx = |x: usize, z: usize| -> u32 { (z * total_cells + x) as u32 };
    for gz in 0..total_cells {
        for gx in 0..total_cells {
            let mut vi = [NavMeshPolygon::SENTINEL; 6];
            vi[0] = vidx(gx, gz);
            vi[1] = vidx(gx + 1, gz);
            vi[2] = vidx(gx + 1, gz + 1);
            vi[3] = vidx(gx, gz + 1);
            let mut ns = [NavMeshPolygon::SENTINEL; 6];
            ns[0] = if gz > 0 {
                pidx(gx, gz - 1)
            } else {
                NavMeshPolygon::SENTINEL
            };
            ns[1] = if gx + 1 < total_cells {
                pidx(gx + 1, gz)
            } else {
                NavMeshPolygon::SENTINEL
            };
            ns[2] = if gz + 1 < total_cells {
                pidx(gx, gz + 1)
            } else {
                NavMeshPolygon::SENTINEL
            };
            ns[3] = if gx > 0 {
                pidx(gx - 1, gz)
            } else {
                NavMeshPolygon::SENTINEL
            };
            polys.push(NavMeshPolygon {
                vertex_indices: vi,
                neighbors: ns,
                vertex_count: 4,
                area: AREA_WALKABLE,
            });
            areas.push(AREA_WALKABLE);
        }
    }
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh::new(0);
    mesh.set_for_test(vertices, polys, areas, bvh);
    mesh
}

/// Free a buffer returned by [`acacia_tiled_nav_bake_test_grid_tile`].
///
/// # Safety
///
/// `ptr` must be the exact pointer returned by the bake helper and `len` the
/// exact length reported. Passing anything else is undefined behavior.
#[no_mangle]
pub unsafe extern "C" fn acacia_tiled_nav_free_test_bytes(ptr: *mut u8, len: u32) {
    if ptr.is_null() || len == 0 {
        return;
    }
    let slice = std::slice::from_raw_parts_mut(ptr, len as usize);
    drop(Box::from_raw(slice as *mut [u8]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_returns_nonzero_handle() {
        let h = acacia_tiled_nav_create(10.0, 0);
        assert_ne!(h, 0);
        acacia_tiled_nav_destroy(h);
    }

    #[test]
    fn create_rejects_bad_tile_size() {
        let h = acacia_tiled_nav_create(0.0, 0);
        assert_eq!(h, 0);
        let h = acacia_tiled_nav_create(-1.0, 0);
        assert_eq!(h, 0);
    }

    #[test]
    fn destroy_invalid_handle_is_noop() {
        acacia_tiled_nav_destroy(0);
        acacia_tiled_nav_destroy(u64::MAX);
    }

    #[test]
    fn unload_missing_tile_returns_false() {
        let h = acacia_tiled_nav_create(10.0, 0);
        let removed = acacia_tiled_nav_unload_tile(h, 7, 7);
        assert!(!removed);
        acacia_tiled_nav_destroy(h);
    }

    #[test]
    fn find_path_returns_error_for_invalid_handle() {
        unsafe {
            let zero = FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let rc = acacia_tiled_nav_find_path(
                0,
                zero,
                zero,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            assert_eq!(rc, ERROR_INVALID_HANDLE);
        }
    }

    /// End-to-end smoke test: build a small grid mesh, split into one tile,
    /// serialize, load via the FFI bytes path, then pathfind.
    #[test]
    fn load_then_find_path_via_ffi() {
        use acacia_navigation::area::AREA_WALKABLE;
        use acacia_navigation::bvh::NavBvh;
        use acacia_navigation::navmesh::{NavMesh, NavMeshPolygon};
        use acacia_navigation::tiled::{write_tile, NavMeshTile, TileCoord};

        // Build a single 10x10 grid mesh as one tile.
        let mut vertices: Vec<glam::Vec3> = Vec::new();
        for z in 0..=10 {
            for x in 0..=10 {
                vertices.push(glam::Vec3::new(x as f32, 0.0, z as f32));
            }
        }
        let vidx = |x: usize, z: usize| -> u32 { (z * 11 + x) as u32 };
        let mut polys: Vec<NavMeshPolygon> = Vec::new();
        let mut areas: Vec<u8> = Vec::new();
        let pidx = |x: usize, z: usize| -> u32 { (z * 10 + x) as u32 };
        for z in 0..10 {
            for x in 0..10 {
                let mut vi = [NavMeshPolygon::SENTINEL; 6];
                vi[0] = vidx(x, z);
                vi[1] = vidx(x + 1, z);
                vi[2] = vidx(x + 1, z + 1);
                vi[3] = vidx(x, z + 1);
                let mut ns = [NavMeshPolygon::SENTINEL; 6];
                ns[0] = if z > 0 {
                    pidx(x, z - 1)
                } else {
                    NavMeshPolygon::SENTINEL
                };
                ns[1] = if x < 9 {
                    pidx(x + 1, z)
                } else {
                    NavMeshPolygon::SENTINEL
                };
                ns[2] = if z < 9 {
                    pidx(x, z + 1)
                } else {
                    NavMeshPolygon::SENTINEL
                };
                ns[3] = if x > 0 {
                    pidx(x - 1, z)
                } else {
                    NavMeshPolygon::SENTINEL
                };
                polys.push(NavMeshPolygon {
                    vertex_indices: vi,
                    neighbors: ns,
                    vertex_count: 4,
                    area: AREA_WALKABLE,
                });
                areas.push(AREA_WALKABLE);
            }
        }
        let bvh = NavBvh::build(&polys, &vertices);
        let mut mesh = NavMesh::new(0);
        mesh.set_for_test(vertices, polys, areas, bvh);
        let tile = NavMeshTile::from_navmesh(&mesh, TileCoord::new(0, 0), 10.0);
        let bytes = write_tile(&tile);

        let h = acacia_tiled_nav_create(10.0, 0);
        assert_ne!(h, 0);
        let rc =
            unsafe { acacia_tiled_nav_load_tile_from_bytes(h, bytes.as_ptr(), bytes.len() as u32) };
        assert!(rc >= 0, "load failed: {}", rc);

        let mut waypoints = [FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }; 8];
        let mut count: u32 = 0;
        let mut complete: u8 = 0;
        let mut length: f32 = 0.0;
        let written = unsafe {
            acacia_tiled_nav_find_path(
                h,
                FfiVec3 {
                    x: 1.5,
                    y: 0.0,
                    z: 1.5,
                },
                FfiVec3 {
                    x: 8.5,
                    y: 0.0,
                    z: 8.5,
                },
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                &mut count,
                &mut complete,
                &mut length,
            )
        };
        assert!(written > 0, "path was empty (rc={})", written);
        assert!(complete == 1);
        assert!(length > 0.0);

        let unloaded = acacia_tiled_nav_unload_tile(h, 0, 0);
        assert!(unloaded);
        acacia_tiled_nav_destroy(h);
    }

    /// Round-trip the test bake helper: it must return a non-empty buffer
    /// that decodes back into the tiled navmesh.
    #[test]
    fn bake_test_grid_tile_loads_into_tiled_nav() {
        unsafe {
            let mut len: u32 = 0;
            let ptr = acacia_tiled_nav_bake_test_grid_tile(0, 0, &mut len);
            assert!(!ptr.is_null());
            assert!(len > 0);

            let h = acacia_tiled_nav_create(10.0, 0);
            assert_ne!(h, 0);
            let rc = acacia_tiled_nav_load_tile_from_bytes(h, ptr, len);
            assert!(rc >= 0, "load failed: {}", rc);

            // Cleanup
            acacia_tiled_nav_destroy(h);
            acacia_tiled_nav_free_test_bytes(ptr, len);
        }
    }

    /// Two adjacent tiles produced by the bake helper must support a path
    /// that crosses the tile boundary.
    #[test]
    fn bake_test_grid_tile_supports_cross_tile_path() {
        unsafe {
            let mut len0: u32 = 0;
            let p0 = acacia_tiled_nav_bake_test_grid_tile(0, 0, &mut len0);
            let mut len1: u32 = 0;
            let p1 = acacia_tiled_nav_bake_test_grid_tile(1, 0, &mut len1);
            assert!(!p0.is_null() && !p1.is_null());

            let h = acacia_tiled_nav_create(10.0, 0);
            assert!(acacia_tiled_nav_load_tile_from_bytes(h, p0, len0) >= 0);
            assert!(acacia_tiled_nav_load_tile_from_bytes(h, p1, len1) >= 0);

            let mut waypoints = [FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            }; 64];
            let mut count: u32 = 0;
            let mut complete: u8 = 0;
            let mut length: f32 = 0.0;
            let rc = acacia_tiled_nav_find_path(
                h,
                FfiVec3 {
                    x: 1.5,
                    y: 0.0,
                    z: 5.0,
                },
                FfiVec3 {
                    x: 18.5,
                    y: 0.0,
                    z: 5.0,
                },
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                &mut count,
                &mut complete,
                &mut length,
            );
            assert!(rc > 0, "cross-tile path failed: rc={}", rc);
            assert_eq!(complete, 1);
            assert!(length > 10.0);

            acacia_tiled_nav_destroy(h);
            acacia_tiled_nav_free_test_bytes(p0, len0);
            acacia_tiled_nav_free_test_bytes(p1, len1);
        }
    }

    #[test]
    fn free_test_bytes_handles_null_and_zero_safely() {
        unsafe {
            acacia_tiled_nav_free_test_bytes(std::ptr::null_mut(), 0);
            acacia_tiled_nav_free_test_bytes(std::ptr::null_mut(), 42);
        }
    }
}
