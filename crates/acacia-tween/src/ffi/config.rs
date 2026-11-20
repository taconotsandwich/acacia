use crate::pool::TweenValue;
use crate::property::TweenProperty;
use acacia_scripting_core::StatusCode;
use glam::{Quat, Vec3, Vec4};

use super::{ease_from_u8, loop_mode_from_u8, with_tween_mut};

/// Set the easing function for a live tween.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_set_ease(index: u32, generation: u32, ease: u8) -> StatusCode {
    let Some(kind) = ease_from_u8(ease) else {
        return StatusCode::InvalidArgument;
    };
    with_tween_mut(index, generation, |tween| {
        tween.ease_kind = kind;
        tween.ease_fn = kind.func();
        StatusCode::Ok
    })
}

/// Set the initial delay (seconds) before interpolation begins.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_set_delay(index: u32, generation: u32, delay: f32) -> StatusCode {
    with_tween_mut(index, generation, |tween| {
        tween.delay = delay;
        StatusCode::Ok
    })
}

/// Configure loop behaviour. `count == 0` with `Loop` or `PingPong` means
/// infinite.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_set_loops(
    index: u32,
    generation: u32,
    count: u32,
    mode: u8,
) -> StatusCode {
    let Some(loop_mode) = loop_mode_from_u8(mode, count) else {
        return StatusCode::InvalidArgument;
    };
    with_tween_mut(index, generation, |tween| {
        tween.loop_mode = loop_mode;
        StatusCode::Ok
    })
}

/// Override the tween's `value_from`. The four floats are reinterpreted to
/// match the tween's property: Position/Scale take (x,y,z) as a Vec3,
/// Rotation takes (x,y,z,w) as a Quat, UniformScale/Float read `x` as an
/// `f32`, and Color takes (x,y,z,w) as a Vec4.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tween_set_from(
    index: u32,
    generation: u32,
    x: f32,
    y: f32,
    z: f32,
    w: f32,
) -> StatusCode {
    with_tween_mut(index, generation, |tween| {
        tween.value_from = match tween.property {
            TweenProperty::Position | TweenProperty::Scale => TweenValue::Vec3(Vec3::new(x, y, z)),
            TweenProperty::Rotation => TweenValue::Quat(Quat::from_xyzw(x, y, z, w)),
            TweenProperty::UniformScale | TweenProperty::Float { .. } => TweenValue::F32(x),
            TweenProperty::Color { .. } => TweenValue::Vec4(Vec4::new(x, y, z, w)),
        };
        StatusCode::Ok
    })
}
