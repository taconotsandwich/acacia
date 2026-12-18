//! Fixture exports for the managed test suites, built only with the
//! `test-fixtures` feature.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use acacia_ecs::world::World;
use acacia_ffi_abi::{HandleTable, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use glam::Vec3;

use acacia_navigation3d::NavigationWorld3D;

struct TileBufferTable {
    table: HandleTable<Box<[u8]>>,
    by_ptr: BTreeMap<usize, (u64, usize)>,
}

impl TileBufferTable {
    const fn new() -> Self {
        Self {
            table: HandleTable::new(),
            by_ptr: BTreeMap::new(),
        }
    }

    fn store(&mut self, mut bytes: Box<[u8]>) -> Option<(*mut u8, u32)> {
        let len = bytes.len();
        let ptr = bytes.as_mut_ptr();
        let id = self.table.insert(bytes)?;
        self.by_ptr.insert(ptr as usize, (id, len));
        Some((ptr, len as u32))
    }

    fn release(&mut self, ptr: *mut u8, len: usize) -> bool {
        let Some(&(id, stored_len)) = self.by_ptr.get(&(ptr as usize)) else {
            return false;
        };
        if stored_len != len {
            return false;
        }
        self.by_ptr.remove(&(ptr as usize));
        self.table.remove(id).is_some()
    }
}

static TILE_BUFFERS: Mutex<TileBufferTable> = Mutex::new(TileBufferTable::new());

/// Tile width/height in cells used by the test-grid bake helper. Picked to
/// match the tile_size of 10.0 below (one cell per world unit) so the parent
/// grid below maps cleanly to integer tile coordinates.
const TEST_GRID_TILE_CELLS: usize = 10;
/// Tile_size argument the test-grid bake helper expects callers to pass to
/// `acacia_nav3d_tiled_create`. Hard-coded so the parent grid below covers the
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
/// free the returned pointer with [`acacia_nav3d_tiled_free_test_bytes`].
/// Returns `null` (and sets `out_len` to 0) when `(x, z)` lies outside the
/// supported range. `out_len` may be null (skipped).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_bake_test_grid_tile(x: i32, z: i32, out_len: Out<'_, u32>) -> *mut u8 {
    acacia_ffi_abi::guard(|| {
        let (ptr, len) = bake_test_grid_tile(x, z);
        out_len.write(len);
        ptr
    })
}

fn bake_test_grid_tile(x: i32, z: i32) -> (*mut u8, u32) {
    use acacia_navigation3d::tiled::{
        TileCoord,
        format::{NavMeshTile, write_tile},
    };

    if x < 0 || z < 0 || x as usize >= TEST_GRID_TILE_SPAN || z as usize >= TEST_GRID_TILE_SPAN {
        set_last_error("test grid tile coord out of range");
        return (std::ptr::null_mut(), 0);
    }

    let mesh = build_test_grid_nav_mesh();
    let tile = NavMeshTile::from_nav_mesh(&mesh, TileCoord::new(x, z), TEST_GRID_TILE_SIZE);
    let bytes = write_tile(&tile).into_boxed_slice();
    TILE_BUFFERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .store(bytes)
        .unwrap_or((std::ptr::null_mut(), 0))
}

