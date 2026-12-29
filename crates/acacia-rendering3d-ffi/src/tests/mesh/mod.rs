use super::*;
use acacia_core::AssetState;
use acacia_ecs::world::World;
use acacia_ffi_abi::{Out, out_value};
use acacia_loader::AssetServer;
use acacia_mesh::{Mesh, MeshLoader, MeshVertexAttributes};
use acacia_render3d::RuntimeMeshRegistry;
use acacia_render3d::engine::runtime_mesh_handle_from_bits;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use crate::ffi_types::FfiRuntimeMeshInfo;

fn setup_world() -> World {
    let mut world = World::new();
    let mut server = AssetServer::new();
    server.register_loader(MeshLoader);
    world.insert_resource(server);
    world.insert_resource(RuntimeMeshRegistry::new());
    world
}

#[test]
fn create_primitive_registers_renderable_mesh() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = acacia_mesh_create_primitive(PRIMITIVE_KIND_CUBE, 0, 0, Some(&bytes));
        assert_eq!(status, StatusCode::Ok);

        let asset_id = AssetId::from_uuid(id);
        scope.with_mut(|world| {
            let server = world.get_resource::<AssetServer>().unwrap();
            let handle = server.get_handle::<Mesh>(asset_id).expect("handle exists");
            assert_eq!(handle.state(), AssetState::Loaded);
            let mesh = handle.get().expect("mesh loaded");
            assert_eq!(mesh.vertex_count(), 24);
            assert_eq!(mesh.index_count(), 36);
        });
    })
    .expect("no world is bound");
}

#[test]
fn create_primitive_sphere_uses_subdivisions() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = acacia_mesh_create_primitive(PRIMITIVE_KIND_SPHERE, 16, 8, Some(&bytes));
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let server = world.get_resource::<AssetServer>().unwrap();
            let handle = server
                .get_handle::<Mesh>(AssetId::from_uuid(id))
                .expect("handle exists");
            assert_eq!(handle.state(), AssetState::Loaded);
            assert_eq!(handle.get().unwrap().vertex_count(), (16 + 1) * (8 + 1));
        });
    })
    .expect("no world is bound");
}

#[test]
fn create_primitive_plane_registers_renderable_mesh() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = acacia_mesh_create_primitive(PRIMITIVE_KIND_PLANE, 0, 0, Some(&bytes));
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let server = world.get_resource::<AssetServer>().unwrap();
            let handle = server
                .get_handle::<Mesh>(AssetId::from_uuid(id))
                .expect("handle exists");
            assert_eq!(handle.state(), AssetState::Loaded);
            let mesh = handle.get().expect("mesh loaded");
            assert_eq!(mesh.vertex_count(), 4);
            assert_eq!(mesh.index_count(), 6);
        });
    })
    .expect("no world is bound");
}

#[test]
fn create_primitive_rejects_unknown_kind() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = acacia_mesh_create_primitive(99, 0, 0, Some(&bytes));
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn create_primitive_rejects_null_pointer() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let status = acacia_mesh_create_primitive(PRIMITIVE_KIND_CUBE, 0, 0, None);
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "asset_id_ptr: null pointer");
    })
    .expect("no world is bound");
}

// -- RuntimeMesh FFI ---------------------------------------------------

fn triangle() -> (Vec<f32>, Vec<f32>, Vec<f32>, Vec<u32>) {
    let positions = vec![
        0.0, 0.0, 0.0, // v0
        1.0, 0.0, 0.0, // v1
        0.0, 2.0, 0.0, // v2
    ];
    let normals = vec![
        0.0, 0.0, 1.0, //
        0.0, 0.0, 1.0, //
        0.0, 0.0, 1.0, //
    ];
    let uvs = vec![
        0.0, 0.0, //
        1.0, 0.0, //
        0.0, 1.0, //
    ];
    let indices = vec![0u32, 1, 2];
    (positions, normals, uvs, indices)
}

