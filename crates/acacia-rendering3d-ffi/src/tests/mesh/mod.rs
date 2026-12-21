use super::*;
use acacia_core::AssetState;
use acacia_ecs::world::World;
use acacia_loader::AssetServer;
use acacia_mesh::encode_mesh;
use acacia_mesh::{Mesh, MeshLoader, MeshVertexAttributes};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::data::{MeshChannels, build_mesh_from_channels};

fn setup_world() -> World {
    let mut world = World::new();
    let mut server = AssetServer::new();
    server.register_loader(MeshLoader);
    world.insert_resource(server);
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

// -- generic Mesh.Create / Update / Release ----------------------------

/// A minimal single-triangle position+normal+uv mesh used by the
/// create/update/release tests.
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

fn create_triangle(asset_bytes: &[u8; 16]) -> StatusCode {
    let (positions, normals, uvs, indices) = triangle();
    // SAFETY: each channel pointer is a live array holding its count of elements.
    unsafe {
        acacia_mesh_create_from_data(
            Some(asset_bytes),
            positions.as_ptr(),
            3,
            normals.as_ptr(),
            3,
            uvs.as_ptr(),
            3,
            std::ptr::null(),
            0,
            indices.as_ptr(),
            indices.len() as u32,
        )
    }
}

#[test]
fn create_from_data_round_trips_geometry_and_bounds() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        assert_eq!(create_triangle(&bytes), StatusCode::Ok);

        scope.with_mut(|world| {
            let server = world.get_resource::<AssetServer>().unwrap();
            let handle = server
                .get_handle::<Mesh>(AssetId::from_uuid(id))
                .expect("handle exists");
            assert_eq!(handle.state(), AssetState::Loaded);
            let mesh = handle.get().expect("mesh loaded");
            assert_eq!(mesh.vertex_count(), 3);
            assert_eq!(mesh.index_count(), 3);
            assert_eq!(
                acacia_mesh::engine::vertex_format(&mesh),
                MeshVertexAttributes::PositionNormalUV
            );
            // Bounds are computed engine-side from the supplied positions.
            assert_eq!(mesh.bounds().min, glam::Vec3::new(0.0, 0.0, 0.0));
            assert_eq!(mesh.bounds().max, glam::Vec3::new(1.0, 2.0, 0.0));
        });
    })
    .expect("no world is bound");
}

#[test]
fn create_from_data_derives_vertex_format_from_channels() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        // Positions only -> MeshVertexAttributes::Position.
        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = [0u32, 1, 2];
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        // SAFETY: each channel pointer is a live array holding its count of elements.
        let status = unsafe {
            acacia_mesh_create_from_data(
                Some(&bytes),
                positions.as_ptr(),
                3,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                3,
            )
        };
        assert_eq!(status, StatusCode::Ok);
        scope.with_mut(|world| {
            let server = world.get_resource::<AssetServer>().unwrap();
            let mesh = server
                .get_handle::<Mesh>(AssetId::from_uuid(id))
                .unwrap()
                .get()
                .unwrap();
            assert_eq!(
                acacia_mesh::engine::vertex_format(&mesh),
                MeshVertexAttributes::Position
            );
            assert!(mesh.normals().is_empty());
            assert!(mesh.uvs().is_empty());
        });
    })
    .expect("no world is bound");
}

#[test]
fn create_from_data_round_trips_per_vertex_colors() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let (positions, normals, uvs, indices) = triangle();
        let colors = vec![
            1.0, 0.0, 0.0, 1.0, //
            0.0, 1.0, 0.0, 1.0, //
            0.0, 0.0, 1.0, 1.0, //
        ];
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        // SAFETY: each channel pointer is a live array holding its count of elements.
        let status = unsafe {
            acacia_mesh_create_from_data(
                Some(&bytes),
                positions.as_ptr(),
                3,
                normals.as_ptr(),
                3,
                uvs.as_ptr(),
                3,
                colors.as_ptr(),
                3,
                indices.as_ptr(),
                3,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let server = world.get_resource::<AssetServer>().unwrap();
            let mesh = server
                .get_handle::<Mesh>(AssetId::from_uuid(id))
                .unwrap()
                .get()
                .unwrap();
            assert_eq!(mesh.colors().len(), 3);
            assert_eq!(mesh.colors()[2], acacia_core::Color::new(0.0, 0.0, 1.0, 1.0));
        });
    })
    .expect("no world is bound");
}

