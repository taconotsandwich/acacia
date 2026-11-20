use std::sync::OnceLock;

use acacia_core::Entity;

use crate::abi::{ArgError, In, Out, required};
use crate::error_buffer::{report, set_last_error};
use crate::ffi::access;
use crate::ffi::batch::write_result;
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiVec2};

#[derive(Clone, Copy, Debug)]
pub struct CameraProjectionError2D {
    pub status: StatusCode,
    pub message: &'static str,
}

impl CameraProjectionError2D {
    pub fn new(status: StatusCode, message: &'static str) -> Self {
        Self { status, message }
    }
}

pub type CameraProjectionFn2D =
    fn(&acacia_ecs::World, Entity, FfiVec2) -> Result<FfiVec2, CameraProjectionError2D>;

static CAMERA2D_SCREEN_TO_WORLD: OnceLock<CameraProjectionFn2D> = OnceLock::new();
static CAMERA2D_FIT_ZOOM: OnceLock<CameraFitZoomFn2D> = OnceLock::new();

static CAMERA2D_WORLD_TO_SCREEN: OnceLock<CameraProjectionFn2D> = OnceLock::new();

pub type CameraFitZoomFn2D =
    fn(&acacia_ecs::World, Entity, FfiVec2) -> Result<f32, CameraProjectionError2D>;

pub fn install_camera2d_fit_zoom_adapter(fit_zoom: CameraFitZoomFn2D) {
    let _ = CAMERA2D_FIT_ZOOM.set(fit_zoom);
}

pub fn install_camera2d_projection_adapters(
    screen_to_world: CameraProjectionFn2D,
    world_to_screen: CameraProjectionFn2D,
) {
    let _ = CAMERA2D_SCREEN_TO_WORLD.set(screen_to_world);
    let _ = CAMERA2D_WORLD_TO_SCREEN.set(world_to_screen);
}

fn project_camera2d_point(
    entity: FfiEntity,
    input_name: &'static str,
    input: In<'_, FfiVec2>,
    out: Out<'_, FfiVec2>,
    adapter: Option<CameraProjectionFn2D>,
    missing_adapter_message: &'static str,
) -> StatusCode {
    let point = match required(input) {
        Ok(&point) => point,
        Err(err) => return report(input_name, err),
    };
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    let Some(project) = adapter else {
        set_last_error(missing_adapter_message);
        return StatusCode::InternalError;
    };
    write_result(out, adapt(entity, |world, e| project(world, e, point)))
}

/// Run `adapter` on the live entity, reporting its refusal.
fn adapt<T>(
    entity: FfiEntity,
    adapter: impl FnOnce(&acacia_ecs::World, Entity) -> Result<T, CameraProjectionError2D>,
) -> Result<T, StatusCode> {
    access::with_world_status(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        adapter(world, e).map_err(|err| {
            set_last_error(err.message);
            err.status
        })
    })
}

/// Convert a screen-space pixel point into world-space.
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
        CAMERA2D_SCREEN_TO_WORLD.get().copied(),
        "Camera2D.ScreenToWorld adapter is not installed (add SpritePlugin)",
    )
}

/// Convert a world-space point into screen-space pixels.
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
        CAMERA2D_WORLD_TO_SCREEN.get().copied(),
        "Camera2D.WorldToScreen adapter is not installed (add SpritePlugin)",
    )
}

/// Calculate a zoom that fits a positive world-space extent into the camera viewport.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera2d_fit_zoom(
    entity: FfiEntity,
    world_size: In<'_, FfiVec2>,
    out: Out<'_, f32>,
) -> StatusCode {
    let size = match required(world_size) {
        Ok(&size) => size,
        Err(err) => return report("world_size", err),
    };
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    let Some(fit) = CAMERA2D_FIT_ZOOM.get() else {
        set_last_error("Camera2D.FitViewport adapter is not installed (add SpritePlugin)");
        return StatusCode::InternalError;
    };
    write_result(out, adapt(entity, |world, e| fit(world, e, size)))
}
