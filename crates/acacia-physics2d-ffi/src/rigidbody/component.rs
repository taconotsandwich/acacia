use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_physics2d::{WorldId2D, engine};
use acacia_scripting_core::checked_write;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::access::{MISSING_RIGIDBODY, RIGIDBODY_OVERLAY_KEY, read_rigidbody, rebuild_body};
use crate::ffi_types::FfiRigidbody2D;
use crate::types::{rigidbody_from_ffi, rigidbody_to_ffi};

/// Copy the entity's `Rigidbody2D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_get(entity: FfiEntity, out: Out<'_, FfiRigidbody2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_rigidbody(Entity::from(entity), |rigidbody| rigidbody_to_ffi(*rigidbody)) {
            Ok(rigidbody) => {
                out.write(rigidbody);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Overwrite the entity's `Rigidbody2D` with the value at `data`. A change of
/// physics world or body type rebuilds the body.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_set(entity: FfiEntity, data: In<'_, FfiRigidbody2D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let next = match required(data) {
            Ok(data) => rigidbody_from_ffi(*data),
            Err(err) => return report("data", err),
        };
        let next = match next {
            Ok(rigidbody) => rigidbody,
            Err(status) => return status,
        };
        let entity = Entity::from(entity);
        let (world_id, body_type) = match read_rigidbody(entity, |current| (current.world_id(), current.body_type())) {
            Ok(current) => current,
            Err(status) => return status,
        };
        let status = checked_write::write_component(
            entity,
            RIGIDBODY_OVERLAY_KEY,
            MISSING_RIGIDBODY,
            |current| engine::check_set_rigidbody_2d(current, next),
            engine::apply_set_rigidbody_2d,
        );
        if status != StatusCode::Ok || (world_id == next.world_id() && body_type == next.body_type()) {
            return status;
        }
        rebuild_body(entity, WorldId2D(world_id), WorldId2D(next.world_id()))
    })
}
