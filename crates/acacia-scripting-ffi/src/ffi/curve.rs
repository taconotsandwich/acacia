use acacia_core::{Color, Quaternion, Vector2, Vector3, Vector4};
use acacia_curve::engine::{CurveKeySource, sample_keys, sample_keys_derivative, wrap_time};
use acacia_curve::{
    Curve, CurveError, CurveExtrapolation, CurveInterpolation, CurveKey, CurveValue, Ease, EaseWire, FloatCurve,
    MAX_CURVE_KEYS, find_segment_by, step_index_by,
};
use acacia_ffi_abi::{ArgError, Out, guard, query_out_slice, slice, write_iter};
use acacia_scripting_core::assets::loaded_asset;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};
use acacia_value::ValueShape;

const FLAG_HAS_IN_TANGENT: u32 = 1 << 0;
const FLAG_HAS_OUT_TANGENT: u32 = 1 << 1;
const FLAG_HAS_EASE: u32 = 1 << 2;
const FLAG_HAS_IN_WEIGHT: u32 = 1 << 3;
const FLAG_HAS_OUT_WEIGHT: u32 = 1 << 4;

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
    pub in_weight: f32,
    pub out_weight: f32,
    pub ease: FfiEase,
    pub flags: u32,
}

fn curve_err(error: CurveError) -> StatusCode {
    set_last_error(&error.to_string());
    StatusCode::InvalidArgument
}

pub fn decode_ease(wire: FfiEase) -> Result<Ease, StatusCode> {
    acacia_curve::engine::ease_from_wire(wire.into()).map_err(curve_err)
}

fn decode_interpolation(raw: u8) -> Result<CurveInterpolation, StatusCode> {
    acacia_curve::engine::curve_interpolation_from_u8(raw).ok_or_else(|| {
        set_last_error("invalid curve interpolation mode");
        StatusCode::InvalidArgument
    })
}

