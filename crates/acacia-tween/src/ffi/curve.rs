use std::panic::{AssertUnwindSafe, catch_unwind};

use acacia_scripting_core::StatusCode;
use serde::Deserialize;

use crate::{TweenCurve, TweenCurveInterpolation, TweenCurveKey, TweenEase, TweenError};

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum WireEase {
    BuiltIn(u8),
    Definition(EaseDefinition),
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum EaseDefinition {
    BuiltIn {
        ease: u8,
    },
    InBack {
        overshoot: f32,
    },
    OutBack {
        overshoot: f32,
    },
    InOutBack {
        overshoot: f32,
    },
    InElastic {
        amplitude: f32,
        period: f32,
    },
    OutElastic {
        amplitude: f32,
        period: f32,
    },
    InOutElastic {
        amplitude: f32,
        period: f32,
    },
    Curve {
        interpolation: u8,
        keys: Vec<[f32; 4]>,
    },
}

impl WireEase {
    pub(super) fn decode(&self) -> Result<TweenEase, TweenError> {
        let built_in = |value| {
            super::ease_from_u8(value)
                .map(TweenEase::built_in)
                .ok_or(TweenError::InvalidValue)
        };
        match self {
            Self::BuiltIn(value) => built_in(*value),
            Self::Definition(definition) => match definition {
                EaseDefinition::BuiltIn { ease } => built_in(*ease),
                EaseDefinition::InBack { overshoot } => TweenEase::in_back(*overshoot),
                EaseDefinition::OutBack { overshoot } => TweenEase::out_back(*overshoot),
                EaseDefinition::InOutBack { overshoot } => TweenEase::in_out_back(*overshoot),
                EaseDefinition::InElastic { amplitude, period } => {
                    TweenEase::in_elastic(*amplitude, *period)
                }
                EaseDefinition::OutElastic { amplitude, period } => {
                    TweenEase::out_elastic(*amplitude, *period)
                }
                EaseDefinition::InOutElastic { amplitude, period } => {
                    TweenEase::in_out_elastic(*amplitude, *period)
                }
                EaseDefinition::Curve {
                    interpolation,
                    keys,
                } => {
                    let keys: Vec<_> = keys
                        .iter()
                        .map(|key| TweenCurveKey {
                            time: key[0],
                            value: key[1],
                            in_tangent: key[2],
                            out_tangent: key[3],
                        })
                        .collect();
                    Ok(TweenEase::curve(TweenCurve::create(
                        &keys,
                        mode(*interpolation)?,
                    )?))
                }
            },
        }
    }
}

fn mode(value: u8) -> Result<TweenCurveInterpolation, TweenError> {
    match value {
        0 => Ok(TweenCurveInterpolation::Linear),
        1 => Ok(TweenCurveInterpolation::CubicHermite),
        _ => Err(TweenError::InvalidValue),
    }
}

fn boundary(action: impl FnOnce() -> StatusCode) -> StatusCode {
    catch_unwind(AssertUnwindSafe(action)).unwrap_or(StatusCode::InternalError)
}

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
        let Ok(mode) = mode(interpolation) else {
            return StatusCode::InvalidArgument;
        };
        // SAFETY: caller supplies count readable keys; bounded count fits isize.
        let keys = unsafe { core::slice::from_raw_parts(keys, count as usize) };
        let Ok(curve) = TweenCurve::create(keys, mode) else {
            return StatusCode::InvalidArgument;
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
        let Ok(value) = unsafe { &*curve }.evaluate(time) else {
            return StatusCode::InvalidArgument;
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
        let Ok(value) = wire.decode().and_then(|ease| ease.evaluate(time)) else {
            return StatusCode::InvalidArgument;
        };
        // SAFETY: caller provides writable aligned output.
        unsafe {
            output.write(value);
        }
        StatusCode::Ok
    })
}