fn create_triangle() -> (StatusCode, u64) {
    let (positions, normals, uvs, indices) = triangle();
    out_value(|out_handle| {
        // SAFETY: each channel pointer is a live array holding its count of elements.
        unsafe {
            acacia_runtime_mesh_create(
                positions.as_ptr(),
                3,
                normals.as_ptr(),
                3,
                uvs.as_ptr(),
                3,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                indices.len() as u32,
                out_handle,
            )
        }
    })
}

fn update_triangle(handle: u64) -> StatusCode {
    let (positions, normals, uvs, indices) = triangle();
    // SAFETY: each channel pointer is a live array holding its count of elements.
    unsafe {
        acacia_runtime_mesh_update(
            handle,
            positions.as_ptr(),
            3,
            normals.as_ptr(),
            3,
            uvs.as_ptr(),
            3,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            indices.as_ptr(),
            indices.len() as u32,
        )
    }
}

fn blank_info() -> FfiRuntimeMeshInfo {
    FfiRuntimeMeshInfo {
        vertex_count: 0,
        index_count: 0,
        bounds_min_x: 0.0,
        bounds_min_y: 0.0,
        bounds_min_z: 0.0,
        bounds_max_x: 0.0,
        bounds_max_y: 0.0,
        bounds_max_z: 0.0,
    }
}

#[test]
fn runtime_mesh_create_stores_in_registry_without_touching_asset_server() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let (status, handle) = create_triangle();
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(handle, 0);

        let mut info = blank_info();
        let info_status = acacia_runtime_mesh_get_info(handle, Out::from(&mut info));
        assert_eq!(info_status, StatusCode::Ok);
        assert_eq!(info.vertex_count, 3);
        assert_eq!(info.index_count, 3);
        assert_eq!(
            [info.bounds_min_x, info.bounds_min_y, info.bounds_min_z],
            [0.0, 0.0, 0.0]
        );
        assert_eq!(
            [info.bounds_max_x, info.bounds_max_y, info.bounds_max_z],
            [1.0, 2.0, 0.0]
        );

        scope.with_mut(|world| {
            let registry = world.get_resource::<RuntimeMeshRegistry>().unwrap();
            let entry = registry
                .get(runtime_mesh_handle_from_bits(handle).unwrap())
                .expect("live entry");
            assert_eq!(entry.revision(), 1);
            assert_eq!(
                acacia_mesh::engine::vertex_format(entry.mesh()),
                MeshVertexAttributes::PositionNormalUV
            );
            assert_eq!(entry.mesh().tangents().len(), 3, "normals + uvs auto-generate tangents");
        });
        let type_name = <Mesh as acacia_core::Asset>::TYPE_NAME;
        // SAFETY: `type_name` is a live UTF-8 string of the passed byte length.
        let resident = unsafe {
            acacia_scripting_ffi::ffi::asset::acacia_asset_resident_count(type_name.as_ptr(), type_name.len() as i32)
        };
        assert_eq!(resident, 0, "RuntimeMesh must never register entries in AssetServer");
    })
    .expect("no world is bound");
}

#[test]
fn runtime_mesh_create_round_trips_colors_and_explicit_tangents() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let (positions, normals, uvs, indices) = triangle();
        let colors = [
            1.0f32, 0.0, 0.0, 1.0, //
            0.0, 1.0, 0.0, 1.0, //
            0.0, 0.0, 1.0, 1.0, //
        ];
        let tangents = [
            1.0f32, 0.0, 0.0, -1.0, //
            1.0, 0.0, 0.0, -1.0, //
            1.0, 0.0, 0.0, -1.0, //
        ];
        let (status, handle) = out_value(|out_handle| {
            // SAFETY: each channel pointer is a live array holding its count of elements.
            unsafe {
                acacia_runtime_mesh_create(
                    positions.as_ptr(),
                    3,
                    normals.as_ptr(),
                    3,
                    uvs.as_ptr(),
                    3,
                    colors.as_ptr(),
                    3,
                    tangents.as_ptr(),
                    3,
                    indices.as_ptr(),
                    3,
                    out_handle,
                )
            }
        });
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let registry = world.get_resource::<RuntimeMeshRegistry>().unwrap();
            let mesh = registry
                .get(runtime_mesh_handle_from_bits(handle).unwrap())
                .unwrap()
                .mesh();
            assert_eq!(mesh.colors().len(), 3);
            assert_eq!(mesh.colors()[2], acacia_core::Color::new(0.0, 0.0, 1.0, 1.0));
            assert_eq!(mesh.tangents(), &[[1.0, 0.0, 0.0, -1.0]; 3]);
        });
    })
    .expect("no world is bound");
}

