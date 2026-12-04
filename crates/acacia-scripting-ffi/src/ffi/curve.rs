use core::panic::AssertUnwindSafe;
use std::panic;

use acacia_core::Color;
use acacia_curve::{
    Curve, CurveError, CurveInterpolation, CurveKey, CurveValue, Ease, EaseWire, MAX_CURVE_KEYS, find_segment_by,
    sample_segment, step_index_by,
};
use acacia_scripting_core::abi::{ArgError, Out, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};
use acacia_value::ValueShape;
use glam::{Quat, Vec2, Vec3, Vec4};

const FLAG_HAS_IN_TANGENT: u32 = 1 << 0;
const FLAG_HAS_OUT_TANGENT: u32 = 1 << 1;
const FLAG_HAS_EASE: u32 = 1 << 2;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FfiEase {
    pub tag: u32,
    pub a: u32,
    pub b: u32,
    pub c: u32,
    pub d: u32,
}

impl From<FfiEase> for EaseWire {
    fn from(value: FfiEase) -> Self {
        Self {
            tag: value.tag,
            a: value.a,
            b: value.b,
            c: value.c,
            d: value.d,
        }
    }
}

impl From<EaseWire> for FfiEase {
    fn from(value: EaseWire) -> Self {
        Self {
            tag: value.tag,
            a: value.a,
            b: value.b,
            c: value.c,
            d: value.d,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FfiCurveValue {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FfiCurveKey {
    pub time: f32,
    pub value: FfiCurveValue,
    pub in_tangent: FfiCurveValue,
    pub out_tangent: FfiCurveValue,
    pub ease: FfiEase,
    pub flags: u32,
}

fn boundary(f: impl FnOnce() -> StatusCode) -> StatusCode {
    match panic::catch_unwind(AssertUnwindSafe(f)) {
        Ok(status) => status,
        Err(_) => {
            set_last_error("acacia_curve FFI call panicked");
            StatusCode::InternalError
        }
    }
}

fn curve_err(error: CurveError) -> StatusCode {
    set_last_error(&error.to_string());
    StatusCode::InvalidArgument
}

pub fn decode_ease(wire: FfiEase) -> Result<Ease, StatusCode> {
    Ease::from_wire(wire.into()).map_err(curve_err)
}

fn decode_interpolation(raw: u8) -> Result<CurveInterpolation, StatusCode> {
    CurveInterpolation::from_u8(raw).ok_or_else(|| {
        set_last_error("invalid curve interpolation mode");
        StatusCode::InvalidArgument
    })
}

fn decode_shape(raw: u8) -> Result<ValueShape, StatusCode> {
    let shape = match raw {
        2 => ValueShape::Float,
        3 => ValueShape::Vec2,
        4 => ValueShape::Vec3,
        5 => ValueShape::Vec4,
        6 => ValueShape::Quat,
        7 => ValueShape::Color,
        _ => {
            set_last_error("unsupported curve value shape");
            return Err(StatusCode::InvalidArgument);
        }
    };
    Ok(shape)
}

fn pack_float(v: f32) -> FfiCurveValue {
    FfiCurveValue {
        x: v,
        y: 0.0,
        z: 0.0,
        w: 0.0,
    }
}
fn pack_vec2(v: Vec2) -> FfiCurveValue {
    FfiCurveValue {
        x: v.x,
        y: v.y,
        z: 0.0,
        w: 0.0,
    }
}
fn pack_vec3(v: Vec3) -> FfiCurveValue {
    FfiCurveValue {
        x: v.x,
        y: v.y,
        z: v.z,
        w: 0.0,
    }
}
fn pack_vec4(v: Vec4) -> FfiCurveValue {
    FfiCurveValue {
        x: v.x,
        y: v.y,
        z: v.z,
        w: v.w,
    }
}
fn pack_quat(v: Quat) -> FfiCurveValue {
    FfiCurveValue {
        x: v.x,
        y: v.y,
        z: v.z,
        w: v.w,
    }
}
fn pack_color(v: Color) -> FfiCurveValue {
    FfiCurveValue {
        x: v.r,
        y: v.g,
        z: v.b,
        w: v.a,
    }
}

fn unpack_float(v: FfiCurveValue) -> f32 {
    v.x
}
fn unpack_vec2(v: FfiCurveValue) -> Vec2 {
    Vec2::new(v.x, v.y)
}
fn unpack_vec3(v: FfiCurveValue) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}
fn unpack_vec4(v: FfiCurveValue) -> Vec4 {
    Vec4::new(v.x, v.y, v.z, v.w)
}
fn unpack_quat(v: FfiCurveValue) -> Quat {
    Quat::from_xyzw(v.x, v.y, v.z, v.w)
}
fn unpack_color(v: FfiCurveValue) -> Color {
    Color::new(v.x, v.y, v.z, v.w)
}

fn to_curve_key<T>(key: &FfiCurveKey, unpack: fn(FfiCurveValue) -> T) -> Result<CurveKey<T>, StatusCode> {
    let ease = if key.flags & FLAG_HAS_EASE != 0 {
        Some(decode_ease(key.ease)?)
    } else {
        None
    };
    Ok(CurveKey {
        time: key.time,
        value: unpack(key.value),
        in_tangent: (key.flags & FLAG_HAS_IN_TANGENT != 0).then(|| unpack(key.in_tangent)),
        out_tangent: (key.flags & FLAG_HAS_OUT_TANGENT != 0).then(|| unpack(key.out_tangent)),
        ease,
    })
}

fn validate_typed<T: CurveValue>(
    raw: &[FfiCurveKey],
    unpack: fn(FfiCurveValue) -> T,
    interpolation: CurveInterpolation,
    normalized: bool,
) -> Result<(), StatusCode> {
    let mut keys = Vec::with_capacity(raw.len());
    for k in raw {
        keys.push(to_curve_key(k, unpack)?);
    }
    let result = if normalized {
        Curve::try_normalized(&keys, interpolation)
    } else {
        Curve::try_new(&keys, interpolation)
    };
    result.map(|_| ()).map_err(curve_err)
}

fn sample_typed<T: CurveValue>(
    raw: &[FfiCurveKey],
    unpack: fn(FfiCurveValue) -> T,
    pack: fn(T) -> FfiCurveValue,
    interpolation: CurveInterpolation,
    time: f32,
) -> Result<FfiCurveValue, StatusCode> {
    if raw.is_empty() {
        return Ok(pack(T::zero()));
    }
    if raw.len() == 1 {
        return Ok(pack(unpack(raw[0].value)));
    }
    if interpolation == CurveInterpolation::Step {
        let index = raw
            .partition_point(|k| k.time.total_cmp(&time).is_le())
            .saturating_sub(1);
        return Ok(pack(unpack(raw[index].value)));
    }

    let (idx, alpha) = find_segment_by(
        raw.len(),
        |i| raw[i].time,
        |t| raw.binary_search_by(|k| k.time.total_cmp(&t)),
        time,
    );
    let k0 = to_curve_key(&raw[idx], unpack)?;
    let k1 = to_curve_key(&raw[idx + 1], unpack)?;
    let p0 = (idx > 0).then(|| unpack(raw[idx - 1].value));
    let p3 = (idx + 2 < raw.len()).then(|| unpack(raw[idx + 2].value));
    Ok(pack(sample_segment(
        interpolation,
        p0.as_ref(),
        &k0,
        &k1,
        p3.as_ref(),
        alpha,
    )))
}

/// # Safety
/// `output` is a valid non-null pointer to writable `f32`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_curve_ease_evaluate(ease: FfiEase, time: f32, output: Out<'_, f32>) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        let ease = match decode_ease(ease) {
            Ok(ease) => ease,
            Err(status) => return status,
        };
        match ease.try_evaluate(time) {
            Ok(value) => {
                output.write(value);
                StatusCode::Ok
            }
            Err(err) => curve_err(err),
        }
    })
}