fn decode_extrapolation(raw: u8) -> Result<CurveExtrapolation, StatusCode> {
    acacia_curve::engine::curve_extrapolation_from_u8(raw).ok_or_else(|| {
        set_last_error("invalid curve extrapolation mode");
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
fn pack_vec2(v: Vector2) -> FfiCurveValue {
    FfiCurveValue {
        x: v.x,
        y: v.y,
        z: 0.0,
        w: 0.0,
    }
}
fn pack_vec3(v: Vector3) -> FfiCurveValue {
    FfiCurveValue {
        x: v.x,
        y: v.y,
        z: v.z,
        w: 0.0,
    }
}
fn pack_vec4(v: Vector4) -> FfiCurveValue {
    FfiCurveValue {
        x: v.x,
        y: v.y,
        z: v.z,
        w: v.w,
    }
}
fn pack_quat(v: Quaternion) -> FfiCurveValue {
    FfiCurveValue {
        x: v.x,
        y: v.y,
        z: v.z,
        w: v.w,
    }
}
fn pack_color(v: Color) -> FfiCurveValue {
    FfiCurveValue {
        x: v.r(),
        y: v.g(),
        z: v.b(),
        w: v.a(),
    }
}

fn unpack_float(v: FfiCurveValue) -> f32 {
    v.x
}
fn unpack_vec2(v: FfiCurveValue) -> Vector2 {
    Vector2::new(v.x, v.y)
}
fn unpack_vec3(v: FfiCurveValue) -> Vector3 {
    Vector3::new(v.x, v.y, v.z)
}
fn unpack_vec4(v: FfiCurveValue) -> Vector4 {
    Vector4::new(v.x, v.y, v.z, v.w)
}
fn unpack_quat(v: FfiCurveValue) -> Quaternion {
    Quaternion::new(v.x, v.y, v.z, v.w)
}
fn unpack_color(v: FfiCurveValue) -> Color {
    acacia_core::engine::color(v.x, v.y, v.z, v.w)
}

/// The ease a raw key carries, if its flags say it has one.
fn key_ease(key: &FfiCurveKey) -> Result<Option<Ease>, StatusCode> {
    if key.flags & FLAG_HAS_EASE != 0 {
        decode_ease(key.ease).map(Some)
    } else {
        Ok(None)
    }
}

fn to_curve_key<T>(key: &FfiCurveKey, unpack: fn(FfiCurveValue) -> T) -> Result<CurveKey<T>, StatusCode> {
    let ease = key_ease(key)?;
    Ok(CurveKey {
        time: key.time,
        value: unpack(key.value),
        in_tangent: (key.flags & FLAG_HAS_IN_TANGENT != 0).then(|| unpack(key.in_tangent)),
        out_tangent: (key.flags & FLAG_HAS_OUT_TANGENT != 0).then(|| unpack(key.out_tangent)),
        in_weight: (key.flags & FLAG_HAS_IN_WEIGHT != 0).then_some(key.in_weight),
        out_weight: (key.flags & FLAG_HAS_OUT_WEIGHT != 0).then_some(key.out_weight),
        ease,
    })
}

/// A scalar curve key as the C ABI carries it, the inverse of reading one.
pub(crate) fn scalar_key_to_ffi(key: &CurveKey<f32>) -> FfiCurveKey {
    let flag = |set: bool, flag: u32| if set { flag } else { 0 };
    FfiCurveKey {
        time: key.time,
        value: pack_float(key.value),
        in_tangent: pack_float(key.in_tangent.unwrap_or(0.0)),
        out_tangent: pack_float(key.out_tangent.unwrap_or(0.0)),
        in_weight: key.in_weight.unwrap_or(0.0),
        out_weight: key.out_weight.unwrap_or(0.0),
        ease: key
            .ease
            .map(|ease| acacia_curve::engine::ease_to_wire(ease).into())
            .unwrap_or_default(),
        flags: flag(key.in_tangent.is_some(), FLAG_HAS_IN_TANGENT)
            | flag(key.out_tangent.is_some(), FLAG_HAS_OUT_TANGENT)
            | flag(key.ease.is_some(), FLAG_HAS_EASE)
            | flag(key.in_weight.is_some(), FLAG_HAS_IN_WEIGHT)
            | flag(key.out_weight.is_some(), FLAG_HAS_OUT_WEIGHT),
    }
}

/// A scalar curve normalized over `[0, 1]` read from C ABI keys and the bytes
/// of its interpolation and extrapolations, as the sampling exports read them.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(crate) fn normalized_scalar_curve_from_ffi(
    keys: &[FfiCurveKey],
    interpolation: u8,
    pre_extrapolation: u8,
    post_extrapolation: u8,
) -> Result<Curve<f32>, StatusCode> {
    scalar_curve_from_ffi_keys(keys, [interpolation, pre_extrapolation, post_extrapolation], true)
}

/// A scalar curve over any span of time read from C ABI keys and the bytes of
/// its interpolation and extrapolations, as C# `Curve<float>` passes them.
pub fn scalar_curve_from_ffi(
    keys: &[FfiCurveKey],
    interpolation: u8,
    pre_extrapolation: u8,
    post_extrapolation: u8,
) -> Result<Curve<f32>, StatusCode> {
    scalar_curve_from_ffi_keys(keys, [interpolation, pre_extrapolation, post_extrapolation], false)
}

fn scalar_curve_from_ffi_keys(
    keys: &[FfiCurveKey],
    modes: [u8; 3],
    normalized: bool,
) -> Result<Curve<f32>, StatusCode> {
    let [interpolation, pre_extrapolation, post_extrapolation] = modes;
    let interpolation = decode_interpolation(interpolation)?;
    let pre_extrapolation = decode_extrapolation(pre_extrapolation)?;
    let post_extrapolation = decode_extrapolation(post_extrapolation)?;
    let keys = keys
        .iter()
        .map(|key| to_curve_key(key, unpack_float))
        .collect::<Result<Vec<_>, _>>()?;
    let curve = if normalized {
        Curve::try_normalized(&keys, interpolation)
    } else {
        Curve::try_new(&keys, interpolation)
    };
    let mut curve = curve.map_err(curve_err)?;
    curve.pre_extrapolation = pre_extrapolation;
    curve.post_extrapolation = post_extrapolation;
    Ok(curve)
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

/// Raw C ABI keys read as typed curve keys.
struct RawKeys<'a, T> {
    keys: &'a [FfiCurveKey],
    unpack: fn(FfiCurveValue) -> T,
}

impl<T> CurveKeySource<T> for RawKeys<'_, T> {
    type Error = StatusCode;

    fn len(&self) -> usize {
        self.keys.len()
    }

    fn time(&self, index: usize) -> f32 {
        self.keys[index].time
    }

    fn value(&self, index: usize) -> T {
        (self.unpack)(self.keys[index].value)
    }

    fn ease(&self, index: usize) -> Result<Option<Ease>, StatusCode> {
        key_ease(&self.keys[index])
    }

    fn key(&self, index: usize) -> Result<CurveKey<T>, StatusCode> {
        to_curve_key(&self.keys[index], self.unpack)
    }

    fn search_time(&self, time: f32) -> Result<usize, usize> {
        self.keys.binary_search_by(|key| key.time.total_cmp(&time))
    }

    fn count_at_or_before(&self, time: f32) -> usize {
        self.keys.partition_point(|key| key.time.total_cmp(&time).is_le())
    }
}

/// How a curve samples: its interpolation and its extrapolation before and after its keys.
#[derive(Clone, Copy)]
struct Sampling {
    interpolation: CurveInterpolation,
    pre: CurveExtrapolation,
    post: CurveExtrapolation,
}

/// What a curve read returns: the value, or how fast it changes.
#[derive(Clone, Copy)]
enum Read {
    Value,
    Derivative,
}

/// How a value shape crosses the C ABI: its keys' values in, its values and rates out.
struct Lanes<T: CurveValue> {
    unpack: fn(FfiCurveValue) -> T,
    pack: fn(T) -> FfiCurveValue,
    pack_rate: fn(T::Rate) -> FfiCurveValue,
}

impl<T: CurveValue> Lanes<T> {
    fn of(
        unpack: fn(FfiCurveValue) -> T,
        pack: fn(T) -> FfiCurveValue,
        pack_rate: fn(T::Rate) -> FfiCurveValue,
    ) -> Self {
        Self {
            unpack,
            pack,
            pack_rate,
        }
    }
}

fn read_typed<T: CurveValue>(
    keys: &[FfiCurveKey],
    lanes: Lanes<T>,
    sampling: Sampling,
    read: Read,
    time: f32,
) -> Result<FfiCurveValue, StatusCode> {
    let keys = RawKeys {
        keys,
        unpack: lanes.unpack,
    };
    let (interpolation, pre, post) = (sampling.interpolation, sampling.pre, sampling.post);
    match read {
        Read::Value => sample_keys(&keys, interpolation, pre, post, time).map(lanes.pack),
        Read::Derivative => sample_keys_derivative(&keys, interpolation, pre, post, time).map(lanes.pack_rate),
    }
}

/// Read typed keys from the C ABI at `time` and write the value or rate to `output`.
///
/// # Safety
/// `keys` addresses `count` readable `FfiCurveKey` entries when `count > 0`.
unsafe fn read_curve(
    keys: *const FfiCurveKey,
    count: u32,
    [interpolation, pre_extrapolation, post_extrapolation, shape]: [u8; 4],
    time: f32,
    read: Read,
    output: Out<'_, FfiCurveValue>,
) -> StatusCode {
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
    let pre = match decode_extrapolation(pre_extrapolation) {
        Ok(e) => e,
        Err(status) => return status,
    };
    let post = match decode_extrapolation(post_extrapolation) {
        Ok(e) => e,
        Err(status) => return status,
    };
    let sampling = Sampling {
        interpolation,
        pre,
        post,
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
        ValueShape::Float => read_typed(
            keys,
            Lanes::of(unpack_float, pack_float, pack_float),
            sampling,
            read,
            time,
        ),
        ValueShape::Vec2 => read_typed(keys, Lanes::of(unpack_vec2, pack_vec2, pack_vec2), sampling, read, time),
        ValueShape::Vec3 => read_typed(keys, Lanes::of(unpack_vec3, pack_vec3, pack_vec3), sampling, read, time),
        ValueShape::Vec4 => read_typed(keys, Lanes::of(unpack_vec4, pack_vec4, pack_vec4), sampling, read, time),
        ValueShape::Quat => read_typed(keys, Lanes::of(unpack_quat, pack_quat, pack_vec3), sampling, read, time),
        ValueShape::Color => read_typed(
            keys,
            Lanes::of(unpack_color, pack_color, pack_vec4),
            sampling,
            read,
            time,
        ),
        _ => Err(StatusCode::InvalidArgument),
    };
    match res {
        Ok(value) => {
            output.write(value);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// # Safety
/// `output` is a valid non-null pointer to writable `f32`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_curve_ease_evaluate(ease: FfiEase, time: f32, output: Out<'_, f32>) -> StatusCode {
    guard(|| {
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
    guard(|| match decode_ease(ease) {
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
    guard(|| {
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
    pre_extrapolation: u8,
    post_extrapolation: u8,
    shape: u8,
    time: f32,
    output: Out<'_, FfiCurveValue>,
) -> StatusCode {
    let modes = [interpolation, pre_extrapolation, post_extrapolation, shape];
    // SAFETY: the caller upholds this function's contract, which `read_curve` shares.
    guard(|| unsafe { read_curve(keys, count, modes, time, Read::Value, output) })
}

/// # Safety
/// `keys` addresses `count` readable `FfiCurveKey` entries when `count > 0`, and `output` is valid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_curve_sample_derivative(
    keys: *const FfiCurveKey,
    count: u32,
    interpolation: u8,
    pre_extrapolation: u8,
    post_extrapolation: u8,
    shape: u8,
    time: f32,
    output: Out<'_, FfiCurveValue>,
) -> StatusCode {
    let modes = [interpolation, pre_extrapolation, post_extrapolation, shape];
    // SAFETY: the caller upholds this function's contract, which `read_curve` shares.
    guard(|| unsafe { read_curve(keys, count, modes, time, Read::Derivative, output) })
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
    guard(|| {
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
    guard(|| {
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

/// # Safety
/// `out_time` is a valid non-null pointer to writable `f32`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_curve_wrap_time(
    first: f32,
    last: f32,
    pre_extrapolation: u8,
    post_extrapolation: u8,
    time: f32,
    out_time: Out<'_, f32>,
) -> StatusCode {
    guard(|| {
        if out_time.is_null() {
            return report("out_time", ArgError::Null { len: None });
        }
        if !time.is_finite() || !first.is_finite() || !last.is_finite() {
            return curve_err(CurveError::NonFiniteTime);
        }
        if first > last {
            return curve_err(CurveError::UnsortedTime);
        }
        let pre = match decode_extrapolation(pre_extrapolation) {
            Ok(e) => e,
            Err(status) => return status,
        };
        let post = match decode_extrapolation(post_extrapolation) {
            Ok(e) => e,
            Err(status) => return status,
        };
        out_time.write(wrap_time(first, last, pre, post, time));
        StatusCode::Ok
    })
}

/// Write the curve of the loaded `FloatCurveAsset` `handle` stands for: its
/// keys through `out_keys` as C ABI curve keys, their count to `out_count`
/// and its interpolation and extrapolations to the sampling outputs. A null
/// `out_keys` asks for the count; a `capacity` below it still writes the
/// count and the modes, and answers `InvalidArgument`.
///
/// # Safety
/// `out_keys` must be valid for `capacity` writable keys when non-null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_float_curve_asset_curve(
    handle: u64,
    out_keys: *mut FfiCurveKey,
    capacity: u32,
    out_count: Out<'_, u32>,
    out_interpolation: Out<'_, u8>,
    out_pre_extrapolation: Out<'_, u8>,
    out_post_extrapolation: Out<'_, u8>,
) -> StatusCode {
    guard(|| {
        for (null, name) in [
            (out_count.is_null(), "out_count"),
            (out_interpolation.is_null(), "out_interpolation"),
            (out_pre_extrapolation.is_null(), "out_pre_extrapolation"),
            (out_post_extrapolation.is_null(), "out_post_extrapolation"),
        ] {
            if null {
                return report(name, ArgError::Null { len: None });
            }
        }
        // SAFETY: the caller supplies `capacity` writable keys when non-null; null asks for the count.
        let out = match unsafe { query_out_slice::<FfiCurveKey>(out_keys, capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_keys", err),
        };
        let Some(asset) = loaded_asset::<FloatCurve>(handle) else {
            set_last_error("handle is not a loaded FloatCurveAsset");
            return StatusCode::InvalidArgument;
        };
        let curve = asset.curve();
        // A `FloatCurve` holds at most `MAX_CURVE_KEYS` keys, which fits a `u32`.
        out_count.write(curve.len() as u32);
        out_interpolation.write(curve.interpolation as u8);
        out_pre_extrapolation.write(curve.pre_extrapolation as u8);
        out_post_extrapolation.write(curve.post_extrapolation as u8);
        if out.len() < curve.len() {
            set_last_error("InsufficientCapacity: insufficient float curve key capacity");
            return StatusCode::InvalidArgument;
        }
        write_iter(out, curve.keyframes().map(|key| scalar_key_to_ffi(&key)));
        StatusCode::Ok
    })
}

#[cfg(test)]
#[path = "../tests/ffi/curve.rs"]
mod tests;
