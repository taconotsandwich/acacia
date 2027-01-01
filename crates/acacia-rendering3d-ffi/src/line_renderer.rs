//! FFI exports for the `LineRenderer` component: its point list, widths,
//! colours, joint tessellation, loop flag and texture mapping. Writes validate
//! immediately and route through `acacia_scripting_core::checked_write`, and
//! getters read through the same overlay.

use acacia_core::{Color, Entity};
use acacia_ffi_abi::{ArgError, Out};
use acacia_line::LineRenderer;
use acacia_line::engine;
use acacia_rendering_ffi::rendering_error::rendering_call;
use acacia_scripting_core::checked_write::{read_component_with, write_component, write_component_with_status};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::validation::bool_from_u8;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use crate::rendering_error::line_refused;

pub(super) const LINE_RENDERER_OVERLAY_KEY: &str = "acacia.render3d.line_renderer";
pub(super) const MISSING_LINE_RENDERER: &str = "entity has no LineRenderer";

mod points;
pub use points::{
    acacia_line_renderer_get_point_count, acacia_line_renderer_get_position, acacia_line_renderer_get_positions,
    acacia_line_renderer_set_point_count, acacia_line_renderer_set_position, acacia_line_renderer_set_positions,
};

/// Run `read` on the entity's `LineRenderer` as a script sees it.
fn read_line(entity: FfiEntity, read: impl FnOnce(&LineRenderer) -> StatusCode) -> StatusCode {
    read_component_with(
        Entity::from(entity),
        LINE_RENDERER_OVERLAY_KEY,
        MISSING_LINE_RENDERER,
        read,
    )
    .unwrap_or_else(|status| status)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_get_start_width(entity: FfiEntity, out_width: Out<'_, f32>) -> StatusCode {
    rendering_call(|| {
        if out_width.is_null() {
            return report("out_width", ArgError::Null { len: None });
        }
        read_line(entity, |line| {
            out_width.write(line.start_width());
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_start_width(entity: FfiEntity, width: f32) -> StatusCode {
    rendering_call(|| {
        write_component_with_status(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |current| engine::check_line_set_start_width(current, width),
            engine::apply_line_set_start_width,
            line_refused,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_get_end_width(entity: FfiEntity, out_width: Out<'_, f32>) -> StatusCode {
    rendering_call(|| {
        if out_width.is_null() {
            return report("out_width", ArgError::Null { len: None });
        }
        read_line(entity, |line| {
            out_width.write(line.end_width());
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_end_width(entity: FfiEntity, width: f32) -> StatusCode {
    rendering_call(|| {
        write_component_with_status(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |current| engine::check_line_set_end_width(current, width),
            engine::apply_line_set_end_width,
            line_refused,
        )
    })
}

fn write_color_out(
    color: Color,
    out_r: Out<'_, f32>,
    out_g: Out<'_, f32>,
    out_b: Out<'_, f32>,
    out_a: Out<'_, f32>,
) -> StatusCode {
    out_r.write(color.r());
    out_g.write(color.g());
    out_b.write(color.b());
    out_a.write(color.a());
    StatusCode::Ok
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_get_start_color(
    entity: FfiEntity,
    out_r: Out<'_, f32>,
    out_g: Out<'_, f32>,
    out_b: Out<'_, f32>,
    out_a: Out<'_, f32>,
) -> StatusCode {
    rendering_call(|| {
        if out_r.is_null() {
            return report("out_r", ArgError::Null { len: None });
        }
        if out_g.is_null() {
            return report("out_g", ArgError::Null { len: None });
        }
        if out_b.is_null() {
            return report("out_b", ArgError::Null { len: None });
        }
        if out_a.is_null() {
            return report("out_a", ArgError::Null { len: None });
        }
        read_line(entity, |line| {
            write_color_out(line.start_color(), out_r, out_g, out_b, out_a)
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
    rendering_call(|| {
        write_component_with_status(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |_| engine::check_line_color(r, g, b, a),
            engine::apply_line_set_start_color,
            line_refused,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_get_end_color(
    entity: FfiEntity,
    out_r: Out<'_, f32>,
    out_g: Out<'_, f32>,
    out_b: Out<'_, f32>,
    out_a: Out<'_, f32>,
) -> StatusCode {
    rendering_call(|| {
        if out_r.is_null() {
            return report("out_r", ArgError::Null { len: None });
        }
        if out_g.is_null() {
            return report("out_g", ArgError::Null { len: None });
        }
        if out_b.is_null() {
            return report("out_b", ArgError::Null { len: None });
        }
        if out_a.is_null() {
            return report("out_a", ArgError::Null { len: None });
        }
        read_line(entity, |line| {
            write_color_out(line.end_color(), out_r, out_g, out_b, out_a)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_end_color(entity: FfiEntity, r: f32, g: f32, b: f32, a: f32) -> StatusCode {
    rendering_call(|| {
        write_component_with_status(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |_| engine::check_line_color(r, g, b, a),
            engine::apply_line_set_end_color,
            line_refused,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_get_corner_vertices(entity: FfiEntity, out_count: Out<'_, i32>) -> StatusCode {
    rendering_call(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        read_line(entity, |line| {
            let Ok(count) = i32::try_from(line.corner_vertices()) else {
                set_last_error("corner vertices exceeds i32");
                return StatusCode::InternalError;
            };
            out_count.write(count);
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_corner_vertices(entity: FfiEntity, count: i32) -> StatusCode {
    rendering_call(|| {
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |_| u32::try_from(count).map_err(|_| "the corner vertex count is negative"),
            engine::apply_line_set_corner_vertices,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_get_end_cap_vertices(entity: FfiEntity, out_count: Out<'_, i32>) -> StatusCode {
    rendering_call(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        read_line(entity, |line| {
            let Ok(count) = i32::try_from(line.end_cap_vertices()) else {
                set_last_error("end cap vertices exceeds i32");
                return StatusCode::InternalError;
            };
            out_count.write(count);
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_end_cap_vertices(entity: FfiEntity, count: i32) -> StatusCode {
    rendering_call(|| {
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |_| u32::try_from(count).map_err(|_| "the end cap vertex count is negative"),
            engine::apply_line_set_end_cap_vertices,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_get_use_world_space(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    rendering_call(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        read_line(entity, |line| {
            out_value.write(u8::from(line.use_world_space()));
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_use_world_space(entity: FfiEntity, use_world: u8) -> StatusCode {
    rendering_call(|| {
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
pub extern "C" fn acacia_line_renderer_get_alignment(entity: FfiEntity, out_value: Out<'_, i32>) -> StatusCode {
    rendering_call(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        read_line(entity, |line| {
            out_value.write(line.alignment() as i32);
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_alignment(entity: FfiEntity, alignment: i32) -> StatusCode {
    rendering_call(|| {
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |_| engine::line_alignment_from_i32(alignment).ok_or("invalid alignment value"),
            engine::apply_line_set_alignment,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_get_texture_mode(entity: FfiEntity, out_value: Out<'_, i32>) -> StatusCode {
    rendering_call(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        read_line(entity, |line| {
            out_value.write(line.texture_mode() as i32);
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_texture_mode(entity: FfiEntity, mode: i32) -> StatusCode {
    rendering_call(|| {
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |_| engine::texture_mode_from_i32(mode).ok_or("invalid texture mode value"),
            engine::apply_line_set_texture_mode,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_get_loop_line(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    rendering_call(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        read_line(entity, |line| {
            out_value.write(u8::from(line.loop_line()));
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_loop_line(entity: FfiEntity, loop_line: u8) -> StatusCode {
    rendering_call(|| {
        let loop_line = match bool_from_u8(loop_line, "loop_line") {
            Ok(value) => value,
            Err(status) => return status,
        };
        write_component::<LineRenderer, _, core::convert::Infallible>(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |_| Ok(loop_line),
            engine::apply_line_set_loop_line,
        )
    })
}
