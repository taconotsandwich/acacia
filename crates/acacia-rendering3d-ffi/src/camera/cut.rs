use crate::rendering_error::refuse_camera;
use acacia_core::Entity;
use acacia_ecs::World;
use acacia_render::ViewHistoryStore;
use acacia_render3d::Camera3DError;
use acacia_rendering_ffi::rendering_error::rendering_call;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::{FfiEntity, StatusCode, script_commands};

/// Restart this camera's temporal history on all of its outputs.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_cut(entity: FfiEntity) -> StatusCode {
    rendering_call(|| cut(Entity::from(entity)))
}

fn cut(entity: Entity) -> StatusCode {
    if script_commands::is_deferred() {
        let status = read_world(|world| validate_camera(world, entity, true)).unwrap_or_else(no_world);
        if status == StatusCode::Ok {
            acacia_scripting_ffi::domain_commands::push_domain_command(crate::commands::Render3dCommand::CutCamera3D {
                entity,
            });
        }
        return status;
    }
    write_world(|world| {
        let status = validate_camera(world, entity, false);
        if status == StatusCode::Ok
            && let Some(mut store) = world.get_resource_mut::<ViewHistoryStore>()
        {
            store.cut_camera(entity);
        }
        status
    })
    .unwrap_or_else(no_world)
}

fn validate_camera(world: &World, entity: Entity, deferred: bool) -> StatusCode {
    if !world.is_alive(entity) {
        return refuse_camera(Camera3DError::EntityDead);
    }
    if world.get_component::<acacia_render3d::Camera3D>(entity).is_none()
        && !(deferred && crate::overlays::overlay_get_camera(entity).is_some())
    {
        return refuse_camera(Camera3DError::MissingCamera);
    }
    StatusCode::Ok
}

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}
