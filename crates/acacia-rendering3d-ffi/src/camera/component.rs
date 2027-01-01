use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_component, read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::FfiCamera3D;

/// Lower an `FfiCamera3D` into the core read-through overlay representation.
///
/// The enum fields are carried as their raw `u8` so the overlay can live
/// in `acacia-scripting-core` without depending on the `-ffi`/render camera types.
fn pending_camera_from_ffi(ffi: FfiCamera3D) -> crate::overlays::PendingCamera3D {
    crate::overlays::PendingCamera3D {
        lens_field_of_view: ffi.lens_field_of_view,
        aspect: ffi.aspect,
        orthographic_size: ffi.orthographic_size,
        lens_near_clip: ffi.lens_near_clip,
        lens_far_clip: ffi.lens_far_clip,
        clear_color_r: ffi.clear_color_r,
        clear_color_g: ffi.clear_color_g,
        clear_color_b: ffi.clear_color_b,
        clear_color_a: ffi.clear_color_a,
        viewport_x: ffi.viewport_x,
        viewport_y: ffi.viewport_y,
        viewport_width: ffi.viewport_width,
        viewport_height: ffi.viewport_height,
        exposure_ev100: ffi.exposure_ev100,
        exposure_compensation: ffi.exposure_compensation,
        exposure_min_ev100: ffi.exposure_min_ev100,
        exposure_max_ev100: ffi.exposure_max_ev100,
        exposure_dark_to_light_speed: ffi.exposure_dark_to_light_speed,
        exposure_light_to_dark_speed: ffi.exposure_light_to_dark_speed,
        exposure_low_percent: ffi.exposure_low_percent,
        exposure_high_percent: ffi.exposure_high_percent,
        lens_sensor_height: ffi.lens_sensor_height,
        lens_aperture: ffi.lens_aperture,
        lens_focus_distance: ffi.lens_focus_distance,
        lens_blade_rotation: ffi.lens_blade_rotation,
        lens_blade_curvature: ffi.lens_blade_curvature,
        shutter_time: ffi.shutter_time,
        iso: ffi.iso,
        priority: ffi.priority,
        target_texture: ffi.target_texture,
        zone_anchor: (ffi.zone_anchor.0 != 0).then(|| acacia_core::Entity::from(ffi.zone_anchor)),
        culling_mask: ffi.culling_mask,
        lens_blade_count: ffi.lens_blade_count,
        zone_layers: ffi.zone_layers,
        projection_type: ffi.projection_type.0,
        clear_mode: ffi.clear_mode.0,
        render_type: ffi.render_type.0,
        exposure_mode: ffi.exposure_mode.0,
        environment_effects: ffi.environment_effects,
        has_exposure_mode: ffi.has_exposure_mode,
        exposure_metering: ffi.exposure_metering.0,
        renderer_id: ffi.renderer_id,
    }
}

