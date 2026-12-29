//! FFI exports for the `TrailRenderer` component: its lifetime, sampling
//! distance, taper, joint tessellation, alignment, texture mode, emission
//! state, and clear. Writes validate immediately and route through
//! `acacia_scripting_core::checked_write`, and getters read through the same
//! overlay.

use acacia_core::{Color, Entity};
use acacia_ffi_abi::{ArgError, Out};
use acacia_line::TrailRenderer;
use acacia_line::engine;
use acacia_scripting_core::checked_write::{read_component, write_component};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::validation::bool_from_u8;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

const TRAIL_RENDERER_OVERLAY_KEY: &str = "acacia.render3d.trail_renderer";
const MISSING_TRAIL_RENDERER: &str = "entity has no TrailRenderer";

fn read_trail(entity: FfiEntity) -> Result<TrailRenderer, StatusCode> {
    read_component::<TrailRenderer>(Entity::from(entity), TRAIL_RENDERER_OVERLAY_KEY, MISSING_TRAIL_RENDERER)
}

fn write_color_out(
    color: Color,
    out_r: Out<'_, f32>,
    out_g: Out<'_, f32>,
    out_b: Out<'_, f32>,
    out_a: Out<'_, f32>,
) -> StatusCode {
    out_r.write(color.r);
    out_g.write(color.g);
    out_b.write(color.b);
    out_a.write(color.a);
    StatusCode::Ok
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_time(entity: FfiEntity, out_time: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_time.is_null() {
            return report("out_time", ArgError::Null { len: None });
        }
        match read_trail(entity) {
            Ok(trail) => {
                out_time.write(trail.time());
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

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
pub extern "C" fn acacia_trail_renderer_get_min_vertex_distance(
    entity: FfiEntity,
    out_distance: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_distance.is_null() {
            return report("out_distance", ArgError::Null { len: None });
        }
        match read_trail(entity) {
            Ok(trail) => {
                out_distance.write(trail.min_vertex_distance());
                StatusCode::Ok
            }
            Err(status) => status,
        }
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
pub extern "C" fn acacia_trail_renderer_get_start_width(entity: FfiEntity, out_width: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_width.is_null() {
            return report("out_width", ArgError::Null { len: None });
        }
        match read_trail(entity) {
            Ok(trail) => {
                out_width.write(trail.start_width());
                StatusCode::Ok
            }
            Err(status) => status,
        }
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
pub extern "C" fn acacia_trail_renderer_get_end_width(entity: FfiEntity, out_width: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_width.is_null() {
            return report("out_width", ArgError::Null { len: None });
        }
        match read_trail(entity) {
            Ok(trail) => {
                out_width.write(trail.end_width());
                StatusCode::Ok
            }
            Err(status) => status,
        }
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
pub extern "C" fn acacia_trail_renderer_get_start_color(
    entity: FfiEntity,
    out_r: Out<'_, f32>,
    out_g: Out<'_, f32>,
    out_b: Out<'_, f32>,
    out_a: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
        match read_trail(entity) {
            Ok(trail) => write_color_out(trail.start_color(), out_r, out_g, out_b, out_a),
            Err(status) => status,
        }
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
pub extern "C" fn acacia_trail_renderer_get_end_color(
    entity: FfiEntity,
    out_r: Out<'_, f32>,
    out_g: Out<'_, f32>,
    out_b: Out<'_, f32>,
    out_a: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
        match read_trail(entity) {
            Ok(trail) => write_color_out(trail.end_color(), out_r, out_g, out_b, out_a),
            Err(status) => status,
        }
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
pub extern "C" fn acacia_trail_renderer_get_corner_vertices(entity: FfiEntity, out_count: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        match read_trail(entity) {
            Ok(trail) => {
                let Ok(count) = i32::try_from(trail.corner_vertices()) else {
                    set_last_error("corner vertices exceeds i32");
                    return StatusCode::InternalError;
                };
                out_count.write(count);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_corner_vertices(entity: FfiEntity, count: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_corner_vertices(current, count),
            engine::apply_trail_set_corner_vertices,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_end_cap_vertices(entity: FfiEntity, out_count: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        match read_trail(entity) {
            Ok(trail) => {
                let Ok(count) = i32::try_from(trail.end_cap_vertices()) else {
                    set_last_error("end cap vertices exceeds i32");
                    return StatusCode::InternalError;
                };
                out_count.write(count);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_end_cap_vertices(entity: FfiEntity, count: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_end_cap_vertices(current, count),
            engine::apply_trail_set_end_cap_vertices,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_alignment(entity: FfiEntity, out_value: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        match read_trail(entity) {
            Ok(trail) => {
                out_value.write(trail.alignment() as i32);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_alignment(entity: FfiEntity, alignment: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_alignment(current, alignment),
            engine::apply_trail_set_alignment,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_texture_mode(entity: FfiEntity, out_value: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        match read_trail(entity) {
            Ok(trail) => {
                out_value.write(trail.texture_mode() as i32);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_set_texture_mode(entity: FfiEntity, mode: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |current| engine::check_trail_set_texture_mode(current, mode),
            engine::apply_trail_set_texture_mode,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_get_autodestruct(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        match read_trail(entity) {
            Ok(trail) => {
                out_value.write(u8::from(trail.autodestruct()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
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
pub extern "C" fn acacia_trail_renderer_get_emitting(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        match read_trail(entity) {
            Ok(trail) => {
                out_value.write(u8::from(trail.emitting()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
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

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_trail_renderer_clear(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<TrailRenderer, _, core::convert::Infallible>(
            Entity::from(entity),
            TRAIL_RENDERER_OVERLAY_KEY,
            MISSING_TRAIL_RENDERER,
            |_| Ok(()),
            engine::apply_trail_clear,
        )
    })
}
