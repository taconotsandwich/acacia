use std::sync::OnceLock;

use acacia_core::Entity;

use crate::error_buffer::set_last_error;
use crate::ffi::world_ptr::with_world;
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
    input: *const FfiVec2,
    out: *mut FfiVec2,
    adapter: Option<CameraProjectionFn2D>,
    missing_adapter_message: &'static str,
) -> StatusCode {
    if input.is_null() || out.is_null() {
        set_last_error("null pointer passed to Camera2D projection");
        return StatusCode::InvalidArgument;
    }
    let Some(project) = adapter else {
        set_last_error(missing_adapter_message);
        return StatusCode::InternalError;
    };
    let point = unsafe { *input };

    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match project(world, e, point) {
            Ok(result) => {
                unsafe {
                    *out = result;
                }
                StatusCode::Ok
            }
            Err(err) => {
                set_last_error(err.message);
                err.status
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Convert a screen-space pixel point into world-space.
///
/// # Safety
///
/// `screen_point` and `out` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera2d_screen_to_world(
    entity: FfiEntity,
    screen_point: *const FfiVec2,
    out: *mut FfiVec2,
) -> StatusCode {
    project_camera2d_point(
        entity,
        screen_point,
        out,
        CAMERA2D_SCREEN_TO_WORLD.get().copied(),
        "Camera2D.ScreenToWorld adapter is not installed (add SpritePlugin)",
    )
}

/// Convert a world-space point into screen-space pixels.
///
/// # Safety
///
/// `world_point` and `out` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera2d_world_to_screen(
    entity: FfiEntity,
    world_point: *const FfiVec2,
    out: *mut FfiVec2,
) -> StatusCode {
    project_camera2d_point(
        entity,
        world_point,
        out,
        CAMERA2D_WORLD_TO_SCREEN.get().copied(),
        "Camera2D.WorldToScreen adapter is not installed (add SpritePlugin)",
    )
}

/// Calculate a zoom that fits a positive world-space extent into the camera viewport.
///
/// # Safety
/// `world_size` and `out` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_camera2d_fit_zoom(
    entity: FfiEntity,
    world_size: *const FfiVec2,
    out: *mut f32,
) -> StatusCode {
    if world_size.is_null() || out.is_null() {
        set_last_error("null pointer passed to Camera2D fitting");
        return StatusCode::InvalidArgument;
    }
    let Some(fit) = CAMERA2D_FIT_ZOOM.get() else {
        set_last_error("Camera2D.FitViewport adapter is not installed (add SpritePlugin)");
        return StatusCode::InternalError;
    };
    let size = unsafe { *world_size };
    with_world(|world| {
        let entity = Entity::from(entity);
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match fit(world, entity, size) {
            Ok(zoom) => {
                unsafe { *out = zoom };
                StatusCode::Ok
            }
            Err(error) => {
                set_last_error(error.message);
                error.status
            }
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}
