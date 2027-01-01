use acacia_core::engine::glam_slice;
use acacia_ffi_abi::{ArgError, In, Out, query_out_slice, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report, types::FfiEntity};
use acacia_spline_ffi::FfiSplinePoint2D;

use crate::access::{mutate, read_terrain};
use crate::types::{FfiShapePointStyle, copy_outline, invalid, point_styles, spline};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_point_count(entity: FfiEntity) -> i32 {
    acacia_ffi_abi::guard(|| {
        read_terrain(entity, |terrain| terrain.spline().points().len())
            .ok()
            .and_then(|count| i32::try_from(count).ok())
            .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_point(
    entity: FfiEntity,
    index: i32,
    out_point: Out<'_, FfiSplinePoint2D>,
    out_style: Out<'_, FfiShapePointStyle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_point.is_null() {
            return report("out_point", ArgError::Null { len: None });
        }
        if out_style.is_null() {
            return report("out_style", ArgError::Null { len: None });
        }
        if index < 0 {
            return invalid("shape point index is out of range");
        }
        read_terrain(entity, |terrain| {
            let index = index as usize;
            let (Some(point), Some(style)) = (terrain.point(index), terrain.point_styles().get(index)) else {
                return invalid("shape point index is out of range");
            };
            out_point.write(FfiSplinePoint2D::encode(&point));
            out_style.write(FfiShapePointStyle::encode(style));
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_point(
    entity: FfiEntity,
    index: i32,
    point: In<'_, FfiSplinePoint2D>,
    style: In<'_, FfiShapePointStyle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let (index, point, style) = match point_edit(index, point, style) {
            Ok(edit) => edit,
            Err(status) => return status,
        };
        mutate(entity, move |terrain| terrain.set_point(index, point, style))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_insert_point(
    entity: FfiEntity,
    index: i32,
    point: In<'_, FfiSplinePoint2D>,
    style: In<'_, FfiShapePointStyle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let (index, point, style) = match point_edit(index, point, style) {
            Ok(edit) => edit,
            Err(status) => return status,
        };
        mutate(entity, move |terrain| terrain.insert_point(index, point, style))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_remove_point(entity: FfiEntity, index: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if index < 0 {
            return invalid("shape point index is out of range");
        }
        mutate(entity, move |terrain| terrain.remove_point(index as usize))
    })
}

/// Writes the terrain's spline points and their styles into the caller's buffers of
/// `capacity` slots, and their count and closed flag into `out_count` and `out_closed`.
/// A null buffer is skipped, so null buffers only ask for the count; a buffer too small
/// for the points is refused.
///
/// # Safety
/// Non-null `out_points` and `out_styles` must each be writable for `capacity` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_spline(
    entity: FfiEntity,
    out_points: *mut FfiSplinePoint2D,
    out_styles: *mut FfiShapePointStyle,
    capacity: u32,
    out_count: Out<'_, u32>,
    out_closed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        if out_closed.is_null() {
            return report("out_closed", ArgError::Null { len: None });
        }
        // SAFETY: C# passes each non-null buffer writable for `capacity` values; a
        // null buffer is never touched.
        let point_slots = match unsafe { query_out_slice(out_points, capacity) } {
            Ok(slots) => slots,
            Err(err) => return report("out_points", err),
        };
        // SAFETY: as above.
        let style_slots = match unsafe { query_out_slice(out_styles, capacity) } {
            Ok(slots) => slots,
            Err(err) => return report("out_styles", err),
        };
        read_terrain(entity, |terrain| {
            let points = terrain.spline().points();
            let styles = terrain.point_styles().values();
            let Ok(count) = u32::try_from(points.len()) else {
                return invalid("shape point count exceeds u32");
            };
            out_count.write(count);
            out_closed.write(u8::from(terrain.spline().closed()));
            let short = |slots: usize, buffer: bool| buffer && slots < points.len();
            if short(point_slots.len(), !out_points.is_null()) || short(style_slots.len(), !out_styles.is_null()) {
                set_last_error("InsufficientCapacity: insufficient shape point buffer capacity");
                return StatusCode::InvalidArgument;
            }
            for (slot, point) in point_slots.iter_mut().zip(points) {
                slot.write(FfiSplinePoint2D::encode(point));
            }
            for (slot, style) in style_slots.iter_mut().zip(styles) {
                slot.write(FfiShapePointStyle::encode(style));
            }
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

/// Replaces the terrain's spline with the `count` points, closed when `closed` is one,
/// and the style of each point.
///
/// # Safety
/// `points` and `styles` must each be readable for `count` values, or null when empty.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_set_spline(
    entity: FfiEntity,
    points: *const FfiSplinePoint2D,
    styles: *const FfiShapePointStyle,
    count: u32,
    closed: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `points` readable for `count` points; an empty list may
        // be null.
        let spline = match unsafe { spline(points, count, closed) } {
            Ok(spline) => spline,
            Err(status) => return status,
        };
        // SAFETY: C# passes `styles` readable for `count` styles; an empty list may
        // be null.
        let styles = match unsafe { point_styles(styles, count) } {
            Ok(styles) => styles,
            Err(status) => return status,
        };
        mutate(entity, move |terrain| {
            terrain.set_spline(spline.clone(), styles.clone())
        })
    })
}

/// Returns the required vector count; output vectors are packed (x, y) pairs.
/// # Safety
/// Non-null `out_xy` must be writable for twice `capacity` floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_outline(entity: FfiEntity, out_xy: *mut f32, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        read_terrain(entity, |terrain| {
            // SAFETY: C# passes `out_xy` writable for `capacity` (x, y) pairs, or null
            // to ask for the count.
            let out_xy = match unsafe { query_out_slice(out_xy.cast::<[f32; 2]>(), capacity) } {
                Ok(out_xy) => out_xy,
                Err(err) => {
                    report("out_xy", err);
                    return -1;
                }
            };
            let mut outline = Vec::new();
            terrain.get_outline(&mut outline);
            copy_outline(glam_slice(&outline), out_xy)
        })
        .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_local_bounds(entity: FfiEntity, out_bounds: Out<'_, [f32; 4]>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_bounds.is_null() {
            return report("out_bounds", ArgError::Null { len: None });
        }
        read_terrain(entity, |terrain| {
            let bounds = terrain.local_bounds();
            out_bounds.write([bounds.x(), bounds.y(), bounds.width(), bounds.height()]);
            StatusCode::Ok
        })
        .unwrap_or_else(|status| status)
    })
}

/// The index, point and style one point edit names, decoded and validated.
fn point_edit(
    index: i32,
    point: In<'_, FfiSplinePoint2D>,
    style: In<'_, FfiShapePointStyle>,
) -> Result<(usize, acacia_spline::SplinePoint2D, acacia_terrain2d::ShapePointStyle), StatusCode> {
    let point = required(point).map_err(|err| report("point", err))?;
    let style = required(style).map_err(|err| report("style", err))?;
    let index = usize::try_from(index).map_err(|_| invalid("shape point index is out of range"))?;
    Ok((index, point.decode()?, style.decode()?))
}
