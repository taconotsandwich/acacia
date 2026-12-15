use acacia_scripting_core::abi::{ArgError, In, Out, copy_exact, query_out_slice, required, slice};
use acacia_scripting_core::{StatusCode, report, types::FfiEntity};

use crate::access::{mutate, read};
use crate::types::{FfiShapePoint, copy_outline, invalid, shape_points};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_point_count(entity: FfiEntity) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        read(entity)
            .ok()
            .and_then(|terrain| i32::try_from(terrain.points().len()).ok())
            .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_point(
    entity: FfiEntity,
    index: i32,
    out_point: Out<'_, FfiShapePoint>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_point.is_null() {
            return report("out_point", ArgError::Null { len: None });
        }
        if index < 0 {
            return invalid("invalid shape point output or index");
        }
        let terrain = match read(entity) {
            Ok(terrain) => terrain,
            Err(status) => return status,
        };
        let Some(point) = terrain.point(index as usize) else {
            return invalid("shape point index is out of range");
        };
        out_point.write(point.into());
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_point(
    entity: FfiEntity,
    index: i32,
    point: In<'_, FfiShapePoint>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let point = match required(point) {
            Ok(point) => *point,
            Err(err) => return report("point", err),
        };
        if index < 0 {
            return invalid("invalid shape point or index");
        }
        let point = match point.try_into() {
            Ok(point) => point,
            Err(status) => return status,
        };
        mutate(entity, move |terrain| terrain.set_point(index as usize, point))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_insert_point(
    entity: FfiEntity,
    index: i32,
    point: In<'_, FfiShapePoint>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let point = match required(point) {
            Ok(point) => *point,
            Err(err) => return report("point", err),
        };
        if index < 0 {
            return invalid("invalid shape point or index");
        }
        let point = match point.try_into() {
            Ok(point) => point,
            Err(status) => return status,
        };
        mutate(entity, move |terrain| terrain.insert_point(index as usize, point))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_remove_point(entity: FfiEntity, index: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if index < 0 {
            return invalid("shape point index is out of range");
        }
        mutate(entity, move |terrain| terrain.remove_point(index as usize))
    })
}

/// Returns the required point count, copying only if the buffer is large enough.
/// # Safety
/// Non-null `out_points` must be writable for `capacity` FfiShapePoints.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_points(
    entity: FfiEntity,
    out_points: *mut FfiShapePoint,
    capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_points` writable for `capacity` points, or null to
        // ask for the count.
        let out_points = match unsafe { query_out_slice(out_points, capacity) } {
            Ok(out_points) => out_points,
            Err(err) => {
                report("out_points", err);
                return -1;
            }
        };
        let terrain = match read(entity) {
            Ok(terrain) => terrain,
            Err(_) => return -1,
        };
        let Ok(count) = i32::try_from(terrain.points().len()) else {
            return -1;
        };
        let points: Vec<FfiShapePoint> = terrain.points().iter().map(|&point| point.into()).collect();
        let _ = copy_exact(out_points, &points);
        count
    })
}

/// # Safety
/// `points` must be readable for `count` FfiShapePoints, or null when empty.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_set_points(
    entity: FfiEntity,
    points: *const FfiShapePoint,
    count: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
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
        mutate(entity, move |terrain| terrain.set_points(&points))
    })
}

/// Returns the required vector count; output vectors are packed (x, y) pairs.
/// # Safety
/// Non-null `out_xy` must be writable for twice `capacity` floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_outline(entity: FfiEntity, out_xy: *mut f32, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let terrain = match read(entity) {
            Ok(terrain) => terrain,
            Err(_) => return -1,
        };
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
        terrain.outline(&mut outline);
        copy_outline(&outline, out_xy)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_local_bounds(entity: FfiEntity, out_bounds: Out<'_, [f32; 4]>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_bounds.is_null() {
            return report("out_bounds", ArgError::Null { len: None });
        }
        let terrain = match read(entity) {
            Ok(terrain) => terrain,
            Err(status) => return status,
        };
        let bounds = terrain.local_bounds();
        out_bounds.write([bounds.min.x, bounds.min.y, bounds.width(), bounds.height()]);
        StatusCode::Ok
    })
}
