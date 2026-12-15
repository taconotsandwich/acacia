//! FFI exports for the `TrailRenderer` component: its lifetime, sampling
//! distance, taper and emission state. Setters defer during script dispatch
//! through the world command queue.

use acacia_line::TrailRenderer;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{with_alive_entity, with_component_mut_or_report};
use acacia_scripting_core::ffi::validation::{
    bool_from_u8, require_non_negative as require_finite_nonnegative, require_unit,
};
use acacia_scripting_core::script_commands;

/// Helper: access the TrailRenderer on a live entity, mutably.
fn with_trail_renderer_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut TrailRenderer) -> StatusCode + Send + Sync + 'static,
{
    if script_commands::is_deferred() {
        return with_alive_entity(acacia_core::Entity::from(entity), |world, e| {
            if world.get_component::<TrailRenderer>(e).is_none() {
                set_last_error("entity has no TrailRenderer");
                return Err(StatusCode::ComponentNotFound);
            }
            script_commands::push_world_command(move |world| {
                if let Some(tr) = world.get_component_mut::<TrailRenderer>(e) {
                    let _ = f(tr);
                }
            });
            Ok(StatusCode::Ok)
        })
        .unwrap_or_else(|status| status);
    }

    with_component_mut_or_report::<TrailRenderer>(entity, "entity has no TrailRenderer", f)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_time(entity: FfiEntity, time: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let time = match require_finite_nonnegative(time, "time") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_trail_renderer_mut(entity, move |tr| {
            tr.time = time;
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_min_vertex_distance(entity: FfiEntity, dist: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let dist = match require_finite_nonnegative(dist, "min_vertex_distance") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_trail_renderer_mut(entity, move |tr| {
            tr.min_vertex_distance = dist;
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_start_width(entity: FfiEntity, width: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let width = match require_finite_nonnegative(width, "start_width") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_trail_renderer_mut(entity, move |tr| {
            tr.start_width = width;
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_end_width(entity: FfiEntity, width: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let width = match require_finite_nonnegative(width, "end_width") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_trail_renderer_mut(entity, move |tr| {
            tr.end_width = width;
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_start_color(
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
        with_trail_renderer_mut(entity, move |tr| {
            tr.start_color = acacia_core::Color::new(r, g, b, a);
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_end_color(entity: FfiEntity, r: f32, g: f32, b: f32, a: f32) -> StatusCode {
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
        with_trail_renderer_mut(entity, move |tr| {
            tr.end_color = acacia_core::Color::new(r, g, b, a);
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_autodestruct(entity: FfiEntity, autodestruct: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let autodestruct = match bool_from_u8(autodestruct, "autodestruct") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_trail_renderer_mut(entity, move |tr| {
            tr.autodestruct = autodestruct;
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_emitting(entity: FfiEntity, emitting: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let emitting = match bool_from_u8(emitting, "emitting") {
            Ok(value) => value,
            Err(status) => return status,
        };
        with_trail_renderer_mut(entity, move |tr| {
            tr.emitting = emitting;
            StatusCode::Ok
        })
    })
}