/// # Safety
/// Calling convention matches the C ABI declaration for `acacia_curve_ease_validate`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_curve_ease_validate(ease: FfiEase) -> StatusCode {
    boundary(|| match decode_ease(ease) {
        Ok(_) => StatusCode::Ok,
        Err(status) => status,
    })
}

/// # Safety
/// `keys` addresses `count` readable `FfiCurveKey` entries when `count > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_curve_validate_keys(
    keys: *const FfiCurveKey,
    count: u32,
    interpolation: u8,
    shape: u8,
    normalized: u8,
) -> StatusCode {
    boundary(|| {
        if count as usize > MAX_CURVE_KEYS {
            return curve_err(CurveError::TooManyKeys);
        }
        let interpolation = match decode_interpolation(interpolation) {
            Ok(i) => i,
            Err(status) => return status,
        };
        let shape = match decode_shape(shape) {
            Ok(s) => s,
            Err(status) => return status,
        };
        let keys = if count == 0 {
            &[][..]
        } else {
            // SAFETY: caller supplies `count` readable keys.
            match unsafe { slice(keys, count) } {
                Ok(s) => s,
                Err(err) => return report("keys", err),
            }
        };
        let normalized = normalized != 0;
        if !normalized && keys.is_empty() {
            return StatusCode::Ok;
        }
        let res = match shape {
            ValueShape::Float => validate_typed(keys, unpack_float, interpolation, normalized),
            ValueShape::Vec2 => validate_typed(keys, unpack_vec2, interpolation, normalized),
            ValueShape::Vec3 => validate_typed(keys, unpack_vec3, interpolation, normalized),
            ValueShape::Vec4 => validate_typed(keys, unpack_vec4, interpolation, normalized),
            ValueShape::Quat => validate_typed(keys, unpack_quat, interpolation, normalized),
            ValueShape::Color => validate_typed(keys, unpack_color, interpolation, normalized),
            _ => Err(StatusCode::InvalidArgument),
        };
        match res {
            Ok(()) => StatusCode::Ok,
            Err(status) => status,
        }
    })
}

