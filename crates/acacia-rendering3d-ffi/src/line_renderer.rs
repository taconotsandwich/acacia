//! FFI exports for the `LineRenderer` component: its point list, widths,
//! colours, joint tessellation and texture mapping. Writes validate immediately
//! and route through `acacia_scripting_core::checked_write`.

use acacia_core::{Color, Entity};
use acacia_line::LineRenderer;
use acacia_line::engine;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::checked_write::write_component;
use acacia_scripting_core::ffi::validation::bool_from_u8;
pub(super) use acacia_scripting_core::ffi::validation::require_finite_vec3;

pub(super) const LINE_RENDERER_OVERLAY_KEY: &str = "acacia.render3d.line_renderer";
pub(super) const MISSING_LINE_RENDERER: &str = "entity has no LineRenderer";

mod points;
pub use points::{
    acacia_line_renderer_get_position, acacia_line_renderer_set_point_count, acacia_line_renderer_set_position,
    acacia_line_renderer_set_positions,
};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_start_width(entity: FfiEntity, width: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |current| engine::check_line_set_start_width(current, width),
            engine::apply_line_set_start_width,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_end_width(entity: FfiEntity, width: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |current| engine::check_line_set_end_width(current, width),
            engine::apply_line_set_end_width,
        )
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
    acacia_ffi_abi::guard(|| {
        let color = Color::new(r, g, b, a);
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |current| engine::check_line_set_start_color(current, color),
            engine::apply_line_set_start_color,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_end_color(entity: FfiEntity, r: f32, g: f32, b: f32, a: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let color = Color::new(r, g, b, a);
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |current| engine::check_line_set_end_color(current, color),
            engine::apply_line_set_end_color,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_corner_vertices(entity: FfiEntity, count: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |current| engine::check_line_set_corner_vertices(current, count),
            engine::apply_line_set_corner_vertices,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_end_cap_vertices(entity: FfiEntity, count: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |current| engine::check_line_set_end_cap_vertices(current, count),
            engine::apply_line_set_end_cap_vertices,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_use_world_space(entity: FfiEntity, use_world: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let use_world = match bool_from_u8(use_world, "use_world_space") {
            Ok(value) => value,
            Err(status) => return status,
        };
        write_component::<LineRenderer, _, core::convert::Infallible>(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |_| Ok(use_world),
            engine::apply_line_set_use_world_space,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_alignment(entity: FfiEntity, alignment: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |current| engine::check_line_set_alignment(current, alignment),
            engine::apply_line_set_alignment,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_texture_mode(entity: FfiEntity, mode: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |current| engine::check_line_set_texture_mode(current, mode),
            engine::apply_line_set_texture_mode,
        )
    })
}
