//! Creation of mesh assets from script code.
//!
//! Two entry points sit side by side here:
//!
//! * [`acacia_mesh_create_primitive`] builds a built-in shape (cube, plane,
//!   sphere, capsule) with no caller-supplied geometry.
//! * [`acacia_mesh_create_from_data`] / [`acacia_mesh_update_from_data`] /
//!   [`acacia_mesh_release`] back the generic `Mesh.Create`/`Update`/`Release`
//!   C# surface: the caller feeds raw vertex channels and an index list, the
//!   engine derives the vertex format, computes bounds, encodes the ACM2 binary
//!   format, and registers the result with the world's [`AssetServer`] under a
//!   script-supplied [`AssetId`]. A `MeshFilter3D` referencing that id resolves
//!   and renders just like a mesh loaded from the asset catalog.
//!
//! `Update` routes through [`AssetServer::perform_reload`] so the existing
//! reload fan-out (GPU cache invalidation, frustum-cull bounds refresh) applies
//! with no extra wiring. `Release` drops the CPU asset entry and emits the
//! `Removed` event the GPU mesh cache already evicts on; using a released id
//! afterwards fails loudly.

use acacia_scripting_core::ffi::access::read_world as with_world;

use acacia_core::AssetId;

mod primitive;
pub use primitive::{
    acacia_mesh_create_primitive, PRIMITIVE_KIND_CAPSULE, PRIMITIVE_KIND_CUBE,
    PRIMITIVE_KIND_PLANE, PRIMITIVE_KIND_SPHERE,
};

mod data;
pub use data::{acacia_mesh_create_from_data, acacia_mesh_release, acacia_mesh_update_from_data};

