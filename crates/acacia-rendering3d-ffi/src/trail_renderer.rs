//! FFI exports for the `TrailRenderer` component: its lifetime, sampling
//! distance, taper and emission state. Writes validate immediately and route
//! through `acacia_scripting_core::checked_write`.

use acacia_core::{Color, Entity};
use acacia_line::TrailRenderer;
use acacia_line::engine;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::checked_write::write_component;
use acacia_scripting_core::ffi::validation::bool_from_u8;

const TRAIL_RENDERER_OVERLAY_KEY: &str = "acacia.render3d.trail_renderer";
const MISSING_TRAIL_RENDERER: &str = "entity has no TrailRenderer";

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_time(entity: FfiEntity, time: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_time(current, time),
            engine::apply_trail_set_time,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_min_vertex_distance(entity: FfiEntity, dist: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_min_vertex_distance(current, dist),
            engine::apply_trail_set_min_vertex_distance,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_start_width(entity: FfiEntity, width: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_start_width(current, width),
            engine::apply_trail_set_start_width,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_end_width(entity: FfiEntity, width: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_end_width(current, width),
            engine::apply_trail_set_end_width,
        )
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
    acacia_ffi_abi::guard(|| {
        let color = Color::new(r, g, b, a);
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_start_color(current, color),
            engine::apply_trail_set_start_color,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_end_color(entity: FfiEntity, r: f32, g: f32, b: f32, a: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let color = Color::new(r, g, b, a);
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_end_color(current, color),
            engine::apply_trail_set_end_color,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_autodestruct(entity: FfiEntity, autodestruct: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let autodestruct = match bool_from_u8(autodestruct, "autodestruct") {
            Ok(value) => value,
            Err(status) => return status,
        };
        write_component::<TrailRenderer, _, core::convert::Infallible>(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |_| Ok(autodestruct),
            engine::apply_trail_set_autodestruct,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_emitting(entity: FfiEntity, emitting: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let emitting = match bool_from_u8(emitting, "emitting") {
            Ok(value) => value,
            Err(status) => return status,
        };
        write_component::<TrailRenderer, _, core::convert::Infallible>(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |_| Ok(emitting),
            engine::apply_trail_set_emitting,
        )
    })
}
