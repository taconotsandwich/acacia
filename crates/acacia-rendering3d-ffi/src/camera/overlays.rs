use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

fn validate_base_camera(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }

    let Some(camera) = world.get_component::<acacia_render3d::Camera3D>(entity) else {
        set_last_error("component has no Camera3D");
        return Err(StatusCode::ComponentNotFound);
    };

    if camera.render_type != acacia_render::CameraRenderType::Base {
        set_last_error("camera stack owner must use CameraRenderType.Base");
        return Err(StatusCode::InvalidArgument);
    }

    Ok(())
}

fn validate_overlay_camera(world: &acacia_ecs::World, entity: acacia_core::Entity) -> Result<(), StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("overlay entity is not alive");
        return Err(StatusCode::EntityDead);
    }

    let Some(camera) = world.get_component::<acacia_render3d::Camera3D>(entity) else {
        set_last_error("overlay component has no Camera3D");
        return Err(StatusCode::ComponentNotFound);
    };

    if camera.render_type != acacia_render::CameraRenderType::Overlay {
        set_last_error("overlay camera must use CameraRenderType.Overlay");
        return Err(StatusCode::InvalidArgument);
    }

    Ok(())
}

fn ensure_overlay_stack(world: &mut acacia_ecs::World) -> &mut acacia_render3d::CameraOverlayStack {
    if world.get_resource::<acacia_render3d::CameraOverlayStack>().is_none() {
        world.insert_resource(acacia_render3d::CameraOverlayStack::default());
    }
    world.resource_mut::<acacia_render3d::CameraOverlayStack>()
}

/// Get the number of overlay cameras assigned to a base camera.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_get_overlay_count(entity: FfiEntity) -> i32 {
    acacia_scripting_core::abi::guard(|| {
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
    acacia_scripting_core::abi::guard(|| {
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
    acacia_scripting_core::abi::guard(|| {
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
                    set_last_error("base camera cannot be added to its own overlay stack");
                    return StatusCode::InvalidArgument;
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
                set_last_error("base camera cannot be added to its own overlay stack");
                return StatusCode::InvalidArgument;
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
    acacia_scripting_core::abi::guard(|| {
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
    acacia_scripting_core::abi::guard(|| {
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
