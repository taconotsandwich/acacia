use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_get_sprite_renderer, overlay_record_sprite_renderer_color,
    push_world_command,
};
use acacia_scripting_core::types::FfiColor;
use acacia_scripting_core::{FfiEntity, StatusCode};

use crate::SpriteRenderer;

/// Set a sprite's sRGB tint and alpha multiplier.
///
/// # Safety
/// `color` must point to one readable `FfiColor`.
#[no_mangle]
pub unsafe extern "C" fn acacia_render2d_sprite_renderer_set_color(
    entity: FfiEntity,
    color: *const FfiColor,
) -> StatusCode {
    let Some(color) = (unsafe { color.as_ref() }) else {
        set_last_error("null sprite color pointer");
        return StatusCode::InvalidArgument;
    };
    let rgba = [color.r, color.g, color.b, color.a];
    if !rgba
        .iter()
        .all(|channel| channel.is_finite() && (0.0..=1.0).contains(channel))
    {
        set_last_error("sprite color channels must be finite and in range 0..1");
        return StatusCode::InvalidArgument;
    }
    let e = acacia_core::Entity::from(entity);
    let status = read_world(|world| {
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            StatusCode::EntityDead
        } else if world.get_component::<SpriteRenderer>(e).is_none() {
            set_last_error("entity has no SpriteRenderer");
            StatusCode::ComponentNotFound
        } else {
            StatusCode::Ok
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    });
    if status != StatusCode::Ok {
        return status;
    }
    let write = move |world: &mut acacia_ecs::World| {
        if let Some(renderer) = world.get_component_mut::<SpriteRenderer>(e) {
            renderer.color = rgba;
        }
    };
    if is_deferred() {
        overlay_record_sprite_renderer_color(e, rgba);
        push_world_command(write);
    } else {
        write_world(write);
    }
    StatusCode::Ok
}

/// Read a sprite's sRGB tint and alpha multiplier, including this script's pending write.
///
/// # Safety
/// `out_color` must point to one writable `FfiColor`.
#[no_mangle]
pub unsafe extern "C" fn acacia_render2d_sprite_renderer_get_color(
    entity: FfiEntity,
    out_color: *mut FfiColor,
) -> StatusCode {
    if out_color.is_null() {
        set_last_error("null sprite color output");
        return StatusCode::InvalidArgument;
    }
    read_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(renderer) = world.get_component::<SpriteRenderer>(e) else {
            set_last_error("entity has no SpriteRenderer");
            return StatusCode::ComponentNotFound;
        };
        let [r, g, b, a] = if is_deferred() {
            overlay_get_sprite_renderer(e)
                .and_then(|pending| pending.color)
                .unwrap_or(renderer.color)
        } else {
            renderer.color
        };
        unsafe {
            *out_color = FfiColor { r, g, b, a };
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}