#[test]
fn update_from_data_replaces_geometry_in_place() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        assert_eq!(create_triangle(&bytes), StatusCode::Ok);

        // A larger quad (4 verts, 6 indices) with different bounds.
        let positions = vec![
            -1.0, -1.0, 0.0, //
            3.0, -1.0, 0.0, //
            3.0, 5.0, 0.0, //
            -1.0, 5.0, 0.0, //
        ];
        let normals = vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
        let uvs = [0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
        let indices = [0u32, 1, 2, 2, 3, 0];
        // SAFETY: each channel pointer is a live array holding its count of elements.
        let status = unsafe {
            acacia_mesh_update_from_data(
                Some(&bytes),
                positions.as_ptr(),
                4,
                normals.as_ptr(),
                4,
                uvs.as_ptr(),
                4,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                6,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let server = world.get_resource::<AssetServer>().unwrap();
            let mesh = server
                .get_handle::<Mesh>(AssetId::from_uuid(id))
                .unwrap()
                .get()
                .unwrap();
            // Content changed in place: the same handle now holds the quad.
            assert_eq!(mesh.vertex_count(), 4);
            assert_eq!(mesh.index_count(), 6);
            // Bounds auto-updated from the new positions.
            assert_eq!(mesh.bounds().min, glam::Vec3::new(-1.0, -1.0, 0.0));
            assert_eq!(mesh.bounds().max, glam::Vec3::new(3.0, 5.0, 0.0));
        });
    })
    .expect("no world is bound");
}

#[test]
fn update_emits_reloaded_event_but_recreate_does_not() {
    crate::register();
    use acacia_loader::AssetEvent;

    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let asset_id = AssetId::from_uuid(id);
        assert_eq!(create_triangle(&bytes), StatusCode::Ok);

        // Drain creation events so we observe only what follows.
        let _ = scope.with_mut(|world| world.get_resource::<AssetServer>().unwrap().drain_events());

        // Re-running create with the SAME id dedups (load_from_bytes returns the
        // existing handle WITHOUT reloading): no Reloaded event.
        assert_eq!(create_triangle(&bytes), StatusCode::Ok);
        let after_recreate = scope.with_mut(|world| world.get_resource::<AssetServer>().unwrap().drain_events());
        assert!(
            !after_recreate
                .iter()
                .any(|e| matches!(e, AssetEvent::Reloaded { id } if *id == asset_id)),
            "re-create must not emit Reloaded"
        );

        // Update goes through perform_reload, which DOES emit Reloaded.
        assert_eq!(create_update_triangle(&bytes), StatusCode::Ok);
        let after_update = scope.with_mut(|world| world.get_resource::<AssetServer>().unwrap().drain_events());
        assert!(
            after_update
                .iter()
                .any(|e| matches!(e, AssetEvent::Reloaded { id } if *id == asset_id)),
            "update must emit Reloaded via perform_reload"
        );
    })
    .expect("no world is bound");
}

#[test]
fn release_evicts_and_makes_use_after_fail() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let asset_id = AssetId::from_uuid(id);
        assert_eq!(create_triangle(&bytes), StatusCode::Ok);

        let status = acacia_mesh_release(Some(&bytes));
        assert_eq!(status, StatusCode::Ok);

        // The CPU entry is gone after release.
        scope.with_mut(|world| {
            let server = world.get_resource::<AssetServer>().unwrap();
            assert!(server.get_handle::<Mesh>(asset_id).is_none());
        });

        // Use-after-release of Update fails loudly.
        let update_status = create_update_triangle(&bytes);
        assert_eq!(update_status, StatusCode::InvalidArgument);

        // Releasing an unknown id also fails loudly.
        let second_release = acacia_mesh_release(Some(&bytes));
        assert_eq!(second_release, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn resident_count_tracks_script_mesh_create_and_release() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        // The exact dogfood scenario for finding #43: script meshes are minted
        // by Mesh.Create and must be observable for leak detection.
        // SAFETY: the type name is a live string of the length passed.
        let count = || unsafe {
            acacia_scripting_ffi::ffi::asset::acacia_asset_resident_count(
                "acacia.mesh.mesh".as_ptr(),
                "acacia.mesh.mesh".len() as i32,
            )
        };

        assert_eq!(count(), 0);

        let ids: Vec<[u8; 16]> = (0..4).map(|_| uuid::Uuid::new_v4().into_bytes()).collect();
        for (i, bytes) in ids.iter().enumerate() {
            assert_eq!(create_triangle(bytes), StatusCode::Ok);
            assert_eq!(count(), (i + 1) as i32, "count rises by one per Create");
        }

        // Releasing meshes drops the resident count one-for-one.
        for (i, bytes) in ids.iter().enumerate() {
            assert_eq!(acacia_mesh_release(Some(bytes)), StatusCode::Ok);
            assert_eq!(count(), (ids.len() - i - 1) as i32, "count falls by one per Release");
        }

        assert_eq!(count(), 0);
    })
    .expect("no world is bound");
}

