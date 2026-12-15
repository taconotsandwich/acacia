//! FFI exports for the `LineRenderer` component: its point list, widths,
//! colours, joint tessellation and texture mapping. Setters defer during script
//! dispatch through the world command queue, and the point list reads back
//! through a byte overlay so a script observes its own pending writes.

use acacia_line::{LineAlignment, LineRenderer, TextureMode};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{with_alive_entity, with_component_mut_or_report};
pub(super) use acacia_scripting_core::ffi::validation::require_finite_vec3;
use acacia_scripting_core::ffi::validation::{
    bool_from_u8, require_non_negative as require_finite_nonnegative, require_unit,
};
use acacia_scripting_core::script_commands;

/// Helper: access the LineRenderer on a live entity, mutably.
pub(super) fn with_line_renderer_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut LineRenderer) -> StatusCode + Send + Sync + 'static,
{
    if script_commands::is_deferred() {
        return with_alive_entity(acacia_core::Entity::from(entity), |world, e| {
            if world.get_component::<LineRenderer>(e).is_none() {
                set_last_error("entity has no LineRenderer");
                return Err(StatusCode::ComponentNotFound);
            }
            script_commands::push_world_command(move |world| {
                if let Some(lr) = world.get_component_mut::<LineRenderer>(e) {
                    let _ = f(lr);
                }
            });
            Ok(StatusCode::Ok)
        })
        .unwrap_or_else(|status| status);
    }

    with_component_mut_or_report::<LineRenderer>(entity, "entity has no LineRenderer", f)
}

mod points;
pub use points::{
    acacia_line_renderer_get_position, acacia_line_renderer_set_point_count, acacia_line_renderer_set_position,
    acacia_line_renderer_set_positions,
};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_start_width(entity: FfiEntity, width: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let width = match require_finite_nonnegative(width, "start_width") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_line_renderer_mut(entity, move |lr| {
            lr.start_width = width;
            lr.dirty = true;
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_end_width(entity: FfiEntity, width: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let width = match require_finite_nonnegative(width, "end_width") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_line_renderer_mut(entity, move |lr| {
            lr.end_width = width;
            lr.dirty = true;
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_start_color(
    entity: FfiEntity,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let r = match require_unit(r, "start_color.r") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let g = match require_unit(g, "start_color.g") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let b = match require_unit(b, "start_color.b") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let a = match require_unit(a, "start_color.a") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_line_renderer_mut(entity, move |lr| {
            lr.start_color = acacia_core::Color::new(r, g, b, a);
            lr.dirty = true;
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_end_color(entity: FfiEntity, r: f32, g: f32, b: f32, a: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let r = match require_unit(r, "end_color.r") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let g = match require_unit(g, "end_color.g") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let b = match require_unit(b, "end_color.b") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let a = match require_unit(a, "end_color.a") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_line_renderer_mut(entity, move |lr| {
            lr.end_color = acacia_core::Color::new(r, g, b, a);
            lr.dirty = true;
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_corner_vertices(entity: FfiEntity, count: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if count < 0 {
            set_last_error("corner vertex count cannot be negative");
            return StatusCode::InvalidArgument;
        }
        let count = count as u32;
        with_line_renderer_mut(entity, move |lr| {
            lr.corner_vertices = count;
            lr.dirty = true;
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_end_cap_vertices(entity: FfiEntity, count: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if count < 0 {
            set_last_error("end cap vertex count cannot be negative");
            return StatusCode::InvalidArgument;
        }
        let count = count as u32;
        with_line_renderer_mut(entity, move |lr| {
            lr.end_cap_vertices = count;
            lr.dirty = true;
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_use_world_space(entity: FfiEntity, use_world: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let use_world = match bool_from_u8(use_world, "use_world_space") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_line_renderer_mut(entity, move |lr| {
            lr.use_world_space = use_world;
            lr.dirty = true;
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_alignment(entity: FfiEntity, alignment: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let Some(alignment) = LineAlignment::from_i32(alignment) else {
            set_last_error("invalid alignment value");
            return StatusCode::InvalidArgument;
        };
        with_line_renderer_mut(entity, move |lr| {
            lr.alignment = alignment;
            lr.dirty = true;
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_texture_mode(entity: FfiEntity, mode: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let Some(mode) = TextureMode::from_i32(mode) else {
            set_last_error("invalid texture mode value");
            return StatusCode::InvalidArgument;
        };
        with_line_renderer_mut(entity, move |lr| {
            lr.texture_mode = mode;
            lr.dirty = true;
            StatusCode::Ok
        })
    })
}
