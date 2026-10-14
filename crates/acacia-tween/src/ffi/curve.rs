use super::error::{boundary, status};
use crate::wire::ease::{WireEase, mode};
use crate::{TweenCurve, TweenCurveKey};
use acacia_scripting_core::StatusCode;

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
    output: *mut *mut u8,
) -> StatusCode {
    boundary(|| {
        if keys.is_null()
            || !keys.is_aligned()
            || !(2..=65_536).contains(&count)
            || output.is_null()
            || !output.is_aligned()
        {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller provides writable aligned pointer storage.
        unsafe {
            output.write(core::ptr::null_mut());
        }
        let mode = match mode(interpolation) {
            Ok(mode) => mode,
            Err(error) => return status(error),
        };
        // SAFETY: caller supplies count readable keys; bounded count fits isize.
        let keys = unsafe { core::slice::from_raw_parts(keys, count as usize) };
        let curve = match TweenCurve::create(keys, mode) {
            Ok(curve) => curve,
            Err(error) => return status(error),
        };
        // SAFETY: output is writable; Box transfers its unique ownership to caller.
        unsafe {
            output.write(Box::into_raw(Box::new(curve)).cast());
        }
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
    output: *mut f32,
) -> StatusCode {
    boundary(|| {
        let curve = curve.cast::<TweenCurve>();
        if curve.is_null() || !curve.is_aligned() || output.is_null() || !output.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller keeps curve ownership alive throughout this shared read.
        let value = match unsafe { &*curve }.evaluate(time) {
            Ok(value) => value,
            Err(error) => return status(error),
        };
        // SAFETY: caller provides writable aligned output.
        unsafe {
            output.write(value);
        }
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
    output: *mut f32,
) -> StatusCode {
    boundary(|| {
        if bytes.is_null()
            || length == 0
            || length > 16 * 1024 * 1024
            || output.is_null()
            || !output.is_aligned()
        {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: caller provides length readable bytes, bounded to fit isize.
        let bytes = unsafe { core::slice::from_raw_parts(bytes, length as usize) };
        let Ok(wire) = serde_json::from_slice::<WireEase>(bytes) else {
            return StatusCode::InvalidArgument;
        };
        let value = match wire.decode().and_then(|ease| ease.evaluate(time)) {
            Ok(value) => value,
            Err(error) => return status(error),
        };
        // SAFETY: caller provides writable aligned output.
        unsafe {
            output.write(value);
        }
        StatusCode::Ok
    })
}