fn create_update_triangle(asset_bytes: &[u8; 16]) -> StatusCode {
    let (positions, normals, uvs, indices) = triangle();
    // SAFETY: each channel pointer is a live array holding its count of elements.
    unsafe {
        acacia_mesh_update_from_data(
            Some(asset_bytes),
            positions.as_ptr(),
            3,
            normals.as_ptr(),
            3,
            uvs.as_ptr(),
            3,
            std::ptr::null(),
            0,
            indices.as_ptr(),
            indices.len() as u32,
        )
    }
}

#[test]
fn create_from_data_rejects_out_of_range_index() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = [0u32, 1, 9]; // 9 >= 3 vertices
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        // SAFETY: each channel pointer is a live array holding its count of elements.
        let status = unsafe {
            acacia_mesh_create_from_data(
                Some(&bytes),
                positions.as_ptr(),
                3,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                3,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        scope.with_mut(|world| {
            assert!(
                world
                    .get_resource::<AssetServer>()
                    .unwrap()
                    .get_handle::<Mesh>(AssetId::from_uuid(id))
                    .is_none()
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn create_from_data_rejects_non_multiple_of_three_indices() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = [0u32, 1]; // 2 indices, not a triangle
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        // SAFETY: each channel pointer is a live array holding its count of elements.
        let status = unsafe {
            acacia_mesh_create_from_data(
                Some(&bytes),
                positions.as_ptr(),
                3,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                2,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn create_from_data_rejects_mismatched_optional_channel() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let normals = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0]; // 2 normals for 3 verts
        let indices = [0u32, 1, 2];
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        // SAFETY: each channel pointer is a live array holding its count of elements.
        let status = unsafe {
            acacia_mesh_create_from_data(
                Some(&bytes),
                positions.as_ptr(),
                3,
                normals.as_ptr(),
                2,
                std::ptr::null(),
                0,
                std::ptr::null(),
                0,
                indices.as_ptr(),
                3,
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn update_unknown_id_fails_loudly() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        // Never created.
        let status = create_update_triangle(&bytes);
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

// -- determinism goldens ----------------------------------------------

#[test]
fn build_mesh_encodes_deterministically_for_fixed_input() {
    crate::register();
    let (positions, normals, uvs, indices) = triangle();
    let to_channels = || MeshChannels {
        positions: positions
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| [c[0], c[1], c[2]])
            .collect(),
        normals: normals.as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]).collect(),
        uvs: uvs.as_chunks::<2>().0.iter().map(|c| [c[0], c[1]]).collect(),
        colors: Vec::new(),
        indices: indices.clone(),
    };
    let first = encode_mesh(&build_mesh_from_channels(to_channels()).unwrap()).unwrap();
    let second = encode_mesh(&build_mesh_from_channels(to_channels()).unwrap()).unwrap();
    assert_eq!(first, second, "same input must encode to identical bytes");
}

#[test]
fn two_create_calls_store_identical_bytes() {
    crate::register();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let id_a = uuid::Uuid::new_v4().into_bytes();
        let id_b = uuid::Uuid::new_v4().into_bytes();
        assert_eq!(create_triangle(&id_a), StatusCode::Ok);
        assert_eq!(create_triangle(&id_b), StatusCode::Ok);

        scope.with_mut(|world| {
            let server = world.get_resource::<AssetServer>().unwrap();
            let mesh_a = server
                .get_handle::<Mesh>(AssetId::from_uuid(uuid::Uuid::from_bytes(id_a)))
                .unwrap()
                .get()
                .unwrap();
            let mesh_b = server
                .get_handle::<Mesh>(AssetId::from_uuid(uuid::Uuid::from_bytes(id_b)))
                .unwrap()
                .get()
                .unwrap();
            assert_eq!(encode_mesh(&mesh_a).unwrap(), encode_mesh(&mesh_b).unwrap());
        });
    })
    .expect("no world is bound");
}

mod channels;
