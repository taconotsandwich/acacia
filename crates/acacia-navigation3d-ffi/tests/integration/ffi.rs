//! FFI-surface tests for the 3D navigation exports.
//!
//! Each module here names the source module it covers. One further test holds
//! the domain FFI contract: the export table names every `#[unsafe(no_mangle)]` item
//! this crate declares, so an entry point added without a table row fails
//! here rather than silently falling out of the program image at link time.

use acacia_core::engine::{ToGlam, glam_slice};
use std::path::Path;

use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::bvh::NavBvh;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::tiled::{TileCoord, format::write_tile};
use acacia_navigation3d_ffi::DOMAIN_FFI_EXPORTS;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;

mod bake_tiled;
mod handle;
mod managed;
mod streaming;
mod world;

/// The fixture exports the source declares but the table lists only with the
/// `test-fixtures` feature.
const ERROR_INVALID_ARG: i32 = -2;
const ERROR_NO_WORLD: i32 = -3;
const ERROR_INVALID_HANDLE: i32 = -4;
const TRUNCATED: i32 = -1;
const FFI_FALSE: u8 = 0;
const FFI_TRUE: u8 = 1;
const FFI_ERROR: u8 = 255;

const TEST_FIXTURE_EXPORTS: [&str; 2] = [
    "acacia_nav3d_tiled_bake_test_grid_tile",
    "acacia_nav3d_tiled_free_test_bytes",
];

#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-navigation3d-ffi sources are readable");
    unregistered.sort();
    let expected: &[&str] = if cfg!(feature = "test-fixtures") {
        &[]
    } else {
        &TEST_FIXTURE_EXPORTS
    };
    assert_eq!(unregistered, expected, "unregistered navigation3d FFI exports");
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "acacia-navigation3d-ffi");
}

/// Serializes one 10x10 walkable grid tile at tile `(0, 0)` with a tile size
/// of 10.
fn grid_tile_bytes() -> Vec<u8> {
    let mut vertices: Vec<acacia_core::Vector3> = Vec::new();
    for z in 0..=10 {
        for x in 0..=10 {
            vertices.push(acacia_core::Vector3::new(x as f32, 0.0, z as f32));
        }
    }
    let vidx = |x: usize, z: usize| -> u32 { (z * 11 + x) as u32 };
    let mut polys: Vec<NavMeshPolygon3D> = Vec::new();
    let mut areas: Vec<u8> = Vec::new();
    let pidx = |x: usize, z: usize| -> u32 { (z * 10 + x) as u32 };
    for z in 0..10 {
        for x in 0..10 {
            let mut vi = [NavMeshPolygon3D::SENTINEL; 6];
            vi[0] = vidx(x, z);
            vi[1] = vidx(x + 1, z);
            vi[2] = vidx(x + 1, z + 1);
            vi[3] = vidx(x, z + 1);
            let mut ns = [NavMeshPolygon3D::SENTINEL; 6];
            ns[0] = if z > 0 {
                pidx(x, z - 1)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            ns[1] = if x < 9 {
                pidx(x + 1, z)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            ns[2] = if z < 9 {
                pidx(x, z + 1)
            } else {
                NavMeshPolygon3D::SENTINEL
            };
            ns[3] = if x > 0 {
                pidx(x - 1, z)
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
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices.to_glam(), polys, areas, bvh);
    write_tile(&acacia_navigation3d::engine::tile_from_nav_mesh(
        &mesh,
        TileCoord::new(0, 0),
        10.0,
    ))
}
