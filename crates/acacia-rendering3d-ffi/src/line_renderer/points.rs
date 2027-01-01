use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector3};
use acacia_ffi_abi::{self as abi, ArgError, Out};
use acacia_line::LineRenderer;
use acacia_line::engine;
use acacia_scripting_core::checked_write::{read_component_with, write_component};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::{LINE_RENDERER_OVERLAY_KEY, MISSING_LINE_RENDERER, require_finite_vec3};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_get_point_count(entity: FfiEntity, out_count: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |line: &LineRenderer| {
                let Ok(count) = i32::try_from(line.point_count()) else {
                    set_last_error("point count exceeds i32");
                    return StatusCode::InternalError;
                };
                out_count.write(count);
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// Copy every point position as consecutive `x, y, z` floats into `out_positions`
/// (capacity in points) and write the total point count to `out_count`.
/// When `out_positions` is null and `capacity == 0`, writes the required count
/// to `out_count` and returns `Ok`.
///
/// # Safety
///
/// When `capacity > 0`, `out_positions` must point to `capacity * 3` writable `f32`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_line_renderer_get_positions(
    entity: FfiEntity,
    out_positions: *mut f32,
    capacity: i32,
    out_count: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        read_component_with(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |line: &LineRenderer| {
                let positions = line.positions();
                let Ok(count) = i32::try_from(positions.len()) else {
                    set_last_error("point count exceeds i32");
                    return StatusCode::InternalError;
                };
                if out_positions.is_null() && capacity == 0 {
                    out_count.write(count);
                    return StatusCode::Ok;
                }
                // SAFETY: C# passes `out_positions` as `capacity` writable `x, y, z` triples.
                let dest = match unsafe { abi::slice_mut(out_positions.cast::<[f32; 3]>(), capacity) } {
                    Ok(dest) => dest,
                    Err(err) => return report("out_positions", err),
                };
                out_count.write(count);
                if dest.len() < positions.len() {
                    set_last_error("positions buffer is smaller than point count");
                    return StatusCode::InvalidArgument;
                }
                for (dst, src) in dest.iter_mut().zip(positions.iter()) {
                    *dst = src.to_array();
                }
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_point_count(entity: FfiEntity, count: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |current| engine::check_line_set_point_count(current, count),
            engine::apply_line_set_point_count,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_position(
    entity: FfiEntity,
    index: i32,
    x: f32,
    y: f32,
    z: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let position = match require_finite_vec3(Vector3::new(x, y, z), "position") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if index < 0 {
            set_last_error("index out of bounds");
            return StatusCode::InvalidArgument;
        }
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |current| engine::check_line_set_position(current, index, position.to_glam()),
            engine::apply_line_set_position,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_get_position(
    entity: FfiEntity,
    index: i32,
    out_x: Out<'_, f32>,
    out_y: Out<'_, f32>,
    out_z: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_x.is_null() {
            return report("out_x", ArgError::Null { len: None });
        }
        if out_y.is_null() {
            return report("out_y", ArgError::Null { len: None });
        }
        if out_z.is_null() {
            return report("out_z", ArgError::Null { len: None });
        }
        if index < 0 {
            set_last_error("index out of bounds");
            return StatusCode::InvalidArgument;
        }
        read_component_with(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |line: &LineRenderer| match line.get_position(index as usize) {
                Some(pos) => {
                    out_x.write(pos.x);
                    out_y.write(pos.y);
                    out_z.write(pos.z);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("index out of bounds");
                    StatusCode::InvalidArgument
                }
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// `ptr` holds `count` positions as consecutive `x, y, z` floats.
///
/// # Safety
///
/// When `count` is above zero, `ptr` must point to `count * 3` readable `f32`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_line_renderer_set_positions(
    entity: FfiEntity,
    ptr: *const f32,
    count: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `ptr` as `count` readable `x, y, z` triples; `[f32; 3]`
        // has the alignment of `f32`, and `slice` checks the byte size of
        // `count * 3` floats.
        let points = match unsafe { abi::slice(ptr.cast::<[f32; 3]>(), count) } {
            Ok(points) => points,
            Err(err) => return report("ptr", err),
        };
        let positions: Vec<glam::Vec3> = points.iter().copied().map(glam::Vec3::from).collect();
        for (index, position) in positions.iter().copied().enumerate() {
            if let Err(status) = require_finite_vec3(position.to_script(), &format!("positions[{index}]")) {
                return status;
            }
        }
        write_component(
            Entity::from(entity),
            LINE_RENDERER_OVERLAY_KEY,
            MISSING_LINE_RENDERER,
            |current| engine::check_line_set_positions(current, positions),
            engine::apply_line_set_positions,
        )
    })
}
