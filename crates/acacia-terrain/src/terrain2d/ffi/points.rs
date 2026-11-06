use acacia_scripting_core::{StatusCode, types::FfiEntity};

use super::access::{mutate, read};
use super::types::{FfiShapePoint, copy_outline, invalid, read_points};

#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_point_count(entity: FfiEntity) -> i32 {
    read(entity)
        .ok()
        .and_then(|terrain| i32::try_from(terrain.points().len()).ok())
        .unwrap_or(-1)
}

/// # Safety
/// `out_point` must be writable for one FfiShapePoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_point(
    entity: FfiEntity,
    index: i32,
    out_point: *mut FfiShapePoint,
) -> StatusCode {
    if out_point.is_null() || index < 0 {
        return invalid("invalid shape point output or index");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    let Some(point) = terrain.point(index as usize) else {
        return invalid("shape point index is out of range");
    };
    unsafe {
        out_point.write(point.into());
    }
    StatusCode::Ok
}

/// # Safety
/// `point` must be readable for one FfiShapePoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_set_point(
    entity: FfiEntity,
    index: i32,
    point: *const FfiShapePoint,
) -> StatusCode {
    if point.is_null() || index < 0 {
        return invalid("invalid shape point or index");
    }
    let point = match unsafe { *point }.try_into() {
        Ok(point) => point,
        Err(status) => return status,
    };
    mutate(entity, move |terrain| {
        terrain.set_point(index as usize, point)
    })
}

/// # Safety
/// `point` must be readable for one FfiShapePoint.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_insert_point(
    entity: FfiEntity,
    index: i32,
    point: *const FfiShapePoint,
) -> StatusCode {
    if point.is_null() || index < 0 {
        return invalid("invalid shape point or index");
    }
    let point = match unsafe { *point }.try_into() {
        Ok(point) => point,
        Err(status) => return status,
    };
    mutate(entity, move |terrain| {
        terrain.insert_point(index as usize, point)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_remove_point(entity: FfiEntity, index: i32) -> StatusCode {
    if index < 0 {
        return invalid("shape point index is out of range");
    }
    mutate(entity, move |terrain| terrain.remove_point(index as usize))
}

/// Returns the required point count, copying only if the buffer is large enough.
/// # Safety
/// Non-null `out_points` must be writable for `capacity` FfiShapePoints.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_points(
    entity: FfiEntity,
    out_points: *mut FfiShapePoint,
    capacity: i32,
) -> i32 {
    if capacity < 0 {
        return -1;
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(_) => return -1,
    };
    let Ok(count) = i32::try_from(terrain.points().len()) else {
        return -1;
    };
    if !out_points.is_null() && capacity >= count {
        for (index, point) in terrain.points().iter().enumerate() {
            unsafe {
                out_points.add(index).write((*point).into());
            }
        }
    }
    count
}

/// # Safety
/// `points` must be readable for `count` FfiShapePoints, or null when empty.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_set_points(
    entity: FfiEntity,
    points: *const FfiShapePoint,
    count: i32,
) -> StatusCode {
    let points = match unsafe { read_points(points, count) } {
        Ok(points) => points,
        Err(status) => return status,
    };
    mutate(entity, move |terrain| terrain.set_points(&points))
}

/// Returns the required vector count; output vectors are packed (x, y) pairs.
/// # Safety
/// Non-null `out_xy` must be writable for twice `capacity` floats.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_outline(
    entity: FfiEntity,
    out_xy: *mut f32,
    capacity: i32,
) -> i32 {
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(_) => return -1,
    };
    let mut outline = Vec::new();
    terrain.outline(&mut outline);
    unsafe { copy_outline(&outline, out_xy, capacity) }
}

/// # Safety
/// `out_bounds` must be writable for four floats: x, y, width, height.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_local_bounds(
    entity: FfiEntity,
    out_bounds: *mut f32,
) -> StatusCode {
    if out_bounds.is_null() {
        return invalid("shape bounds need writable storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    let bounds = terrain.local_bounds();
    for (index, value) in [bounds.min.x, bounds.min.y, bounds.width(), bounds.height()]
        .into_iter()
        .enumerate()
    {
        unsafe {
            out_bounds.add(index).write(value);
        }
    }
    StatusCode::Ok
}
