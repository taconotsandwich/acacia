use super::helpers::{control_id_for, decode_str, write_str_to_buffer};
use acacia_input::InputResource;
use acacia_scripting_core::FfiBool;
use acacia_scripting_core::ffi::access::read_world as with_world;

// ---------------------------------------------------------------------------
// Raw keyboard queries
// ---------------------------------------------------------------------------

/// # Safety
/// `key_ptr` must point to valid UTF-8 bytes of length `key_len`, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_keyboard_is_down(
    key_ptr: *const u8,
    key_len: i32,
) -> FfiBool {
    let Some(key) = (unsafe { decode_str(key_ptr, key_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let path = format!("Keyboard/{key}");
        match control_id_for(&input, &path) {
            Some(id) => FfiBool::from(input.raw_state.keyboard.is_down(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `key_ptr` must point to valid UTF-8 bytes of length `key_len`, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_keyboard_is_held(
    key_ptr: *const u8,
    key_len: i32,
) -> FfiBool {
    let Some(key) = (unsafe { decode_str(key_ptr, key_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let path = format!("Keyboard/{key}");
        match control_id_for(&input, &path) {
            Some(id) => FfiBool::from(input.raw_state.keyboard.is_held(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `key_ptr` must point to valid UTF-8 bytes of length `key_len`, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_keyboard_is_up(key_ptr: *const u8, key_len: i32) -> FfiBool {
    let Some(key) = (unsafe { decode_str(key_ptr, key_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let path = format!("Keyboard/{key}");
        match control_id_for(&input, &path) {
            Some(id) => FfiBool::from(input.raw_state.keyboard.is_up(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `out_ptr` must point to a writable byte buffer of `out_capacity`, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_keyboard_text(out_ptr: *mut u8, out_capacity: i32) -> i32 {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        unsafe {
            write_str_to_buffer(
                input.raw_state.keyboard.text_this_frame(),
                out_ptr,
                out_capacity,
            )
        }
    })
    .unwrap_or(0)
}

/// Copies the name of key `index` in the native key table, the order of
/// the C# `Key` enum, for the managed test suite. Returns the required UTF-8
/// byte count, or zero past the last key.
///
/// # Safety
/// `out_ptr` must point to a writable byte buffer of `out_capacity`, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_test_key_name(
    index: i32,
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    usize::try_from(index)
        .ok()
        .and_then(|index| acacia_input::raw::KEY_NAMES.get(index))
        .map_or(0, |name| unsafe {
            write_str_to_buffer(name, out_ptr, out_capacity)
        })
}
