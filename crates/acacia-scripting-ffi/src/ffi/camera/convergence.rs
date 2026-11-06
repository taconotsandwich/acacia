use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::{FfiEntity, StatusCode};

/// Read whether this camera's rendered outputs need further temporal frames.
///
/// # Safety
/// `out` must point to one writable byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera3d_get_convergence(
    entity: FfiEntity,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    read_world(|world| {
        let entity = acacia_core::Entity::from(entity);
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if world
            .get_component::<acacia_render3d::Camera3D>(entity)
            .is_none()
        {
            set_last_error("component has no Camera3D");
            return StatusCode::ComponentNotFound;
        }
        unsafe { *out = u8::from(acacia_render::camera_is_converged(world, entity)) };
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}
