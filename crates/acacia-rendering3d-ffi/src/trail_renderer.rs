//! FFI exports for the `TrailRenderer` component: its lifetime, sampling
//! distance, taper, joint tessellation, alignment, texture mode, emission
//! state, and clear. Writes validate immediately and route through
//! `acacia_scripting_core::checked_write`, and getters read through the same
//! overlay.

use acacia_core::{Color, Entity};
use acacia_ffi_abi::{ArgError, Out};
use acacia_line::TrailRenderer;
use acacia_line::engine;
use acacia_rendering_ffi::rendering_error::rendering_call;
use acacia_scripting_core::checked_write::{read_component_with, write_component, write_component_with_status};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::validation::bool_from_u8;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use crate::rendering_error::line_refused;

const TRAIL_RENDERER_OVERLAY_KEY: &str = "acacia.render3d.trail_renderer";
const MISSING_TRAIL_RENDERER: &str = "entity has no TrailRenderer";

/// Run `read` on the entity's `TrailRenderer` as a script sees it.
fn read_trail(entity: FfiEntity, read: impl FnOnce(&TrailRenderer) -> StatusCode) -> StatusCode {
    read_component_with(
        Entity::from(entity),
        TRAIL_RENDERER_OVERLAY_KEY,
        MISSING_TRAIL_RENDERER,
        read,
    )
    .unwrap_or_else(|status| status)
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
pub extern "C" fn acacia_trail_renderer_get_time(entity: FfiEntity, out_time: Out<'_, f32>) -> StatusCode {
    rendering_call(|| {
        if out_time.is_null() {
            return report("out_time", ArgError::Null { len: None });
        }
        read_trail(entity, |trail| {
            out_time.write(trail.time());
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_time(entity: FfiEntity, time: f32) -> StatusCode {
    rendering_call(|| {
        write_component_with_status(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_time(current, time),
            engine::apply_trail_set_time,
            line_refused,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_min_vertex_distance(
    entity: FfiEntity,
    out_distance: Out<'_, f32>,
) -> StatusCode {
    rendering_call(|| {
        if out_distance.is_null() {
            return report("out_distance", ArgError::Null { len: None });
        }
        read_trail(entity, |trail| {
            out_distance.write(trail.min_vertex_distance());
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_min_vertex_distance(entity: FfiEntity, dist: f32) -> StatusCode {
    rendering_call(|| {
        write_component_with_status(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_min_vertex_distance(current, dist),
            engine::apply_trail_set_min_vertex_distance,
            line_refused,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_start_width(entity: FfiEntity, out_width: Out<'_, f32>) -> StatusCode {
    rendering_call(|| {
        if out_width.is_null() {
            return report("out_width", ArgError::Null { len: None });
        }
        read_trail(entity, |trail| {
            out_width.write(trail.start_width());
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_start_width(entity: FfiEntity, width: f32) -> StatusCode {
    rendering_call(|| {
        write_component_with_status(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_start_width(current, width),
            engine::apply_trail_set_start_width,
            line_refused,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_end_width(entity: FfiEntity, out_width: Out<'_, f32>) -> StatusCode {
    rendering_call(|| {
        if out_width.is_null() {
            return report("out_width", ArgError::Null { len: None });
        }
        read_trail(entity, |trail| {
            out_width.write(trail.end_width());
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_end_width(entity: FfiEntity, width: f32) -> StatusCode {
    rendering_call(|| {
        write_component_with_status(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_end_width(current, width),
            engine::apply_trail_set_end_width,
            line_refused,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_start_color(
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
        read_trail(entity, |trail| {
            write_color_out(trail.start_color(), out_r, out_g, out_b, out_a)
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
    rendering_call(|| {
        write_component_with_status(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |_| engine::check_line_color(r, g, b, a),
            engine::apply_trail_set_start_color,
            line_refused,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_end_color(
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
        read_trail(entity, |trail| {
            write_color_out(trail.end_color(), out_r, out_g, out_b, out_a)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_end_color(entity: FfiEntity, r: f32, g: f32, b: f32, a: f32) -> StatusCode {
    rendering_call(|| {
        write_component_with_status(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |_| engine::check_line_color(r, g, b, a),
            engine::apply_trail_set_end_color,
            line_refused,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_corner_vertices(entity: FfiEntity, out_count: Out<'_, i32>) -> StatusCode {
    rendering_call(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        read_trail(entity, |trail| {
            let Ok(count) = i32::try_from(trail.corner_vertices()) else {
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
pub extern "C" fn acacia_trail_renderer_set_corner_vertices(entity: FfiEntity, count: i32) -> StatusCode {
    rendering_call(|| {
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |_| u32::try_from(count).map_err(|_| "the corner vertex count is negative"),
            engine::apply_trail_set_corner_vertices,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_end_cap_vertices(entity: FfiEntity, out_count: Out<'_, i32>) -> StatusCode {
    rendering_call(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        read_trail(entity, |trail| {
            let Ok(count) = i32::try_from(trail.end_cap_vertices()) else {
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
pub extern "C" fn acacia_trail_renderer_set_end_cap_vertices(entity: FfiEntity, count: i32) -> StatusCode {
    rendering_call(|| {
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |_| u32::try_from(count).map_err(|_| "the end cap vertex count is negative"),
            engine::apply_trail_set_end_cap_vertices,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_alignment(entity: FfiEntity, out_value: Out<'_, i32>) -> StatusCode {
    rendering_call(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        read_trail(entity, |trail| {
            out_value.write(trail.alignment() as i32);
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_alignment(entity: FfiEntity, alignment: i32) -> StatusCode {
    rendering_call(|| {
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |_| engine::line_alignment_from_i32(alignment).ok_or("invalid alignment value"),
            engine::apply_trail_set_alignment,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_texture_mode(entity: FfiEntity, out_value: Out<'_, i32>) -> StatusCode {
    rendering_call(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        read_trail(entity, |trail| {
            out_value.write(trail.texture_mode() as i32);
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_texture_mode(entity: FfiEntity, mode: i32) -> StatusCode {
    rendering_call(|| {
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |_| engine::texture_mode_from_i32(mode).ok_or("invalid texture mode value"),
            engine::apply_trail_set_texture_mode,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_autodestruct(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    rendering_call(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        read_trail(entity, |trail| {
            out_value.write(u8::from(trail.autodestruct()));
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_autodestruct(entity: FfiEntity, autodestruct: u8) -> StatusCode {
    rendering_call(|| {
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
pub extern "C" fn acacia_trail_renderer_get_emitting(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    rendering_call(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        read_trail(entity, |trail| {
            out_value.write(u8::from(trail.emitting()));
            StatusCode::Ok
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_emitting(entity: FfiEntity, emitting: u8) -> StatusCode {
    rendering_call(|| {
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

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_clear(entity: FfiEntity) -> StatusCode {
    rendering_call(|| {
        write_component::<TrailRenderer, _, core::convert::Infallible>(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |_| Ok(()),
            engine::apply_trail_clear,
        )
    })
}