/// # Safety
/// `keys` addresses `count` readable `FfiCurveKey` entries when `count > 0`, and `output` is valid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_curve_sample(
    keys: *const FfiCurveKey,
    count: u32,
    interpolation: u8,
    shape: u8,
    time: f32,
    output: Out<'_, FfiCurveValue>,
) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        if !time.is_finite() {
            return curve_err(CurveError::NonFiniteTime);
        }
        if count as usize > MAX_CURVE_KEYS {
            return curve_err(CurveError::TooManyKeys);
        }
        let interpolation = match decode_interpolation(interpolation) {
            Ok(i) => i,
            Err(status) => return status,
        };
        let shape = match decode_shape(shape) {
            Ok(s) => s,
            Err(status) => return status,
        };
        let keys = if count == 0 {
            &[][..]
        } else {
            // SAFETY: caller supplies `count` readable keys.
            match unsafe { slice(keys, count) } {
                Ok(s) => s,
                Err(err) => return report("keys", err),
            }
        };
        let res = match shape {
            ValueShape::Float => sample_typed(keys, unpack_float, pack_float, interpolation, time),
            ValueShape::Vec2 => sample_typed(keys, unpack_vec2, pack_vec2, interpolation, time),
            ValueShape::Vec3 => sample_typed(keys, unpack_vec3, pack_vec3, interpolation, time),
            ValueShape::Vec4 => sample_typed(keys, unpack_vec4, pack_vec4, interpolation, time),
            ValueShape::Quat => sample_typed(keys, unpack_quat, pack_quat, interpolation, time),
            ValueShape::Color => sample_typed(keys, unpack_color, pack_color, interpolation, time),
            _ => Err(StatusCode::InvalidArgument),
        };
        match res {
            Ok(value) => {
                output.write(value);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `times` addresses `count` readable `f32` values when `count > 0`, and `out_index` is valid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_curve_step_index(
    times: *const f32,
    count: u32,
    time: f32,
    out_index: Out<'_, u32>,
) -> StatusCode {
    boundary(|| {
        if out_index.is_null() {
            return report("out_index", ArgError::Null { len: None });
        }
        if !time.is_finite() {
            return curve_err(CurveError::NonFiniteTime);
        }
        if count as usize > MAX_CURVE_KEYS {
            return curve_err(CurveError::TooManyKeys);
        }
        if count == 0 {
            out_index.write(0);
            return StatusCode::Ok;
        }
        // SAFETY: caller supplies `count` readable timestamps.
        let times = match unsafe { slice(times, count) } {
            Ok(s) => s,
            Err(err) => return report("times", err),
        };
        out_index.write(step_index_by(times, time) as u32);
        StatusCode::Ok
    })
}

/// # Safety
/// `times` addresses `count` readable `f32` values when `count > 0`, and `out_lower`/`out_alpha` are valid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_curve_find_segment(
    times: *const f32,
    count: u32,
    time: f32,
    out_lower: Out<'_, u32>,
    out_alpha: Out<'_, f32>,
) -> StatusCode {
    boundary(|| {
        if out_lower.is_null() {
            return report("out_lower", ArgError::Null { len: None });
        }
        if out_alpha.is_null() {
            return report("out_alpha", ArgError::Null { len: None });
        }
        if !time.is_finite() {
            return curve_err(CurveError::NonFiniteTime);
        }
        if count as usize > MAX_CURVE_KEYS {
            return curve_err(CurveError::TooManyKeys);
        }
        if count <= 1 {
            out_lower.write(0);
            out_alpha.write(0.0);
            return StatusCode::Ok;
        }
        // SAFETY: caller supplies `count` readable timestamps.
        let times = match unsafe { slice(times, count) } {
            Ok(s) => s,
            Err(err) => return report("times", err),
        };
        let (lower, alpha) = find_segment_by(
            times.len(),
            |i| times[i],
            |t| times.binary_search_by(|v| v.total_cmp(&t)),
            time,
        );
        out_lower.write(lower as u32);
        out_alpha.write(alpha);
        StatusCode::Ok
    })
}

#[cfg(test)]
#[path = "../tests/ffi/curve.rs"]
mod tests;
