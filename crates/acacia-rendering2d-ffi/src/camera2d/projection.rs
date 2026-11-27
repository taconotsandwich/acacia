use crate::overlays::overlay_get_camera_2d;
use acacia_core::Entity;
use acacia_ecs::{GlobalTransform2D, LocalTransform2D, World};
use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access;
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::types::{FfiEntity, FfiVec2};
use glam::Vec2;

fn camera2d_context(
    world: &World,
    entity: Entity,
) -> Result<(Camera2D, Vec2, ScreenSize, PixelsPerUnit), StatusCode> {
    let mut camera = world
        .get_component::<Camera2D>(entity)
        .map(|camera| *camera)
        .ok_or_else(super::missing_camera_2d)?;
    if is_deferred()
        && let Some(pending) = overlay_get_camera_2d(entity)
    {
        camera.zoom = pending.zoom;
        camera.viewport = [
            pending.viewport_x,
            pending.viewport_y,
            pending.viewport_width,
            pending.viewport_height,
        ];
    }
    let position = world
        .get_component::<GlobalTransform2D>(entity)
        .map(|transform| transform.position)
        .or_else(|| {
            world
                .get_component::<LocalTransform2D>(entity)
                .map(|transform| transform.position)
        })
        .unwrap_or(Vec2::ZERO);
    let screen = world
        .get_resource::<ScreenSize>()
        .map(|screen| *screen)
        .unwrap_or_default();
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .map(|ppu| *ppu)
        .unwrap_or_default();
    Ok((camera, position, screen, ppu))
}

pub(super) fn camera2d_screen_to_world(
    world: &World,
    entity: Entity,
    point: FfiVec2,
) -> Result<FfiVec2, StatusCode> {
    let (camera, position, screen, ppu) = camera2d_context(world, entity)?;
    let result = acacia_render2d::screen_to_world(
        &camera,
        position,
        Vec2::new(point.x, point.y),
        &screen,
        &ppu,
    );
    Ok(FfiVec2 {
        x: result.x,
        y: result.y,
    })
}

pub(super) fn camera2d_world_to_screen(
    world: &World,
    entity: Entity,
    point: FfiVec2,
) -> Result<FfiVec2, StatusCode> {
    let (camera, position, screen, ppu) = camera2d_context(world, entity)?;
    let result = acacia_render2d::world_to_screen(
        &camera,
        position,
        Vec2::new(point.x, point.y),
        &screen,
        &ppu,
    );
    Ok(FfiVec2 {
        x: result.x,
        y: result.y,
    })
}

pub(super) fn camera2d_fit_zoom(
    world: &World,
    entity: Entity,
    size: FfiVec2,
) -> Result<f32, StatusCode> {
    let (camera, _, screen, ppu) = camera2d_context(world, entity)?;
    camera.fit_zoom(Vec2::new(size.x, size.y), &screen, &ppu).ok_or_else(|| {
        set_last_error("Camera2D fitting requires positive finite world extents, pixel density and screen size");
        StatusCode::InvalidArgument
    })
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
    access::with_world_status(|world| {
        let entity = Entity::from(entity);
        super::require_alive(world, entity)?;
        project(world, entity, point)
    })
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
    project_camera2d_point(
        entity,
        "screen_point",
        screen_point,
        out,
        camera2d_screen_to_world,
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera2d_world_to_screen(
    entity: FfiEntity,
    world_point: In<'_, FfiVec2>,
    out: Out<'_, FfiVec2>,
) -> StatusCode {
    project_camera2d_point(
        entity,
        "world_point",
        world_point,
        out,
        camera2d_world_to_screen,
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera2d_fit_zoom(
    entity: FfiEntity,
    world_size: In<'_, FfiVec2>,
    out: Out<'_, f32>,
) -> StatusCode {
    project_camera2d_point(entity, "world_size", world_size, out, camera2d_fit_zoom)
}
