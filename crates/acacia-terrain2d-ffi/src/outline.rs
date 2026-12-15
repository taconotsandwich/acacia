use acacia_scripting_core::abi::{ArgError, In, Out, query_out_slice, required, slice};
use acacia_scripting_core::{StatusCode, report};
use acacia_terrain::terrain2d::outline;
use glam::Vec2;

use crate::types::{FfiShapePoint, copy_outline, invalid, shape_points};

/// Returns the required vector count, with output packed as (x, y) pairs.
/// # Safety
/// Inputs must be readable for `count` points; non-null output must hold
/// twice `capacity` floats. Empty buffers may be null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shape_outline_compute(
    points: *const FfiShapePoint,
    count: i32,
    open_ended: u8,
    detail: i32,
    out_xy: *mut f32,
    capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        if open_ended > 1 {
            invalid("open ended must be zero or one");
            return -1;
        }
        // SAFETY: C# passes `points` readable for `count` points; an empty list
        // may be null.
        let points = match unsafe { slice(points, count) } {
            Ok(points) => points,
            Err(err) => {
                report("points", err);
                return -1;
            }
        };
        let Ok(points) = shape_points(points) else {
            return -1;
        };
        let mut results = Vec::new();
        outline::compute(&points, open_ended != 0, detail.clamp(1, 64) as u32, &mut results);
        // SAFETY: C# passes `out_xy` writable for `capacity` (x, y) pairs, or null
        // to ask for the count.
        let out_xy = match unsafe { query_out_slice(out_xy.cast::<[f32; 2]>(), capacity) } {
            Ok(out_xy) => out_xy,
            Err(err) => {
                report("out_xy", err);
                return -1;
            }
        };
        copy_outline(&results, out_xy)
    })
}

/// # Safety
/// `points` must hold `count` points; an empty list may be null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shape_outline_evaluate(
    points: *const FfiShapePoint,
    count: i32,
    open_ended: u8,
    segment: i32,
    t: f32,
    out_xy: Out<'_, [f32; 2]>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if open_ended > 1 || segment < 0 || !t.is_finite() {
            return invalid("invalid shape evaluation arguments");
        }
        if out_xy.is_null() {
            return report("out_xy", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `points` readable for `count` points; an empty list
        // may be null.
        let points = match unsafe { slice(points, count) } {
            Ok(points) => points,
            Err(err) => return report("points", err),
        };
        let points = match shape_points(points) {
            Ok(points) => points,
            Err(status) => return status,
        };
        let Some(position) = outline::evaluate(&points, open_ended != 0, segment as usize, t) else {
            return invalid("shape segment index is out of range");
        };
        out_xy.write(position.to_array());
        StatusCode::Ok
    })
}

/// # Safety
/// `points` must hold `count` points; an empty list may be null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shape_outline_find_nearest(
    points: *const FfiShapePoint,
    count: i32,
    open_ended: u8,
    detail: i32,
    x: f32,
    y: f32,
    out_found: Out<'_, u8>,
    out_segment: Out<'_, i32>,
    out_t: Out<'_, f32>,
    out_distance: Out<'_, f32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if open_ended > 1 || !x.is_finite() || !y.is_finite() {
            return invalid("invalid nearest-shape arguments");
        }
        if out_found.is_null() {
            return report("out_found", ArgError::Null { len: None });
        }
        if out_segment.is_null() {
            return report("out_segment", ArgError::Null { len: None });
        }
        if out_t.is_null() {
            return report("out_t", ArgError::Null { len: None });
        }
        if out_distance.is_null() {
            return report("out_distance", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `points` readable for `count` points; an empty list
        // may be null.
        let points = match unsafe { slice(points, count) } {
            Ok(points) => points,
            Err(err) => return report("points", err),
        };
        let points = match shape_points(points) {
            Ok(points) => points,
            Err(status) => return status,
        };
        let nearest = outline::find_nearest(&points, open_ended != 0, detail.clamp(1, 64) as u32, Vec2::new(x, y));
        let (found, segment, t, distance) = nearest.map_or((0, -1, 0.0, 0.0), |nearest| {
            (1, nearest.segment as i32, nearest.t, nearest.distance)
        });
        out_found.write(found);
        out_segment.write(segment);
        out_t.write(t);
        out_distance.write(distance);
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_shape_outline_split(
    start: In<'_, FfiShapePoint>,
    end: In<'_, FfiShapePoint>,
    t: f32,
    out_start: Out<'_, FfiShapePoint>,
    out_inserted: Out<'_, FfiShapePoint>,
    out_end: Out<'_, FfiShapePoint>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if !t.is_finite() {
            return invalid("invalid shape split arguments");
        }
        let start = match required(start) {
            Ok(start) => *start,
            Err(err) => return report("start", err),
        };
        let end = match required(end) {
            Ok(end) => *end,
            Err(err) => return report("end", err),
        };
        if out_start.is_null() {
            return report("out_start", ArgError::Null { len: None });
        }
        if out_inserted.is_null() {
            return report("out_inserted", ArgError::Null { len: None });
        }
        if out_end.is_null() {
            return report("out_end", ArgError::Null { len: None });
        }
        let start = match start.try_into() {
            Ok(start) => start,
            Err(status) => return status,
        };
        let end = match end.try_into() {
            Ok(end) => end,
            Err(status) => return status,
        };
        let (start, inserted, end) = outline::split(start, end, t);
        out_start.write(start.into());
        out_inserted.write(inserted.into());
        out_end.write(end.into());
        StatusCode::Ok
    })
}

/// # Safety
/// `xy` must be readable for twice `count` floats, or null for an empty outline.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shape_outline_is_clockwise(xy: *const f32, count: i32) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `xy` readable for `count` (x, y) pairs; an empty
        // outline may be null.
        let pairs = match unsafe { slice(xy.cast::<[f32; 2]>(), count) } {
            Ok(pairs) => pairs,
            Err(err) => {
                report("xy", err);
                return 0;
            }
        };
        if pairs.as_flattened().iter().any(|value| !value.is_finite()) {
            invalid("shape outline coordinates must be finite");
            return 0;
        }
        let outline: Vec<_> = pairs.iter().copied().map(Vec2::from_array).collect();
        u8::from(outline::is_clockwise(&outline))
    })
}
