use acacia_loader::AssetServer;
use acacia_mesh::{Mesh, capsule_mesh, cube_mesh, encode_mesh, plane_mesh, sphere_mesh};
use acacia_scripting_core::abi::{IdIn, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

use super::asset_id;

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
/// `asset_id_ptr` holds the mesh UUID (big-endian, matching `uuid::Uuid::as_bytes`).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_mesh_create_primitive(
    kind: u8,
    param0: u32,
    param1: u32,
    asset_id_ptr: IdIn<'_>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let asset_id = match required(asset_id_ptr) {
            Ok(bytes) => asset_id(bytes),
            Err(err) => return report("asset_id_ptr", err),
        };

        let Some(mesh) = build_primitive(kind, param0, param1) else {
            set_last_error("unknown primitive kind");
            return StatusCode::InvalidArgument;
        };
        let encoded = match encode_mesh(&mesh) {
            Ok(encoded) => encoded,
            Err(err) => {
                set_last_error(&format!("mesh cannot be encoded: {err}"));
                return StatusCode::InternalError;
            }
        };

        match super::read_resource_optional::<AssetServer, _>(|server| {
            let handle = server.load_from_bytes::<Mesh>(asset_id, &encoded);
            if handle.state() == acacia_core::AssetState::Failed {
                set_last_error("failed to register primitive mesh with AssetServer");
                return StatusCode::InternalError;
            }
            StatusCode::Ok
        }) {
            Some(Some(status)) => status,
            Some(None) => {
                set_last_error("AssetServer resource not found");
                StatusCode::InternalError
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
