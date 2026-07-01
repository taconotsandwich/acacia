use acacia_loader::AssetServer;
use acacia_mesh::{capsule_mesh, cube_mesh, encode_mesh, plane_mesh, sphere_mesh, Mesh};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;

use super::asset_id_from_ptr;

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

    let asset_id = unsafe { asset_id_from_ptr(asset_id_ptr) };

    let Some(mesh) = build_primitive(kind, param0, param1) else {
        set_last_error("unknown primitive kind");
        return StatusCode::InvalidArgument;
    };
    let encoded = encode_mesh(&mesh);

    match super::with_world(|world| {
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
