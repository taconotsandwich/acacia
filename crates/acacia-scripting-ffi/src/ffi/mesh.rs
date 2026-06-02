//! Runtime creation of primitive meshes from script code.
//!
//! Lets C# game code build placeholder geometry (cube, plane, sphere, capsule)
//! at runtime with no authored assets. The mesh is encoded into the ACM2 binary
//! format and registered with the world's [`AssetServer`] under a script-supplied
//! [`AssetId`], so a `MeshFilter3D` referencing that id resolves and renders just
//! like a mesh loaded from the asset catalog.

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::StatusCode;

use acacia_core::AssetId;
use acacia_loader::AssetServer;
use acacia_mesh::{capsule_mesh, cube_mesh, encode_mesh, plane_mesh, sphere_mesh, Mesh};

pub const PRIMITIVE_KIND_CUBE: u8 = 0;
pub const PRIMITIVE_KIND_PLANE: u8 = 1;
pub const PRIMITIVE_KIND_SPHERE: u8 = 2;
pub const PRIMITIVE_KIND_CAPSULE: u8 = 3;

/// Build a primitive [`Mesh`] for the given kind. `param0`/`param1` carry
/// subdivision counts for the kinds that take them (sphere sectors/rings,
/// capsule sectors/half-stacks) and are ignored for cube/plane.
fn build_primitive(kind: u8, param0: u32, param1: u32) -> Option<Mesh> {
    match kind {
        PRIMITIVE_KIND_CUBE => Some(cube_mesh()),
        PRIMITIVE_KIND_PLANE => Some(plane_mesh()),
        PRIMITIVE_KIND_SPHERE => Some(sphere_mesh(param0.max(3), param1.max(2))),
        PRIMITIVE_KIND_CAPSULE => Some(capsule_mesh(param0.max(3), param1.max(1))),
        _ => None,
    }
}

/// Build a primitive mesh and register it with the world's `AssetServer` under
/// the UUID at `asset_id_ptr`, so script code can reference it by `AssetId`.
///
/// `kind` selects the primitive (0=cube, 1=plane, 2=sphere, 3=capsule).
/// `param0`/`param1` are subdivision counts for sphere (sectors, rings) and
/// capsule (sectors, half_stacks); they are ignored for cube and plane.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 readable bytes holding the mesh UUID
/// (big-endian, matching `uuid::Uuid::as_bytes`). Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_mesh_create_primitive(
    kind: u8,
    param0: u32,
    param1: u32,
    asset_id_ptr: *const u8,
) -> StatusCode {
    if asset_id_ptr.is_null() {
        set_last_error("null asset id pointer");
        return StatusCode::InvalidArgument;
    }

    let bytes = unsafe { std::slice::from_raw_parts(asset_id_ptr, 16) };
    let asset_id = AssetId::from_uuid(uuid::Uuid::from_bytes(bytes.try_into().unwrap()));

    let Some(mesh) = build_primitive(kind, param0, param1) else {
        set_last_error("unknown primitive kind");
        return StatusCode::InvalidArgument;
    };
    let encoded = encode_mesh(&mesh);

    match with_world(|world| {
        let Some(server) = world.get_resource::<AssetServer>() else {
            set_last_error("AssetServer resource not found");
            return StatusCode::InternalError;
        };
        let handle = server.load_from_bytes::<Mesh>(asset_id, &encoded);
        if handle.state() == acacia_loader::HandleState::Failed {
            set_last_error("failed to register primitive mesh with AssetServer");
            return StatusCode::InternalError;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::world::World;
    use acacia_loader::{AssetServer, HandleState};
    use acacia_mesh::MeshLoader;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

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
}
