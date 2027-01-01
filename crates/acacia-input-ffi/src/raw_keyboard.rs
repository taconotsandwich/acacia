use acacia_ffi_abi::{copy_truncating, query_out_slice, utf8};
use acacia_input::{Input, Key, Keyboard, KeyboardDevice};
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiBool, report};

// ---------------------------------------------------------------------------
// Raw keyboard queries
// ---------------------------------------------------------------------------

/// Reads one key of the current keyboard. A name outside the [`Key`] table
/// reads as a key that is up.
fn read_key(name: &str, read: impl FnOnce(KeyboardDevice<'_>, Key) -> bool) -> bool {
    let Some(key) = Key::from_code(name) else {
        return false;
    };
    with_world(|world| read(Keyboard::current(&world.resource::<Input>()), key)).unwrap_or(false)
}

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
        FfiBool::from(read_key(key, |keyboard, key| keyboard.started_this_frame(key)))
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
        FfiBool::from(read_key(key, |keyboard, key| keyboard.is_pressed(key)))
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
        FfiBool::from(read_key(key, |keyboard, key| keyboard.canceled_this_frame(key)))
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

/// Copies the name of key number `index`, counted from 1, for the managed
/// test suite to check the C# `Key` enum's numbers with. Returns the required
/// UTF-8 byte count, or zero past the last key.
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
            .and_then(acacia_input::raw::Key::from_index)
            .map_or(0, |key| copy_truncating(out, key.code().as_bytes()).required as i32)
    })
}