fn build_test_grid_nav_mesh() -> acacia_navigation3d::nav_mesh::NavMesh3D {
    use acacia_navigation::area::AREA_WALKABLE;
    use acacia_navigation3d::bvh::NavBvh;
    use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};

    let total_cells = TEST_GRID_TILE_SPAN * TEST_GRID_TILE_CELLS;
    let mut vertices: Vec<Vec3> = Vec::with_capacity((total_cells + 1) * (total_cells + 1));
    for gz in 0..=total_cells {
        for gx in 0..=total_cells {
            vertices.push(Vec3::new(gx as f32, 0.0, gz as f32));
        }
    }
    let stride = total_cells + 1;
    let vidx = |x: usize, z: usize| -> u32 { (z * stride + x) as u32 };
    let mut polys: Vec<NavMeshPolygon3D> = Vec::with_capacity(total_cells * total_cells);
    let mut areas: Vec<u8> = Vec::with_capacity(total_cells * total_cells);
    let pidx = |x: usize, z: usize| -> u32 { (z * total_cells + x) as u32 };
    for gz in 0..total_cells {
        for gx in 0..total_cells {
            let mut vi = [NavMeshPolygon3D::SENTINEL; 6];
            vi[0] = vidx(gx, gz);
            vi[1] = vidx(gx + 1, gz);
            vi[2] = vidx(gx + 1, gz + 1);
            vi[3] = vidx(gx, gz + 1);
            let mut ns = [NavMeshPolygon3D::SENTINEL; 6];
            ns[0] = if gz > 0 {
                pidx(gx, gz - 1)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            ns[1] = if gx + 1 < total_cells {
                pidx(gx + 1, gz)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            ns[2] = if gz + 1 < total_cells {
                pidx(gx, gz + 1)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            ns[3] = if gx > 0 {
                pidx(gx - 1, gz)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            polys.push(NavMeshPolygon3D {
                vertex_indices: vi,
                neighbors: ns,
                vertex_count: 4,
                area: AREA_WALKABLE,
            });
            areas.push(AREA_WALKABLE);
        }
    }
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh3D::new(0);
    mesh.set_for_test(vertices, polys, areas, bvh);
    mesh
}

/// Free a buffer returned by [`acacia_nav3d_tiled_bake_test_grid_tile`].
///
/// Passing null, zero length, a wrong length, or an already-freed pointer is
/// rejected safely without undefined behavior.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_free_test_bytes(ptr: *mut u8, len: u32) {
    acacia_ffi_abi::guard(|| {
        if ptr.is_null() || len == 0 {
            return;
        }
        let _ = TILE_BUFFERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .release(ptr, len as usize);
    })
}

static WORLD_PACKAGES: OnceLock<fn(&mut World)> = OnceLock::new();

/// Set the install every transient test world runs once it exists, so its
/// packages register as they do in a game world. The runtime library sets it
/// when its test fixtures load; the first call wins.
pub fn install_world_packages_with(installer: fn(&mut World)) {
    let _ = WORLD_PACKAGES.set(installer);
}

/// Allocate a fresh `World`, populate it with a default `NavigationWorld3D`
/// resource and the installed packages, install it on the script thread-local
/// world pointer, and return an opaque handle. Returns zero if a world is
/// already pinned on this thread.
///
/// Intended only for cross-process test fixtures (the C# host-process
/// integration suite). Production callers route through
/// [`acacia_scripting_core::ffi::world_ptr::enter_world`] instead.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_world_install() -> u64 {
    acacia_ffi_abi::guard(|| {
        use acacia_scripting_core::ffi::world_ptr::install_owned_world;

        let mut world = Box::new(World::new());
        world.insert_resource(NavigationWorld3D::new());
        if let Some(install) = WORLD_PACKAGES.get() {
            install(&mut world);
        }
        install_owned_world(world).unwrap_or_else(|| {
            set_last_error("script world pointer already set");
            0
        })
    })
}

/// Register a bounded byte component in the installed integration-test world.
/// Returns its process-local type ID, or zero on invalid layout/world access.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_world_register_component(size: u32, alignment: u32) -> u32 {
    acacia_ffi_abi::guard(|| {
        use acacia_core::ComponentTypeId;
        if size == 0 || size > 1024 * 1024 || alignment > 64 {
            return 0;
        }
        let Ok(layout) = std::alloc::Layout::from_size_align(size as usize, alignment as usize) else {
            return 0;
        };
        acacia_scripting_core::ffi::access::write_world(|world| {
            let id = ComponentTypeId::next_dynamic();
            world
                .component_registry_mut()
                .register_by_id(id, layout, None, None, "IntegrationTestData");
            u32::try_from(id.value()).unwrap_or(0)
        })
        .unwrap_or(0)
    })
}

/// Tear down a world previously installed via
/// [`acacia_test_world_install`] on this thread. Clears the thread-local world
/// pointer and frees the world. Returns `false`, and frees nothing, for any
/// other value: zero, a handle that is not the world this thread pinned, or
/// when no world is pinned.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_test_world_uninstall(handle: u64) -> bool {
    acacia_ffi_abi::guard(|| acacia_scripting_core::ffi::world_ptr::uninstall_owned_world(handle))
}
