use crate::overlays::overlay_get_camera_2d;
use acacia_core::Entity;
use acacia_ecs::{Transform2D, World};
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access;
use acacia_scripting_core::ffi::transform2d::world::world_transform_2d;
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::types::{FfiEntity, FfiVec2};
use glam::Vec2;

fn camera2d_context(world: &World, entity: Entity) -> Result<(Camera2D, Vec2, ScreenSize, PixelsPerUnit), StatusCode> {
    let mut camera = world
        .get_component::<Camera2D>(entity)
        .map(|camera| *camera)
        .ok_or_else(super::missing_camera_2d)?;
    if is_deferred()
        && let Some(pending) = overlay_get_camera_2d(entity)
    {
        camera.set_zoom(pending.zoom);
        camera.set_viewport(acacia_render::CameraViewport {
            x: pending.viewport_x,
            y: pending.viewport_y,
            width: pending.viewport_width,
            height: pending.viewport_height,
        });
        camera.set_scaling_mode(match pending.scaling_mode {
            1 => acacia_render2d::PixelScalingMode::PixelPerfectViewport,
            2 => acacia_render2d::PixelScalingMode::PixelPerfectDirect,
            _ => acacia_render2d::PixelScalingMode::Free,
        });
        camera.set_framing_mode(match pending.framing_mode {
            1 => acacia_render2d::PixelFramingMode::Expand,
            2 => acacia_render2d::PixelFramingMode::Crop,
            3 => acacia_render2d::PixelFramingMode::Stretch,
            _ => acacia_render2d::PixelFramingMode::Letterbox,
        });
        camera.set_pixel_snap_mode(match pending.pixel_snap_mode {
            1 => acacia_render2d::PixelSnapMode::Transform,
            2 => acacia_render2d::PixelSnapMode::Vertex,
            _ => acacia_render2d::PixelSnapMode::None,
        });
        if pending.reference_width > 0 && pending.reference_height > 0 {
            camera.set_reference_resolution(glam::UVec2::new(pending.reference_width, pending.reference_height));
        }
    }
    let position = world_transform_2d(world, entity)
        .map(|transform| transform.position())
        .or_else(|| {
            world
                .get_component::<Transform2D>(entity)
                .map(|transform| transform.local_position())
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

pub(super) fn camera2d_screen_to_world(world: &World, entity: Entity, point: FfiVec2) -> Result<FfiVec2, StatusCode> {
    let (camera, position, screen, ppu) = camera2d_context(world, entity)?;
    let result = acacia_render2d::screen_to_world(&camera, position, Vec2::new(point.x, point.y), &screen, &ppu);
    Ok(FfiVec2 {
        x: result.x,
        y: result.y,
    })
}

pub(super) fn camera2d_world_to_screen(world: &World, entity: Entity, point: FfiVec2) -> Result<FfiVec2, StatusCode> {
    let (camera, position, screen, ppu) = camera2d_context(world, entity)?;
    let result = acacia_render2d::world_to_screen(&camera, position, Vec2::new(point.x, point.y), &screen, &ppu);
    Ok(FfiVec2 {
        x: result.x,
        y: result.y,
    })
}

pub(super) fn camera2d_fit_zoom(world: &World, entity: Entity, size: FfiVec2) -> Result<f32, StatusCode> {
    let (camera, _, screen, ppu) = camera2d_context(world, entity)?;
    camera
        .fit_zoom(Vec2::new(size.x, size.y), &screen, &ppu)
        .ok_or_else(|| {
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