#[test]
fn runtime_mesh_update_replaces_geometry_and_bumps_revision() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let (status, handle) = create_triangle();
        assert_eq!(status, StatusCode::Ok);

        let positions = [
            -1.0f32, -1.0, 0.0, //
            3.0, -1.0, 0.0, //
            3.0, 5.0, 0.0, //
            -1.0, 5.0, 0.0, //
        ];
        let normals = [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
        let uvs = [0.0f32, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
        let indices = [0u32, 1, 2, 2, 3, 0];
        // SAFETY: each channel pointer is a live array holding its count of elements.
        let status = unsafe {
            acacia_runtime_mesh_update(
                handle,
                positions.as_ptr(),
                4,
                normals.as_ptr(),
                4,
                uvs.as_ptr(),
                4,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                6,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let mut info = blank_info();
        let info_status = acacia_runtime_mesh_get_info(handle, Out::from(&mut info));
        assert_eq!(info_status, StatusCode::Ok);
        assert_eq!(info.vertex_count, 4);
        assert_eq!(info.index_count, 6);
        assert_eq!(
            [info.bounds_min_x, info.bounds_min_y, info.bounds_min_z],
            [-1.0, -1.0, 0.0]
        );
        assert_eq!(
            [info.bounds_max_x, info.bounds_max_y, info.bounds_max_z],
            [3.0, 5.0, 0.0]
        );

        scope.with_mut(|world| {
            let registry = world.get_resource::<RuntimeMeshRegistry>().unwrap();
            let entry = registry
                .get(runtime_mesh_handle_from_bits(handle).unwrap())
                .expect("live entry");
            assert_eq!(entry.revision(), 2);
            assert!(registry.change_revision() >= 1);
        });
    })
    .expect("no world is bound");
}

#[test]
fn runtime_mesh_destroy_invalidates_handle_and_rejects_reuse() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let (status, handle) = create_triangle();
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(acacia_runtime_mesh_destroy(handle), StatusCode::Ok);

        scope.with_mut(|world| {
            let registry = world.get_resource::<RuntimeMeshRegistry>().unwrap();
            assert!(registry.is_empty());
        });

        let mut info = blank_info();
        assert_eq!(
            acacia_runtime_mesh_get_info(handle, Out::from(&mut info)),
            StatusCode::InvalidArgument
        );
        assert_eq!(update_triangle(handle), StatusCode::InvalidArgument);
        assert_eq!(acacia_runtime_mesh_destroy(handle), StatusCode::InvalidArgument);
        assert_eq!(acacia_runtime_mesh_destroy(0), StatusCode::InvalidArgument);
        assert_eq!(
            acacia_runtime_mesh_get_info(handle, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_info: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn runtime_mesh_validation_rejects_bad_geometry_and_non_finite_data() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let positions = [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let bad_index = [0u32, 1, 9];
        let (status, _) = out_value(|out_handle| {
            // SAFETY: pointers are live arrays matching counts.
            unsafe {
                acacia_runtime_mesh_create(
                    positions.as_ptr(),
                    3,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    bad_index.as_ptr(),
                    3,
                    out_handle,
                )
            }
        });
        assert_eq!(status, StatusCode::InvalidArgument);

        let non_triangular = [0u32, 1];
        let (status, _) = out_value(|out_handle| {
            // SAFETY: pointers are live arrays matching counts.
            unsafe {
                acacia_runtime_mesh_create(
                    positions.as_ptr(),
                    3,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    non_triangular.as_ptr(),
                    2,
                    out_handle,
                )
            }
        });
        assert_eq!(status, StatusCode::InvalidArgument);

        let nan_positions = [f32::NAN, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = [0u32, 1, 2];
        let (status, _) = out_value(|out_handle| {
            // SAFETY: pointers are live arrays matching counts.
            unsafe {
                acacia_runtime_mesh_create(
                    nan_positions.as_ptr(),
                    3,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    indices.as_ptr(),
                    3,
                    out_handle,
                )
            }
        });
        assert_eq!(status, StatusCode::InvalidArgument);

        let short_normals = [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0];
        let (status, _) = out_value(|out_handle| {
            // SAFETY: pointers are live arrays matching counts.
            unsafe {
                acacia_runtime_mesh_create(
                    positions.as_ptr(),
                    3,
                    short_normals.as_ptr(),
                    2,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    indices.as_ptr(),
                    3,
                    out_handle,
                )
            }
        });
        assert_eq!(status, StatusCode::InvalidArgument);

        // SAFETY: out_handle is null, rejected up front before reading buffers.
        let status = unsafe {
            acacia_runtime_mesh_create(
                positions.as_ptr(),
                3,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                3,
                Out::null(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_handle: null pointer");

        scope.with_mut(|world| {
            assert!(world.get_resource::<RuntimeMeshRegistry>().unwrap().is_empty());
        });
    })
    .expect("no world is bound");
}

#[test]
fn generate_normals_works_without_world_and_validates_inputs() {
    crate::register();
    let positions = [
        0.0f32, 0.0, 0.0, //
        1.0, 0.0, 0.0, //
        0.0, 1.0, 0.0, //
        0.0, 0.0, 1.0, //
    ];
    let indices = [0u32, 1, 2, 0, 2, 3];
    let mut out = [0.0f32; 12];

    // Works with no bound world pointer.
    // SAFETY: arrays hold the element counts passed.
    let status = unsafe {
        acacia_runtime_mesh_generate_normals(positions.as_ptr(), 4, indices.as_ptr(), 6, out.as_mut_ptr(), 4)
    };
    assert_eq!(status, StatusCode::Ok);
    let n0 = glam::Vec3::new(out[0], out[1], out[2]);
    let expected_shared = glam::Vec3::new(1.0, 0.0, 1.0).normalize();
    assert!((n0 - expected_shared).length() < 1e-5, "got {n0:?}");
    let n1 = glam::Vec3::new(out[3], out[4], out[5]);
    assert!((n1 - glam::Vec3::Z).length() < 1e-5, "got {n1:?}");
    let n3 = glam::Vec3::new(out[9], out[10], out[11]);
    assert!((n3 - glam::Vec3::X).length() < 1e-5, "got {n3:?}");

    // Mismatched output buffer count fails.
    // SAFETY: out holds 12 floats (>= 2 * 3).
    let status = unsafe {
        acacia_runtime_mesh_generate_normals(positions.as_ptr(), 4, indices.as_ptr(), 6, out.as_mut_ptr(), 2)
    };
    assert_eq!(status, StatusCode::InvalidArgument);

    // Null output buffer with count fails.
    // SAFETY: null output rejected by out_slice.
    let status = unsafe {
        acacia_runtime_mesh_generate_normals(positions.as_ptr(), 4, indices.as_ptr(), 6, std::ptr::null_mut(), 4)
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_normals_ptr: null pointer with length 4");

    // Non-finite position fails.
    let bad_positions = [f32::INFINITY, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
    let tri = [0u32, 1, 2];
    // SAFETY: arrays hold the counts passed.
    let status = unsafe {
        acacia_runtime_mesh_generate_normals(bad_positions.as_ptr(), 3, tri.as_ptr(), 3, out.as_mut_ptr(), 3)
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

mod channels;
