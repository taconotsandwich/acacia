use acacia_navigation::NavigationWorld;
use acacia_scripting_core::error_buffer::set_last_error;
use glam::Vec3;

/// Tile width/height in cells used by the test-grid bake helper. Picked to
/// match the tile_size of 10.0 below (one cell per world unit) so the parent
/// grid below maps cleanly to integer tile coordinates.
const TEST_GRID_TILE_CELLS: usize = 10;
/// Tile_size argument the test-grid bake helper expects callers to pass to
/// `acacia_tiled_nav_create`. Hard-coded so the parent grid below covers the
/// full coordinate range without overflow.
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
    let slice = unsafe { std::slice::from_raw_parts_mut(ptr, len as usize) };
    unsafe { drop(Box::from_raw(slice as *mut [u8])) };
}

/// Allocate a fresh `World`, populate it with a default `NavigationWorld`
/// resource, install it on the script thread-local world pointer, and return
/// the leaked pointer as an opaque handle. Returns zero if a world is
/// already pinned on this thread.
///
/// Intended only for cross-process test fixtures (the C# host-process
/// integration suite). Production callers route through
/// [`acacia_scripting_core::ffi::world_ptr::enter_world_ptr`] instead.
#[no_mangle]
pub extern "C" fn acacia_test_world_install() -> u64 {
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::world_ptr::set_world_ptr;

    let mut world = Box::new(World::new());
    world.insert_resource(NavigationWorld::new());
    let ptr = Box::into_raw(world);
    if !set_world_ptr(ptr) {
        unsafe {
            drop(Box::from_raw(ptr));
        }
        set_last_error("script world pointer already set");
        return 0;
    }
    ptr as u64
}

/// Tear down a world previously installed via
/// [`acacia_test_world_install`]. Clears the thread-local world pointer and
/// frees the leaked `Box<World>`. Returns `false` if `handle` is zero, does
/// not match the currently-pinned world, or no world is currently pinned.
///
/// # Safety
///
/// `handle` must be the value returned by [`acacia_test_world_install`] on
/// the same thread, or zero (in which case the call is a no-op).
#[no_mangle]
pub unsafe extern "C" fn acacia_test_world_uninstall(handle: u64) -> bool {
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::world_ptr::clear_world_ptr;

    if handle == 0 {
        return false;
    }
    if !clear_world_ptr() {
        return false;
    }
    let ptr = handle as *mut World;
    unsafe {
        drop(Box::from_raw(ptr));
    }
    true
}
