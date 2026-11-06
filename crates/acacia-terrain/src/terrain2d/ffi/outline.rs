use acacia_scripting_core::StatusCode;
use glam::Vec2;

use super::super::outline;
use super::types::{FfiShapePoint, copy_outline, invalid, read_points};

/// Returns the required vector count, with output packed as (x, y) pairs.
/// # Safety
/// Inputs must be readable for `count` points; non-null output must hold
/// twice `capacity` floats. Empty buffers may be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shape_outline_compute(
    points: *const FfiShapePoint,
    count: i32,
    open_ended: u8,
    detail: i32,
    out_xy: *mut f32,
    capacity: i32,
) -> i32 {
    if open_ended > 1 {
        invalid("open ended must be zero or one");
        return -1;
    }
    let points = match unsafe { read_points(points, count) } {
        Ok(points) => points,
        Err(_) => return -1,
    };
    let mut results = Vec::new();
    outline::compute(
        &points,
        open_ended != 0,
        detail.clamp(1, 64) as u32,
        &mut results,
    );
    unsafe { copy_outline(&results, out_xy, capacity) }
}

/// # Safety
/// `points` must hold `count` points and `out_xy` must hold two floats.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shape_outline_evaluate(
    points: *const FfiShapePoint,
    count: i32,
    open_ended: u8,
    segment: i32,
    t: f32,
    out_xy: *mut f32,
) -> StatusCode {
    if open_ended > 1 || segment < 0 || !t.is_finite() || out_xy.is_null() {
        return invalid("invalid shape evaluation arguments");
    }
    let points = match unsafe { read_points(points, count) } {
        Ok(points) => points,
        Err(status) => return status,
    };
    let Some(position) = outline::evaluate(&points, open_ended != 0, segment as usize, t) else {
        return invalid("shape segment index is out of range");
    };
    unsafe {
        out_xy.write(position.x);
        out_xy.add(1).write(position.y);
    }
    StatusCode::Ok
}

/// # Safety
/// `points` must hold `count` points; each output must hold one value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shape_outline_find_nearest(
    points: *const FfiShapePoint,
    count: i32,
    open_ended: u8,
    detail: i32,
    x: f32,
    y: f32,
    out_found: *mut u8,
    out_segment: *mut i32,
    out_t: *mut f32,
    out_distance: *mut f32,
) -> StatusCode {
    if open_ended > 1
        || !x.is_finite()
        || !y.is_finite()
        || out_found.is_null()
        || out_segment.is_null()
        || out_t.is_null()
        || out_distance.is_null()
    {
        return invalid("invalid nearest-shape arguments");
    }
    let points = match unsafe { read_points(points, count) } {
        Ok(points) => points,
        Err(status) => return status,
    };
    let nearest = outline::find_nearest(
        &points,
        open_ended != 0,
        detail.clamp(1, 64) as u32,
        Vec2::new(x, y),
    );
    let (found, segment, t, distance) = nearest.map_or((0, -1, 0.0, 0.0), |nearest| {
        (1, nearest.segment as i32, nearest.t, nearest.distance)
    });
    unsafe {
        out_found.write(found);
        out_segment.write(segment);
        out_t.write(t);
        out_distance.write(distance);
    }
    StatusCode::Ok
}

/// # Safety
/// Inputs must each hold one point; outputs must each be writable for one point.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shape_outline_split(
    start: *const FfiShapePoint,
    end: *const FfiShapePoint,
    t: f32,
    out_start: *mut FfiShapePoint,
    out_inserted: *mut FfiShapePoint,
    out_end: *mut FfiShapePoint,
) -> StatusCode {
    if start.is_null()
        || end.is_null()
        || !t.is_finite()
        || out_start.is_null()
        || out_inserted.is_null()
        || out_end.is_null()
    {
        return invalid("invalid shape split arguments");
    }
    let start = match unsafe { *start }.try_into() {
        Ok(start) => start,
        Err(status) => return status,
    };
    let end = match unsafe { *end }.try_into() {
        Ok(end) => end,
        Err(status) => return status,
    };
    let (start, inserted, end) = outline::split(start, end, t);
    unsafe {
        out_start.write(start.into());
        out_inserted.write(inserted.into());
        out_end.write(end.into());
    }
    StatusCode::Ok
}

/// # Safety
/// `xy` must be readable for twice `count` floats, or null for an empty outline.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_shape_outline_is_clockwise(xy: *const f32, count: i32) -> u8 {
    if count < 0
        || (count > 0 && xy.is_null())
        || count as usize > isize::MAX as usize / (2 * std::mem::size_of::<f32>())
    {
        invalid("invalid shape outline storage");
        return 0;
    }
    if count == 0 {
        return 0;
    }
    let values = unsafe { std::slice::from_raw_parts(xy, count as usize * 2) };
    if values.iter().any(|value| !value.is_finite()) {
        invalid("shape outline coordinates must be finite");
        return 0;
    }
    let outline: Vec<_> = values
        .as_chunks::<2>()
        .0
        .iter()
        .map(|xy| Vec2::new(xy[0], xy[1]))
        .collect();
    u8::from(outline::is_clockwise(&outline))
}
