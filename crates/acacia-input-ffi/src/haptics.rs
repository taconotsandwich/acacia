#[cfg(feature = "input-maps")]
use super::user_access::write_user;
use crate::ffi_types::FfiInputTriggerEffect;
#[cfg(feature = "input-maps")]
use acacia_ffi_abi::ArgError;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::report;
use acacia_scripting_ffi::ffi::curve::FfiCurveKey;
#[cfg(feature = "input-maps")]
use acacia_scripting_ffi::ffi::curve::scalar_curve_from_ffi;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_user_rumble(user_index: i32, low: f32, high: f32, duration: f64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index, low, high, duration), StatusCode::Unsupported, {
            let Ok(duration) = std::time::Duration::try_from_secs_f64(duration) else {
                set_last_error("rumble duration must be finite and nonnegative");
                return StatusCode::InvalidArgument;
            };
            write_user(user_index, |input, user| {
                match input.rumble(user, low, high, duration) {
                    Ok(()) => StatusCode::Ok,
                    Err(error) => {
                        set_last_error(&error.to_string());
                        StatusCode::InvalidArgument
                    }
                }
            })
            .unwrap_or_else(|status| status)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_user_stop_rumble(user_index: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index), StatusCode::Unsupported, {
            write_user(user_index, |input, user| match input.stop_rumble(user) {
                Ok(()) => StatusCode::Ok,
                Err(error) => {
                    set_last_error(&error.to_string());
                    StatusCode::InvalidHandle
                }
            })
            .unwrap_or_else(|status| status)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_rumble_get_enabled(out_enabled: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((out_enabled), StatusCode::Unsupported, {
            if out_enabled.is_null() {
                return report("out_enabled", ArgError::Null { len: None });
            }
            crate::read_input(|input| {
                out_enabled.write(u8::from(input.rumble_enabled()));
                StatusCode::Ok
            })
            .unwrap_or(StatusCode::InternalError)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_rumble_set_enabled(enabled: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((enabled), StatusCode::Unsupported, {
            let enabled = match enabled {
                0 => false,
                1 => true,
                _ => {
                    set_last_error("rumble enabled must be 0 or 1");
                    return StatusCode::InvalidArgument;
                }
            };
            crate::write_input(|input| {
                input.set_rumble_enabled(enabled);
                StatusCode::Ok
            })
            .unwrap_or(StatusCode::InternalError)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_rumble_get_strength(out_strength: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((out_strength), StatusCode::Unsupported, {
            if out_strength.is_null() {
                return report("out_strength", ArgError::Null { len: None });
            }
            crate::read_input(|input| {
                out_strength.write(input.rumble_strength());
                StatusCode::Ok
            })
            .unwrap_or(StatusCode::InternalError)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_rumble_set_strength(strength: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((strength), StatusCode::Unsupported, {
            crate::write_input(|input| rumble_status(input.set_rumble_strength(strength)))
                .unwrap_or(StatusCode::InternalError)
        })
    })
}

/// The `InputRumbleError` of a haptics call as the status C# throws on, with
/// its message as the last error.
#[cfg(feature = "input-maps")]
fn rumble_status(result: Result<(), acacia_input::InputRumbleError>) -> StatusCode {
    match result {
        Ok(()) => StatusCode::Ok,
        Err(error) => {
            set_last_error(&error.to_string());
            match error {
                acacia_input::InputRumbleError::User(_) => StatusCode::InvalidHandle,
                _ => StatusCode::InvalidArgument,
            }
        }
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_user_rumble_triggers(
    user_index: i32,
    left: f32,
    right: f32,
    duration: f64,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index, left, right, duration), StatusCode::Unsupported, {
            let Ok(duration) = std::time::Duration::try_from_secs_f64(duration) else {
                set_last_error("rumble duration must be finite and nonnegative");
                return StatusCode::InvalidArgument;
            };
            write_user(user_index, |input, user| {
                rumble_status(input.rumble_triggers(user, left, right, duration))
            })
            .unwrap_or_else(|status| status)
        })
    })
}

/// # Safety
/// `low_keys` and `high_keys` each point to their count of readable keys, or
/// are null with a count of zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_input_user_rumble_curves(
    user_index: i32,
    low_keys: *const FfiCurveKey,
    low_count: u32,
    low_interpolation: u8,
    low_pre_extrapolation: u8,
    low_post_extrapolation: u8,
    high_keys: *const FfiCurveKey,
    high_count: u32,
    high_interpolation: u8,
    high_pre_extrapolation: u8,
    high_post_extrapolation: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let low = (
            low_keys,
            low_count,
            [low_interpolation, low_pre_extrapolation, low_post_extrapolation],
        );
        let high = (
            high_keys,
            high_count,
            [high_interpolation, high_pre_extrapolation, high_post_extrapolation],
        );
        crate::with_input_maps!((user_index, low, high), StatusCode::Unsupported, {
            // A `Curve<float>` as C# passes it: its keys, their count, and the
            // bytes of its interpolation and its extrapolations.
            let curve = |name, (keys, count, [interpolation, pre, post]): (*const FfiCurveKey, u32, [u8; 3])| {
                // SAFETY: the caller supplies `count` readable keys behind `keys` when it is above zero.
                let keys =
                    unsafe { acacia_ffi_abi::slice::<FfiCurveKey>(keys, count) }.map_err(|err| report(name, err))?;
                scalar_curve_from_ffi(keys, interpolation, pre, post)
            };
            let low = match curve("low_keys", low) {
                Ok(curve) => curve,
                Err(status) => return status,
            };
            let high = match curve("high_keys", high) {
                Ok(curve) => curve,
                Err(status) => return status,
            };
            write_user(user_index, |input, user| {
                rumble_status(input.rumble_curves(user, &low, &high))
            })
            .unwrap_or_else(|status| status)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_user_set_trigger_effect(
    user_index: i32,
    trigger: u8,
    effect: FfiInputTriggerEffect,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index, trigger, effect), StatusCode::Unsupported, {
            let trigger = match trigger {
                0 => acacia_input::GamepadTrigger::Left,
                1 => acacia_input::GamepadTrigger::Right,
                _ => {
                    set_last_error("unknown gamepad trigger");
                    return StatusCode::InvalidArgument;
                }
            };
            let Some(effect) = trigger_effect(effect) else {
                set_last_error("unknown trigger effect kind");
                return StatusCode::InvalidArgument;
            };
            write_user(user_index, |input, user| {
                rumble_status(input.set_trigger_effect(user, trigger, effect))
            })
            .unwrap_or_else(|status| status)
        })
    })
}

/// The effect C# described, by its kind: 0 off, 1 resistance, 2 weapon,
/// 3 vibration.
#[cfg(feature = "input-maps")]
fn trigger_effect(effect: FfiInputTriggerEffect) -> Option<acacia_input::InputTriggerEffect> {
    use acacia_input::InputTriggerEffect::{Off, Resistance, Vibration, Weapon};
    let FfiInputTriggerEffect {
        kind,
        start,
        end,
        strength,
        amplitude,
        frequency,
    } = effect;
    Some(match kind {
        0 => Off,
        1 => Resistance { start, strength },
        2 => Weapon { start, end, strength },
        3 => Vibration {
            start,
            amplitude,
            frequency,
        },
        _ => return None,
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_user_set_light_bar_color(
    user_index: i32,
    red: f32,
    green: f32,
    blue: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index, red, green, blue), StatusCode::Unsupported, {
            let Some(color) = acacia_core::Color::try_new(red, green, blue, 1.0) else {
                return rumble_status(Err(acacia_input::InputRumbleError::InvalidColor));
            };
            write_user(user_index, |input, user| {
                rumble_status(input.set_light_bar_color(user, color))
            })
            .unwrap_or_else(|status| status)
        })
    })
}
