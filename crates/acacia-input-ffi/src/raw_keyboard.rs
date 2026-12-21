use super::helpers::control_id_for;
use acacia_ffi_abi::{copy_truncating, query_out_slice, utf8};
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiBool, report};

// ---------------------------------------------------------------------------
// Raw keyboard queries
// ---------------------------------------------------------------------------

/// # Safety
/// `key_ptr` points to `key_len` readable bytes, or `key_len` is 0.
///
/// A negative `key_len`, or a null `key_ptr` with a nonzero `key_len`, is
/// refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_keyboard_is_down(key_ptr: *const u8, key_len: i32) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `key_ptr` as `key_len` readable UTF-8 bytes.
        let key = match unsafe { utf8(key_ptr, key_len) } {
            Ok(key) => key,
            Err(err) => {
                report("key_ptr", err);
                return FfiBool::FALSE;
            }
        };
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let path = format!("Keyboard/{key}");
            match control_id_for(input, &path) {
                Some(id) => FfiBool::from(input.raw_state.keyboard.is_down(id)),
                None => FfiBool::FALSE,
            }
        })
        .unwrap_or(FfiBool::FALSE)
    })
}

/// # Safety
/// `key_ptr` points to `key_len` readable bytes, or `key_len` is 0.
///
/// A negative `key_len`, or a null `key_ptr` with a nonzero `key_len`, is
/// refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_keyboard_is_held(key_ptr: *const u8, key_len: i32) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `key_ptr` as `key_len` readable UTF-8 bytes.
        let key = match unsafe { utf8(key_ptr, key_len) } {
            Ok(key) => key,
            Err(err) => {
                report("key_ptr", err);
                return FfiBool::FALSE;
            }
        };
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let path = format!("Keyboard/{key}");
            match control_id_for(input, &path) {
                Some(id) => FfiBool::from(input.raw_state.keyboard.is_held(id)),
                None => FfiBool::FALSE,
            }
        })
        .unwrap_or(FfiBool::FALSE)
    })
}

/// # Safety
/// `key_ptr` points to `key_len` readable bytes, or `key_len` is 0.
///
/// A negative `key_len`, or a null `key_ptr` with a nonzero `key_len`, is
/// refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_keyboard_is_up(key_ptr: *const u8, key_len: i32) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `key_ptr` as `key_len` readable UTF-8 bytes.
        let key = match unsafe { utf8(key_ptr, key_len) } {
            Ok(key) => key,
            Err(err) => {
                report("key_ptr", err);
                return FfiBool::FALSE;
            }
        };
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let path = format!("Keyboard/{key}");
            match control_id_for(input, &path) {
                Some(id) => FfiBool::from(input.raw_state.keyboard.is_up(id)),
                None => FfiBool::FALSE,
            }
        })
        .unwrap_or(FfiBool::FALSE)
    })
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable bytes.
///
/// A negative `out_capacity` is refused with the last error set; a null
/// `out_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_keyboard_text(out_ptr: *mut u8, out_capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return 0;
            }
        };
        with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            copy_truncating(out, input.raw_state.keyboard.text_this_frame().as_bytes()).required as i32
        })
        .unwrap_or(0)
    })
}

/// Copies the name of key `index` in the native key table, the order of
/// the C# `Key` enum, for the managed test suite. Returns the required UTF-8
/// byte count, or zero past the last key.
///
/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable bytes.
///
/// A negative `out_capacity` is refused with the last error set; a null
/// `out_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_test_key_name(index: i32, out_ptr: *mut u8, out_capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_capacity` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return 0;
            }
        };
        usize::try_from(index)
            .ok()
            .and_then(|index| acacia_input::raw::KEY_NAMES.get(index))
            .map_or(0, |name| copy_truncating(out, name.as_bytes()).required as i32)
    })
}
