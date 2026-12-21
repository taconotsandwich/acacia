use super::helpers::control_id_for;
use acacia_ffi_abi::{ArgError, Out, utf8};
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiBool, FfiVec2, StatusCode, report};

// ---------------------------------------------------------------------------
// Raw mouse queries
// ---------------------------------------------------------------------------

/// # Safety
/// `button_ptr` points to `button_len` readable bytes, or `button_len` is 0.
///
/// A negative `button_len`, or a null `button_ptr` with a nonzero `button_len`,
/// is refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_mouse_is_down(button_ptr: *const u8, button_len: i32) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `button_ptr` as `button_len` readable UTF-8 bytes.
        let button = match unsafe { utf8(button_ptr, button_len) } {
            Ok(button) => button,
            Err(err) => {
                report("button_ptr", err);
                return FfiBool::FALSE;
            }
        };
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let path = format!("Mouse/{button}");
            match control_id_for(input, &path) {
                Some(id) => FfiBool::from(input.raw_state.mouse.is_down(id)),
                None => FfiBool::FALSE,
            }
        })
        .unwrap_or(FfiBool::FALSE)
    })
}

/// # Safety
/// `button_ptr` points to `button_len` readable bytes, or `button_len` is 0.
///
/// A negative `button_len`, or a null `button_ptr` with a nonzero `button_len`,
/// is refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_mouse_is_held(button_ptr: *const u8, button_len: i32) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `button_ptr` as `button_len` readable UTF-8 bytes.
        let button = match unsafe { utf8(button_ptr, button_len) } {
            Ok(button) => button,
            Err(err) => {
                report("button_ptr", err);
                return FfiBool::FALSE;
            }
        };
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let path = format!("Mouse/{button}");
            match control_id_for(input, &path) {
                Some(id) => FfiBool::from(input.raw_state.mouse.is_held(id)),
                None => FfiBool::FALSE,
            }
        })
        .unwrap_or(FfiBool::FALSE)
    })
}

/// # Safety
/// `button_ptr` points to `button_len` readable bytes, or `button_len` is 0.
///
/// A negative `button_len`, or a null `button_ptr` with a nonzero `button_len`,
/// is refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_mouse_is_up(button_ptr: *const u8, button_len: i32) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `button_ptr` as `button_len` readable UTF-8 bytes.
        let button = match unsafe { utf8(button_ptr, button_len) } {
            Ok(button) => button,
            Err(err) => {
                report("button_ptr", err);
                return FfiBool::FALSE;
            }
        };
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let path = format!("Mouse/{button}");
            match control_id_for(input, &path) {
                Some(id) => FfiBool::from(input.raw_state.mouse.is_up(id)),
                None => FfiBool::FALSE,
            }
        })
        .unwrap_or(FfiBool::FALSE)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_mouse_position(out: Out<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let p = with_world(|world| {
            acacia_input::engine::InputState::of(&world.resource::<acacia_input::Input>())
                .raw_state
                .mouse
                .position
        })
        .unwrap_or([0.0, 0.0]);
        out.write(FfiVec2 { x: p[0], y: p[1] });
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_mouse_delta(out: Out<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let d = with_world(|world| {
            acacia_input::engine::InputState::of(&world.resource::<acacia_input::Input>())
                .raw_state
                .mouse
                .delta
        })
        .unwrap_or([0.0, 0.0]);
        out.write(FfiVec2 { x: d[0], y: d[1] });
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_mouse_scroll_delta(out: Out<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let s = with_world(|world| {
            acacia_input::engine::InputState::of(&world.resource::<acacia_input::Input>())
                .raw_state
                .mouse
                .scroll_delta
        })
        .unwrap_or([0.0, 0.0]);
        out.write(FfiVec2 { x: s[0], y: s[1] });
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_mouse_locked() -> FfiBool {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            FfiBool::from(input.raw_state.mouse.locked)
        })
        .unwrap_or(FfiBool::FALSE)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_mouse_visible() -> FfiBool {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            FfiBool::from(input.raw_state.mouse.visible)
        })
        .unwrap_or(FfiBool::TRUE)
    })
}
