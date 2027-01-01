use acacia_core::engine::glam_slice;
use acacia_ffi_abi::{ArgError, Out, query_out_slice};
use acacia_scripting_core::{StatusCode, report};
use acacia_spline_ffi::FfiSplinePoint2D;
use acacia_terrain2d::Terrain2D;

use crate::types::{FfiShapePointStyle, copy_outline, invalid, point_styles, spline};

/// Returns the required vector count of the outline a terrain on the spline draws, with
/// output packed as (x, y) pairs.
/// # Safety
/// `points` must be readable for `count` points; non-null output must hold twice
/// `capacity` floats. Empty buffers may be null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_compute_outline(
    points: *const FfiSplinePoint2D,
    count: u32,
    closed: u8,
    detail: i32,
    out_xy: *mut f32,
    capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `points` readable for `count` points; an empty list
        // may be null.
        let Ok(spline) = (unsafe { spline(points, count, closed) }) else {
            return -1;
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
        let mut results = Vec::new();
        Terrain2D::compute_outline(&spline, detail.clamp(1, 64) as u32, &mut results);
        copy_outline(glam_slice(&results), out_xy)
    })
}

/// Where splitting the spline at `fraction` inserts its point, and the style a terrain
/// gives that point; `out_found` is zero when the spline has no segment.
/// # Safety
/// `points` and `styles` must each be readable for `count` values; empty lists may be
/// null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_split_style(
    points: *const FfiSplinePoint2D,
    styles: *const FfiShapePointStyle,
    count: u32,
    closed: u8,
    fraction: f32,
    out_found: Out<'_, u8>,
    out_index: Out<'_, i32>,
    out_style: Out<'_, FfiShapePointStyle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        for (name, null) in [
            ("out_found", out_found.is_null()),
            ("out_index", out_index.is_null()),
            ("out_style", out_style.is_null()),
        ] {
            if null {
                return report(name, ArgError::Null { len: None });
            }
        }
        if !fraction.is_finite() {
            return invalid("fraction must be finite");
        }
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
        match Terrain2D::split_style(&spline, &styles, fraction) {
            Some((index, style)) => {
                let Ok(index) = i32::try_from(index) else {
                    return invalid("shape point index exceeds i32");
                };
                out_found.write(1);
                out_index.write(index);
                out_style.write(FfiShapePointStyle::encode(&style));
            }
            None => {
                out_found.write(0);
                out_index.write(0);
                out_style.write(FfiShapePointStyle::default());
            }
        }
        StatusCode::Ok
    })
}
