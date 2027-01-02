use crate::rendering_error::refuse_camera;
use acacia_ffi_abi::{ArgError, Out};
use acacia_render3d::Camera3DError;
use acacia_rendering_ffi::rendering_error::rendering_call;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

/// Read whether this camera's rendered outputs need further temporal frames.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_get_convergence(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    rendering_call(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_world(|world| {
            let entity = acacia_core::Entity::from(entity);
            if !world.is_alive(entity) {
                return refuse_camera(Camera3DError::EntityDead);
            }
            if world.get_component::<acacia_render3d::Camera3D>(entity).is_none() {
                return refuse_camera(Camera3DError::MissingCamera);
            }
            out.write(u8::from(acacia_render::camera_is_converged(world, entity)));
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}