/// Read 16 UUID bytes (big-endian, matching `uuid::Uuid::as_bytes`) at `ptr`.
///
/// # Safety
///
/// `ptr` must point to 16 readable bytes and must not be null.
pub(super) unsafe fn asset_id_from_ptr(ptr: *const u8) -> AssetId {
    let bytes = unsafe { std::slice::from_raw_parts(ptr, 16) };
    AssetId::from_uuid(uuid::Uuid::from_bytes(bytes.try_into().unwrap()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;
    use acacia_loader::{AssetServer, HandleState};
    use acacia_mesh::encode_mesh;
    use acacia_mesh::{Mesh, MeshLoader, VertexFormat};
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::StatusCode;

    use super::data::{build_mesh_from_channels, MeshChannels};

    fn setup_world() -> World {
        let mut world = World::new();
        let mut server = AssetServer::new();
        server.register_loader(MeshLoader);
        world.insert_resource(server);
        world
    }

    #[test]
    fn create_primitive_registers_renderable_mesh() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status =
            unsafe { acacia_mesh_create_primitive(PRIMITIVE_KIND_CUBE, 0, 0, bytes.as_ptr()) };
        assert_eq!(status, StatusCode::Ok);

        let asset_id = AssetId::from_uuid(id);
        let server = world.get_resource::<AssetServer>().unwrap();
        let handle = server.get_handle::<Mesh>(asset_id).expect("handle exists");
        assert_eq!(handle.state(), HandleState::Loaded);
        let mesh = handle.get().expect("mesh loaded");
        assert_eq!(mesh.vertex_count(), 24);
        assert_eq!(mesh.index_count(), 36);

        clear_world_ptr();
    }

    #[test]
    fn create_primitive_sphere_uses_subdivisions() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status =
            unsafe { acacia_mesh_create_primitive(PRIMITIVE_KIND_SPHERE, 16, 8, bytes.as_ptr()) };
        assert_eq!(status, StatusCode::Ok);

        let server = world.get_resource::<AssetServer>().unwrap();
        let handle = server
            .get_handle::<Mesh>(AssetId::from_uuid(id))
            .expect("handle exists");
        assert_eq!(handle.state(), HandleState::Loaded);
        assert_eq!(handle.get().unwrap().vertex_count(), (16 + 1) * (8 + 1));

        clear_world_ptr();
    }

    #[test]
    fn create_primitive_rejects_unknown_kind() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = unsafe { acacia_mesh_create_primitive(99, 0, 0, bytes.as_ptr()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn create_primitive_rejects_null_pointer() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let status =
            unsafe { acacia_mesh_create_primitive(PRIMITIVE_KIND_CUBE, 0, 0, std::ptr::null()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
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

    unsafe fn create_triangle(asset_bytes: &[u8; 16]) -> StatusCode {
        let (positions, normals, uvs, indices) = triangle();
        unsafe {
            acacia_mesh_create_from_data(
                asset_bytes.as_ptr(),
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
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        assert_eq!(unsafe { create_triangle(&bytes) }, StatusCode::Ok);

        let server = world.get_resource::<AssetServer>().unwrap();
        let handle = server
            .get_handle::<Mesh>(AssetId::from_uuid(id))
            .expect("handle exists");
        assert_eq!(handle.state(), HandleState::Loaded);
        let mesh = handle.get().expect("mesh loaded");
        assert_eq!(mesh.vertex_count(), 3);
        assert_eq!(mesh.index_count(), 3);
        assert_eq!(mesh.vertex_format, VertexFormat::PositionNormalUv);
        // Bounds are computed engine-side from the supplied positions.
        assert_eq!(mesh.bounds.min, [0.0, 0.0, 0.0]);
        assert_eq!(mesh.bounds.max, [1.0, 2.0, 0.0]);

        clear_world_ptr();
    }

    #[test]
    fn create_from_data_derives_vertex_format_from_channels() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        // Positions only -> VertexFormat::Position.
        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = vec![0u32, 1, 2];
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = unsafe {
            acacia_mesh_create_from_data(
                bytes.as_ptr(),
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
        let server = world.get_resource::<AssetServer>().unwrap();
        let mesh = server
            .get_handle::<Mesh>(AssetId::from_uuid(id))
            .unwrap()
            .get()
            .unwrap();
        assert_eq!(mesh.vertex_format, VertexFormat::Position);
        assert!(mesh.normals.is_empty());
        assert!(mesh.uvs.is_empty());

        clear_world_ptr();
    }

    #[test]
    fn create_from_data_round_trips_per_vertex_colors() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let (positions, normals, uvs, indices) = triangle();
        let colors = vec![
            1.0, 0.0, 0.0, 1.0, //
            0.0, 1.0, 0.0, 1.0, //
            0.0, 0.0, 1.0, 1.0, //
        ];
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = unsafe {
            acacia_mesh_create_from_data(
                bytes.as_ptr(),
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

        let server = world.get_resource::<AssetServer>().unwrap();
        let mesh = server
            .get_handle::<Mesh>(AssetId::from_uuid(id))
            .unwrap()
            .get()
            .unwrap();
        assert_eq!(mesh.colors.len(), 3);
        assert_eq!(mesh.colors[2], [0.0, 0.0, 1.0, 1.0]);

        clear_world_ptr();
    }

    #[test]
    fn update_from_data_replaces_geometry_in_place() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        assert_eq!(unsafe { create_triangle(&bytes) }, StatusCode::Ok);

        // A larger quad (4 verts, 6 indices) with different bounds.
        let positions = vec![
            -1.0, -1.0, 0.0, //
            3.0, -1.0, 0.0, //
            3.0, 5.0, 0.0, //
            -1.0, 5.0, 0.0, //
        ];
        let normals = vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
        let uvs = vec![0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
        let indices = vec![0u32, 1, 2, 2, 3, 0];
        let status = unsafe {
            acacia_mesh_update_from_data(
                bytes.as_ptr(),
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
        assert_eq!(mesh.bounds.min, [-1.0, -1.0, 0.0]);
        assert_eq!(mesh.bounds.max, [3.0, 5.0, 0.0]);

        clear_world_ptr();
    }

    #[test]
    fn update_emits_reloaded_event_but_recreate_does_not() {
        use acacia_loader::AssetEvent;

        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let asset_id = AssetId::from_uuid(id);
        assert_eq!(unsafe { create_triangle(&bytes) }, StatusCode::Ok);

        let server = world.get_resource::<AssetServer>().unwrap();
        // Drain creation events so we observe only what follows.
        let _ = server.drain_events();

        // Re-running create with the SAME id dedups (load_from_bytes returns the
        // existing handle WITHOUT reloading): no Reloaded event.
        assert_eq!(unsafe { create_triangle(&bytes) }, StatusCode::Ok);
        let after_recreate = server.drain_events();
        assert!(
            !after_recreate
                .iter()
                .any(|e| matches!(e, AssetEvent::Reloaded { id } if *id == asset_id)),
            "re-create must not emit Reloaded"
        );

        // Update goes through perform_reload, which DOES emit Reloaded.
        assert_eq!(unsafe { create_update_triangle(&bytes) }, StatusCode::Ok);
        let after_update = server.drain_events();
        assert!(
            after_update
                .iter()
                .any(|e| matches!(e, AssetEvent::Reloaded { id } if *id == asset_id)),
            "update must emit Reloaded via perform_reload"
        );

        clear_world_ptr();
    }

    #[test]
    fn release_evicts_and_makes_use_after_fail() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let asset_id = AssetId::from_uuid(id);
        assert_eq!(unsafe { create_triangle(&bytes) }, StatusCode::Ok);

        let status = unsafe { acacia_mesh_release(bytes.as_ptr()) };
        assert_eq!(status, StatusCode::Ok);

        // The CPU entry is gone after release.
        let server = world.get_resource::<AssetServer>().unwrap();
        assert!(server.get_handle::<Mesh>(asset_id).is_none());

        // Use-after-release of Update fails loudly.
        let update_status = unsafe { create_update_triangle(&bytes) };
        assert_eq!(update_status, StatusCode::InvalidArgument);

        // Releasing an unknown id also fails loudly.
        let second_release = unsafe { acacia_mesh_release(bytes.as_ptr()) };
        assert_eq!(second_release, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn resident_count_tracks_script_mesh_create_and_release() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        // The exact dogfood scenario for finding #43: script meshes are minted
        // by Mesh.Create and must be observable for leak detection.
        let count = || unsafe {
            crate::ffi::asset::acacia_asset_resident_count("Mesh".as_ptr(), "Mesh".len() as i32)
        };

        assert_eq!(count(), 0);

        let ids: Vec<[u8; 16]> = (0..4).map(|_| uuid::Uuid::new_v4().into_bytes()).collect();
        for (i, bytes) in ids.iter().enumerate() {
            assert_eq!(unsafe { create_triangle(bytes) }, StatusCode::Ok);
            assert_eq!(count(), (i + 1) as i32, "count rises by one per Create");
        }

        // Releasing meshes drops the resident count one-for-one.
        for (i, bytes) in ids.iter().enumerate() {
            assert_eq!(
                unsafe { acacia_mesh_release(bytes.as_ptr()) },
                StatusCode::Ok
            );
            assert_eq!(
                count(),
                (ids.len() - i - 1) as i32,
                "count falls by one per Release"
            );
        }

        assert_eq!(count(), 0);

        clear_world_ptr();
    }

    unsafe fn create_update_triangle(asset_bytes: &[u8; 16]) -> StatusCode {
        let (positions, normals, uvs, indices) = triangle();
        unsafe {
            acacia_mesh_update_from_data(
                asset_bytes.as_ptr(),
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
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = vec![0u32, 1, 9]; // 9 >= 3 vertices
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = unsafe {
            acacia_mesh_create_from_data(
                bytes.as_ptr(),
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
        assert!(world
            .get_resource::<AssetServer>()
            .unwrap()
            .get_handle::<Mesh>(AssetId::from_uuid(id))
            .is_none());

        clear_world_ptr();
    }

    #[test]
    fn create_from_data_rejects_non_multiple_of_three_indices() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = vec![0u32, 1]; // 2 indices, not a triangle
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = unsafe {
            acacia_mesh_create_from_data(
                bytes.as_ptr(),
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

        clear_world_ptr();
    }

    #[test]
    fn create_from_data_rejects_mismatched_optional_channel() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let normals = vec![0.0, 0.0, 1.0, 0.0, 0.0, 1.0]; // 2 normals for 3 verts
        let indices = vec![0u32, 1, 2];
        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        let status = unsafe {
            acacia_mesh_create_from_data(
                bytes.as_ptr(),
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

        clear_world_ptr();
    }

    #[test]
    fn update_unknown_id_fails_loudly() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id = uuid::Uuid::new_v4();
        let bytes = id.into_bytes();
        // Never created.
        let status = unsafe { create_update_triangle(&bytes) };
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    // -- determinism goldens ----------------------------------------------

    #[test]
    fn build_mesh_encodes_deterministically_for_fixed_input() {
        let (positions, normals, uvs, indices) = triangle();
        let to_channels = || MeshChannels {
            positions: positions
                .chunks_exact(3)
                .map(|c| [c[0], c[1], c[2]])
                .collect(),
            normals: normals
                .chunks_exact(3)
                .map(|c| [c[0], c[1], c[2]])
                .collect(),
            uvs: uvs.chunks_exact(2).map(|c| [c[0], c[1]]).collect(),
            colors: Vec::new(),
            indices: indices.clone(),
        };
        let first = encode_mesh(&build_mesh_from_channels(to_channels()).unwrap());
        let second = encode_mesh(&build_mesh_from_channels(to_channels()).unwrap());
        assert_eq!(first, second, "same input must encode to identical bytes");
    }

    #[test]
    fn two_create_calls_store_identical_bytes() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let id_a = uuid::Uuid::new_v4().into_bytes();
        let id_b = uuid::Uuid::new_v4().into_bytes();
        assert_eq!(unsafe { create_triangle(&id_a) }, StatusCode::Ok);
        assert_eq!(unsafe { create_triangle(&id_b) }, StatusCode::Ok);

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
        assert_eq!(encode_mesh(&mesh_a), encode_mesh(&mesh_b));

        clear_world_ptr();
    }
}
