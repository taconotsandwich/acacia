//! Tile fixture exports for the managed test suites, built only with the
//! `test-fixtures` feature.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use acacia_core::Vector3;
use acacia_core::engine::glam_slice;
use acacia_ffi_abi::{HandleTable, Out};
use acacia_scripting_core::error_buffer::set_last_error;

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
    use acacia_navigation3d::tiled::{TileCoord, format::write_tile};

    if x < 0 || z < 0 || x as usize >= TEST_GRID_TILE_SPAN || z as usize >= TEST_GRID_TILE_SPAN {
        set_last_error("test grid tile coord out of range");
        return (std::ptr::null_mut(), 0);
    }

    let mesh = build_test_grid_nav_mesh();
    let tile = acacia_navigation3d::engine::tile_from_nav_mesh(&mesh, TileCoord::new(x, z), TEST_GRID_TILE_SIZE);
    let bytes = write_tile(&tile).into_boxed_slice();
    TILE_BUFFERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .store(bytes)
        .unwrap_or((std::ptr::null_mut(), 0))
}

fn build_test_grid_nav_mesh() -> acacia_navigation3d::nav_mesh::NavMesh3D {
    use acacia_navigation::agent_type::NavAgentTypeId;
    use acacia_navigation::area::AREA_WALKABLE;
    use acacia_navigation3d::bvh::NavBvh;
    use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};

    let total_cells = TEST_GRID_TILE_SPAN * TEST_GRID_TILE_CELLS;
    let mut vertices: Vec<Vector3> = Vec::with_capacity((total_cells + 1) * (total_cells + 1));
    for gz in 0..=total_cells {
        for gx in 0..=total_cells {
            vertices.push(Vector3::new(gx as f32, 0.0, gz as f32));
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
    let bvh = NavBvh::build(&polys, glam_slice(&vertices));
    let mut mesh = NavMesh3D::new(NavAgentTypeId::default());
    mesh.set_for_test(glam_slice(&vertices).to_vec(), polys, areas, bvh);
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