/// Reconstruct an `FfiCamera3D` from the core read-through overlay representation.
pub(super) fn ffi_from_pending_camera(pending: crate::overlays::PendingCamera3D) -> FfiCamera3D {
    FfiCamera3D {
        lens_field_of_view: pending.lens_field_of_view,
        aspect: pending.aspect,
        orthographic_size: pending.orthographic_size,
        lens_near_clip: pending.lens_near_clip,
        lens_far_clip: pending.lens_far_clip,
        clear_color_r: pending.clear_color_r,
        clear_color_g: pending.clear_color_g,
        clear_color_b: pending.clear_color_b,
        clear_color_a: pending.clear_color_a,
        viewport_x: pending.viewport_x,
        viewport_y: pending.viewport_y,
        viewport_width: pending.viewport_width,
        viewport_height: pending.viewport_height,
        exposure_ev100: pending.exposure_ev100,
        exposure_compensation: pending.exposure_compensation,
        exposure_min_ev100: pending.exposure_min_ev100,
        exposure_max_ev100: pending.exposure_max_ev100,
        exposure_dark_to_light_speed: pending.exposure_dark_to_light_speed,
        exposure_light_to_dark_speed: pending.exposure_light_to_dark_speed,
        exposure_low_percent: pending.exposure_low_percent,
        exposure_high_percent: pending.exposure_high_percent,
        lens_sensor_height: pending.lens_sensor_height,
        lens_aperture: pending.lens_aperture,
        lens_focus_distance: pending.lens_focus_distance,
        lens_blade_rotation: pending.lens_blade_rotation,
        lens_blade_curvature: pending.lens_blade_curvature,
        shutter_time: pending.shutter_time,
        iso: pending.iso,
        priority: pending.priority,
        target_texture: pending.target_texture,
        zone_anchor: pending.zone_anchor.map_or(
            acacia_scripting_core::types::FfiEntity(0),
            acacia_scripting_core::types::FfiEntity::from,
        ),
        culling_mask: pending.culling_mask,
        lens_blade_count: pending.lens_blade_count,
        zone_layers: pending.zone_layers,
        projection_type: super::FfiProjectionType(pending.projection_type),
        clear_mode: super::FfiCameraClearMode(pending.clear_mode),
        render_type: super::FfiCameraRenderType(pending.render_type),
        exposure_mode: super::FfiExposureMode(pending.exposure_mode),
        environment_effects: pending.environment_effects,
        has_exposure_mode: pending.has_exposure_mode,
        exposure_metering: super::FfiExposureMetering(pending.exposure_metering),
        renderer_id: pending.renderer_id,
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_get(entity: FfiEntity, out: Out<'_, FfiCamera3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component::<acacia_render3d::Camera3D>(e) {
                Some(cam) => {
                    let ffi_cam = if acacia_scripting_core::script_commands::is_deferred() {
                        crate::overlays::overlay_get_camera(e)
                            .map(ffi_from_pending_camera)
                            .unwrap_or_else(|| FfiCamera3D::from(&*cam))
                    } else {
                        FfiCamera3D::from(&*cam)
                    };
                    out.write(ffi_cam);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("component has no Camera3D");
                    StatusCode::ComponentNotFound
                }
            }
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
pub extern "C" fn acacia_camera3d_set(entity: FfiEntity, data: In<'_, FfiCamera3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let ffi_cam = match required(data) {
            Ok(data) => *data,
            Err(err) => return report("data", err),
        };
        let cam = match super::camera_from_ffi(ffi_cam) {
            Ok(cam) => cam,
            Err(status) => return status,
        };
        if let Some(status) = with_world(|world| {
            acacia_render::render_texture_asset::check_camera_target_texture_in_world(world, cam.target_texture())
                .err()
                .map(|err| {
                    set_last_error(&err.to_string());
                    match err {
                        acacia_render::TargetTextureError::UnsupportedFormat => StatusCode::Unsupported,
                        _ => StatusCode::InvalidArgument,
                    }
                })
        })
        .flatten()
        {
            return status;
        }

        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            crate::overlays::overlay_record_camera(e, pending_camera_from_ffi(ffi_cam));
            acacia_scripting_ffi::domain_commands::push_domain_command(crate::commands::Render3dCommand::SetCamera3D {
                entity: e,
                data: ffi_cam,
            });
            return StatusCode::Ok;
        }

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            world.add_component(e, cam);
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
pub extern "C" fn acacia_camera3d_get_main(out: Out<'_, FfiEntity>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| match acacia_render3d::main_camera_3d(world) {
            Some((entity, _, _)) => {
                out.write(FfiEntity::from(entity));
                StatusCode::Ok
            }
            None => {
                set_last_error("no enabled camera found");
                StatusCode::ComponentNotFound
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Read the EV100 the camera renders at this frame: in its own exposure mode,
/// else in the project's default one, with the zones it is in blended in, as
/// rendering resolves it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_get_exposure_ev100(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component::<acacia_render3d::Camera3D>(e) {
                Some(camera) => {
                    let exposure = acacia_render3d::camera_3d_exposure(world, e, &camera);
                    out.write(exposure.ev100);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("component has no Camera3D");
                    StatusCode::ComponentNotFound
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Get the camera's culling mask bitmask.
///
/// Returns `u32::MAX` (all layers visible) as default if no Camera3D component
/// is found or no world is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_get_culling_mask(entity: FfiEntity) -> u32 {
    acacia_ffi_abi::guard(|| {
        let e = acacia_core::Entity::from(entity);
        read_component::<acacia_render3d::Camera3D, _>(e, |camera| camera.culling_mask().value()).unwrap_or(u32::MAX)
    })
}

/// Set the camera's culling mask bitmask.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera3d_set_culling_mask(entity: FfiEntity, mask: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if acacia_scripting_core::script_commands::is_deferred() {
            return match with_world(|world| {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                let mut data = crate::overlays::overlay_get_camera(e)
                    .map(ffi_from_pending_camera)
                    .or_else(|| {
                        world
                            .get_component::<acacia_render3d::Camera3D>(e)
                            .map(|camera| FfiCamera3D::from(&*camera))
                    })
                    .unwrap_or_default();
                data.culling_mask = mask;
                crate::overlays::overlay_record_camera(e, pending_camera_from_ffi(data));
                acacia_scripting_ffi::domain_commands::push_domain_command(
                    crate::commands::Render3dCommand::SetCamera3D { entity: e, data },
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
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let mut camera = world
                .get_component::<acacia_render3d::Camera3D>(e)
                .map(|camera| camera.clone())
                .unwrap_or_default();
            camera.set_culling_mask(mask.into());
            world.add_component(e, camera);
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
