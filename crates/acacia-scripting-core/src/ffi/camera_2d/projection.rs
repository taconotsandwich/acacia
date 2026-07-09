use std::sync::OnceLock;

use acacia_core::Entity;

use crate::error_buffer::set_last_error;
use crate::ffi::world_ptr::with_world;
use crate::status::StatusCode;
use crate::types::{FfiEntity, FfiVec2};

#[derive(Clone, Copy, Debug)]
pub struct Camera2DProjectionError {
    pub status: StatusCode,
    pub message: &'static str,
}

impl Camera2DProjectionError {
    pub fn new(status: StatusCode, message: &'static str) -> Self {
        Self { status, message }
    }
}

pub type Camera2DProjectionFn =
    fn(&acacia_ecs::World, Entity, FfiVec2) -> Result<FfiVec2, Camera2DProjectionError>;

static CAMERA2D_SCREEN_TO_WORLD: OnceLock<Camera2DProjectionFn> = OnceLock::new();
static CAMERA2D_WORLD_TO_SCREEN: OnceLock<Camera2DProjectionFn> = OnceLock::new();

pub fn install_camera2d_projection_adapters(
    screen_to_world: Camera2DProjectionFn,
    world_to_screen: Camera2DProjectionFn,
) {
    let _ = CAMERA2D_SCREEN_TO_WORLD.set(screen_to_world);
    let _ = CAMERA2D_WORLD_TO_SCREEN.set(world_to_screen);
}

fn project_camera2d_point(
    entity: FfiEntity,
    input: *const FfiVec2,
    out: *mut FfiVec2,
    adapter: Option<Camera2DProjectionFn>,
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
#[no_mangle]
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
#[no_mangle]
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
