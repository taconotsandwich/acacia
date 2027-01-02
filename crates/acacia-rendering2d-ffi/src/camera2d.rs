use core::cell::Cell;

use crate::overlays::{overlay_get_camera_2d, overlay_record_camera_2d};
use crate::types::FfiCamera2D;
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{World, WorldAccess};
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_render2d::{Camera2D, Camera2DError, PixelsPerUnit};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::{read_world, with_alive_entity};
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::types::FfiEntity;
use acacia_scripting_ffi::domain_commands::{push_domain_command, register_domain_command};

mod layout;
use layout::{camera_to_ffi, check_camera_2d_ffi, ffi_from_pending, pending_from_ffi};
mod projection;
pub use projection::{acacia_camera2d_fit_zoom, acacia_camera2d_screen_to_world, acacia_camera2d_world_to_screen};

struct SetCamera2D {
    entity: Entity,
    camera: Camera2D,
}

pub(crate) fn register() {
    register_domain_command::<SetCamera2D>(|world, command| {
        if world.is_alive(command.entity)
            && let Some(mut camera) = world.get_component_mut::<Camera2D>(command.entity)
        {
            *camera = command.camera;
        }
    });
}

const CAMERA_2D_NO_ERROR: u8 = u8::MAX;

thread_local! {
    static REFUSED: Cell<u8> = const { Cell::new(CAMERA_2D_NO_ERROR) };
}

/// Run a camera call, forgetting the error of an earlier one.
fn camera_call(call: impl FnOnce() -> StatusCode) -> StatusCode {
    REFUSED.set(CAMERA_2D_NO_ERROR);
    acacia_ffi_abi::guard(call)
}

/// Keep the code and the text of `error`.
fn refuse(error: Camera2DError) -> StatusCode {
    REFUSED.set(error as u8);
    set_last_error(&error.to_string());
    match error {
        Camera2DError::EntityDead => StatusCode::EntityDead,
        Camera2DError::MissingCamera => StatusCode::ComponentNotFound,
        _ => StatusCode::InvalidArgument,
    }
}

/// The place in C# `Camera2DError` of the error the last `Camera2D` call on
/// this thread was refused with, or 255 when that call succeeded or failed for
/// another reason. Reading it does not clear it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera2d_last_error() -> u8 {
    acacia_ffi_abi::guard_or(|| CAMERA_2D_NO_ERROR, || REFUSED.get())
}

fn require_camera_2d(world: &World, entity: Entity) -> Result<(), StatusCode> {
    let type_id = ComponentTypeId::of::<Camera2D>();
    if world.component_registry().get(type_id).is_none() {
        set_last_error("Camera2D component not registered (add SpritePlugin)");
        return Err(StatusCode::ComponentNotFound);
    }
    if !world.has_component_by_id(entity, type_id) {
        return Err(missing_camera_2d());
    }
    Ok(())
}

fn missing_camera_2d() -> StatusCode {
    refuse(Camera2DError::MissingCamera)
}

fn camera_2d(entity: FfiEntity) -> Result<FfiCamera2D, StatusCode> {
    with_alive_entity(Entity::from(entity), |world, entity| {
        require_camera_2d(world, entity)?;
        let live = world.get_component::<Camera2D>(entity).ok_or_else(missing_camera_2d)?;
        if is_deferred()
            && let Some(pending) = overlay_get_camera_2d(entity)
        {
            return Ok(ffi_from_pending(pending));
        }
        Ok(camera_to_ffi(&live))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera2d_get(entity: FfiEntity, out: Out<'_, FfiCamera2D>) -> StatusCode {
    camera_call(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        camera_2d(entity)
            .map(|camera| out.write(camera))
            .err()
            .unwrap_or(StatusCode::Ok)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_camera2d_set(entity: FfiEntity, data: In<'_, FfiCamera2D>) -> StatusCode {
    camera_call(|| match required(data) {
        Ok(&camera) => set_camera_2d(entity, camera),
        Err(err) => report("data", err),
    })
}

fn set_camera_2d(entity: FfiEntity, camera: FfiCamera2D) -> StatusCode {
    let validated = match check_camera_2d_ffi(camera) {
        Ok(validated) => validated,
        Err(status) => return status,
    };
    let deferred = is_deferred();
    let result = with_alive_entity(Entity::from(entity), |world, entity| {
        require_camera_2d(world, entity)?;
        let target = validated.into_camera().target_texture();
        if let Err(err) = acacia_render::render_texture_asset::check_camera_target_texture_in_world(world, target) {
            set_last_error(&err.to_string());
            return Err(match err {
                acacia_render::TargetTextureError::UnsupportedFormat => StatusCode::Unsupported,
                _ => StatusCode::InvalidArgument,
            });
        }
        if deferred {
            overlay_record_camera_2d(entity, pending_from_ffi(camera));
            push_domain_command(SetCamera2D {
                entity,
                camera: validated.into_camera(),
            });
            return Ok(());
        }
        let written = WorldAccess::from_shared(world).with_component_mut_by_id(
            entity,
            ComponentTypeId::of::<Camera2D>(),
            |mut slot| {
                acacia_render2d::engine::apply_camera_2d(slot.typed_mut::<Camera2D>()?, validated);
                Some(())
            },
        );
        written.flatten().ok_or_else(missing_camera_2d)
    });
    result.err().unwrap_or(StatusCode::Ok)
}

/// Read the active [`PixelsPerUnit`] resource into `out_value` (writes the
/// default 100.0 when the resource is absent).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_pixels_per_unit_get(out_value: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        match read_world(|world| {
            world
                .get_resource::<PixelsPerUnit>()
                .map_or(PixelsPerUnit::default().value(), |ppu| ppu.value())
        }) {
            Some(value) => {
                out_value.write(value);
                StatusCode::Ok
            }
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg(test)]
#[path = "tests/camera2d.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/camera2d_ffi.rs"]
mod ffi_tests;
