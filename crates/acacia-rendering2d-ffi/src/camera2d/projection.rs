use crate::overlays::overlay_get_camera_2d;
use acacia_core::engine::ToGlam;
use acacia_core::{Entity, Vector2};
use acacia_ecs::{Transform2D, World};
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_render2d::{Camera2D, Render2DSettings, ScreenSize};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access;
use acacia_scripting_core::ffi::transform2d::world::world_transform_2d;
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::types::{FfiEntity, FfiVec2};
use glam::Vec2;

fn camera2d_context(
    world: &World,
    entity: Entity,
) -> Result<(Camera2D, Vec2, ScreenSize, Render2DSettings), StatusCode> {
    let mut camera = world
        .get_component::<Camera2D>(entity)
        .map(|camera| *camera)
        .ok_or_else(super::missing_camera_2d)?;
    if is_deferred()
        && let Some(pending) = overlay_get_camera_2d(entity)
    {
        camera = super::layout::check_camera_2d_ffi(super::layout::ffi_from_pending(pending))?.into_camera();
    }
    let position = world_transform_2d(world, entity)
        .map(|transform| transform.position())
        .or_else(|| {
            world
                .get_component::<Transform2D>(entity)
                .map(|transform| transform.local_position())
        })
        .unwrap_or(Vector2::ZERO);
    let screen = world
        .get_resource::<ScreenSize>()
        .map(|screen| *screen)
        .unwrap_or_default();
    let settings = Render2DSettings::from_world(world);
    Ok((camera, position.to_glam(), screen, settings))
}

pub(super) fn camera2d_screen_to_world(world: &World, entity: Entity, point: FfiVec2) -> Result<FfiVec2, StatusCode> {
    let (camera, position, screen, settings) = camera2d_context(world, entity)?;
    let result = acacia_render2d::screen_to_world(&camera, position, Vec2::new(point.x, point.y), &screen, &settings);
    Ok(FfiVec2 {
        x: result.x,
        y: result.y,
    })
}

pub(super) fn camera2d_world_to_screen(world: &World, entity: Entity, point: FfiVec2) -> Result<FfiVec2, StatusCode> {
    let (camera, position, screen, settings) = camera2d_context(world, entity)?;
    let result = acacia_render2d::world_to_screen(&camera, position, Vec2::new(point.x, point.y), &screen, &settings);
    Ok(FfiVec2 {
        x: result.x,
        y: result.y,
    })
}

pub(super) fn camera2d_fit_zoom(world: &World, entity: Entity, size: FfiVec2) -> Result<f32, StatusCode> {
    let (camera, _, screen, settings) = camera2d_context(world, entity)?;
    acacia_render2d::engine::camera_2d_fit_zoom(&camera, Vec2::new(size.x, size.y), &screen, &settings).ok_or_else(
        || {
            set_last_error("Camera2D fitting requires positive finite world extents, pixel density and screen size");
            StatusCode::InvalidArgument
        },
    )
}

fn project_camera2d_point<T>(
    entity: FfiEntity,
    input_name: &'static str,
    input: In<'_, FfiVec2>,
    out: Out<'_, T>,
    project: fn(&World, Entity, FfiVec2) -> Result<T, StatusCode>,
) -> StatusCode {
    let point = match required(input) {
        Ok(&point) => point,
        Err(err) => return report(input_name, err),
    };
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    access::with_alive_entity(Entity::from(entity), |world, entity| project(world, entity, point))
        .map(|point| out.write(point))
        .err()
        .unwrap_or(StatusCode::Ok)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera2d_screen_to_world(
    entity: FfiEntity,
    screen_point: In<'_, FfiVec2>,
    out: Out<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        project_camera2d_point(entity, "screen_point", screen_point, out, camera2d_screen_to_world)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera2d_world_to_screen(
    entity: FfiEntity,
    world_point: In<'_, FfiVec2>,
    out: Out<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| project_camera2d_point(entity, "world_point", world_point, out, camera2d_world_to_screen))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera2d_fit_zoom(
    entity: FfiEntity,
    world_size: In<'_, FfiVec2>,
    out: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| project_camera2d_point(entity, "world_size", world_size, out, camera2d_fit_zoom))
}
