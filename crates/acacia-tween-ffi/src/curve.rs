use super::error::{boundary, status};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::abi::slice;
use acacia_scripting_core::{abi::ArgError, report};
use acacia_tween::wire::ease::{WireEase, mode};
use acacia_tween::{TweenCurve, TweenCurveKey};

/// Create immutable curve storage independent of an engine world.
///
/// # Safety
/// `keys` addresses `count` readable, aligned keys; `output` is writable pointer
/// storage. The returned ownership must be released exactly once.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_curve_create(
    keys: *const TweenCurveKey,
    count: u32,
    interpolation: u8,
    mut output: Out<'_, *mut u8>,
) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        if !(2..=65_536).contains(&count) {
            return StatusCode::InvalidArgument;
        }
        output.reborrow().write(core::ptr::null_mut());

        let mode = match mode(interpolation) {
            Ok(mode) => mode,
            Err(error) => return status(error),
        };
        // SAFETY: caller supplies count readable keys; bounded count fits isize.
        let keys = match unsafe { slice(keys, count) } {
            Ok(keys) => keys,
            Err(err) => return report("keys", err),
        };
        let curve = match TweenCurve::create(keys, mode) {
            Ok(curve) => curve,
            Err(error) => return status(error),
        };
        output.write(Box::into_raw(Box::new(curve)).cast());
        StatusCode::Ok
    })
}

/// # Safety
/// `curve` is null or an unreleased pointer from curve_create; no concurrent call
/// may use the same ownership while this function releases it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_curve_release(curve: *mut u8) -> StatusCode {
    boundary(|| {
        if curve.is_null() {
            return StatusCode::Ok;
        }
        let curve = curve.cast::<TweenCurve>();
        if !curve.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller returns the exact live Box ownership once.
        drop(unsafe { Box::from_raw(curve) });
        StatusCode::Ok
    })
}

/// # Safety
/// `curve` is a live owned curve for the duration of this call; `output` is a
/// writable aligned float. Concurrent reads are permitted.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_curve_evaluate(
    curve: *const u8,
    time: f32,
    output: Out<'_, f32>,
) -> StatusCode {
    boundary(|| {
        let curve = curve.cast::<TweenCurve>();
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        if curve.is_null() || !curve.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller keeps curve ownership alive throughout this shared read.
        let value = match unsafe { &*curve }.evaluate(time) {
            Ok(value) => value,
            Err(error) => return status(error),
        };
        output.write(value);
        StatusCode::Ok
    })
}

/// # Safety
/// `bytes` addresses length readable bytes; `output` is a writable aligned float.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_ease_evaluate(
    bytes: *const u8,
    length: u32,
    time: f32,
    output: Out<'_, f32>,
) -> StatusCode {
    boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        if length == 0 || length > 16 * 1024 * 1024 {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller provides length readable bytes, bounded to fit isize.
        let bytes = match unsafe { slice(bytes, length) } {
            Ok(bytes) => bytes,
            Err(err) => return report("bytes", err),
        };
        let Ok(wire) = serde_json::from_slice::<WireEase>(bytes) else {
            return StatusCode::InvalidArgument;
        };
        let value = match wire.decode().and_then(|ease| ease.evaluate(time)) {
            Ok(value) => value,
            Err(error) => return status(error),
        };
        output.write(value);
        StatusCode::Ok
    })
}
