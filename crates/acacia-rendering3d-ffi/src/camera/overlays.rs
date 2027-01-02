use crate::rendering_error::refuse_camera;
use acacia_ffi_abi::{ArgError, Out};
use acacia_render3d::Camera3DError;
use acacia_rendering_ffi::rendering_error::rendering_call;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

fn validate_base_camera(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        return Err(refuse_camera(Camera3DError::EntityDead));
    }

    let Some(camera) = world.get_component::<acacia_render3d::Camera3D>(entity) else {
        return Err(refuse_camera(Camera3DError::MissingCamera));
    };

    if camera.render_type() != acacia_render::CameraRenderType::Base {
        return Err(refuse_camera(Camera3DError::NotBaseCamera));
    }

    Ok(())
}

fn validate_overlay_camera(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        return Err(refuse_camera(Camera3DError::EntityDead));
    }

    let Some(camera) = world.get_component::<acacia_render3d::Camera3D>(entity) else {
        return Err(refuse_camera(Camera3DError::MissingCamera));
    };

    if camera.render_type() != acacia_render::CameraRenderType::Overlay {
        return Err(refuse_camera(Camera3DError::NotOverlayCamera));
    }

    Ok(())
}

fn ensure_overlay_stack(world: &mut acacia_ecs::World) -> acacia_ecs::MutRef<'_, acacia_render3d::CameraOverlayStack> {
    if world.get_resource::<acacia_render3d::CameraOverlayStack>().is_none() {
        world.insert_resource(acacia_render3d::CameraOverlayStack::default());
    }
    world.resource_mut::<acacia_render3d::CameraOverlayStack>()
}

/// Get the number of overlay cameras assigned to a base camera.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_get_overlay_count(entity: FfiEntity) -> i32 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                return 0;
            }
            world
                .get_resource::<acacia_render3d::CameraOverlayStack>()
                .map(|stack| stack.overlays(e).len() as i32)
                .unwrap_or(0)
        })
        .unwrap_or_default()
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_get_overlay(entity: FfiEntity, index: i32, out: Out<'_, FfiEntity>) -> StatusCode {
    rendering_call(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        if index < 0 {
            set_last_error("overlay index must be non-negative");
            return StatusCode::InvalidArgument;
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if let Err(status) = validate_base_camera(world, e) {
                return status;
            }

            let Some(stack) = world.get_resource::<acacia_render3d::CameraOverlayStack>() else {
                set_last_error("overlay index out of range");
                return StatusCode::InvalidArgument;
            };

            let overlays = stack.overlays(e);
            let idx = index as usize;
            if idx >= overlays.len() {
                set_last_error("overlay index out of range");
                return StatusCode::InvalidArgument;
            }

            out.write(FfiEntity::from(overlays[idx]));
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_add_overlay(entity: FfiEntity, overlay: FfiEntity) -> StatusCode {
    rendering_call(|| {
        let base = acacia_core::Entity::from(entity);
        let overlay_entity = acacia_core::Entity::from(overlay);

        if acacia_scripting_core::script_commands::is_deferred() {
            return match with_world(|world| {
                if let Err(status) = validate_base_camera(world, base) {
                    return status;
                }
                if let Err(status) = validate_overlay_camera(world, overlay_entity) {
                    return status;
                }
                if base == overlay_entity {
                    return refuse_camera(Camera3DError::SelfOverlay);
                }

                acacia_scripting_ffi::domain_commands::push_domain_command(
                    crate::commands::Render3dCommand::AddCameraOverlay {
                        entity: base,
                        overlay: overlay_entity,
                    },
                );
                StatusCode::Ok
            }) {
                Some(status) => status,
                None => {
                    set_last_error("no world pointer set");
                    StatusCode::InternalError
                }
            };
        }

        match with_world_mut(|world| {
            if let Err(status) = validate_base_camera(world, base) {
                return status;
            }
            if let Err(status) = validate_overlay_camera(world, overlay_entity) {
                return status;
            }
            if base == overlay_entity {
                return refuse_camera(Camera3DError::SelfOverlay);
            }

            ensure_overlay_stack(world).add_overlay(base, overlay_entity);
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_remove_overlay(entity: FfiEntity, overlay: FfiEntity) -> StatusCode {
    rendering_call(|| {
        let base = acacia_core::Entity::from(entity);
        let overlay_entity = acacia_core::Entity::from(overlay);

        if acacia_scripting_core::script_commands::is_deferred() {
            return match with_world(|world| {
                if let Err(status) = validate_base_camera(world, base) {
                    return status;
                }
                acacia_scripting_ffi::domain_commands::push_domain_command(
                    crate::commands::Render3dCommand::RemoveCameraOverlay {
                        entity: base,
                        overlay: overlay_entity,
                    },
                );
                StatusCode::Ok
            }) {
                Some(status) => status,
                None => {
                    set_last_error("no world pointer set");
                    StatusCode::InternalError
                }
            };
        }

        match with_world_mut(|world| {
            if let Err(status) = validate_base_camera(world, base) {
                return status;
            }
            ensure_overlay_stack(world).remove_overlay(base, overlay_entity);
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_clear_overlays(entity: FfiEntity) -> StatusCode {
    rendering_call(|| {
        let base = acacia_core::Entity::from(entity);

        if acacia_scripting_core::script_commands::is_deferred() {
            return match with_world(|world| {
                if let Err(status) = validate_base_camera(world, base) {
                    return status;
                }
                acacia_scripting_ffi::domain_commands::push_domain_command(
                    crate::commands::Render3dCommand::ClearCameraOverlayStack { entity: base },
                );
                StatusCode::Ok
            }) {
                Some(status) => status,
                None => {
                    set_last_error("no world pointer set");
                    StatusCode::InternalError
                }
            };
        }

        match with_world_mut(|world| {
            if let Err(status) = validate_base_camera(world, base) {
                return status;
            }
            ensure_overlay_stack(world).clear(base);
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
