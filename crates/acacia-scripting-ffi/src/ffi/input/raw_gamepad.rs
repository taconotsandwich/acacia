use super::helpers::{control_id_for, decode_str};
use acacia_input::InputResource;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiBool, FfiGamepadModel};

// ---------------------------------------------------------------------------
// Raw gamepad queries
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn acacia_input_gamepad_count() -> i32 {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        input.raw_state.gamepads.len() as i32
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_gamepad_is_connected(index: i32) -> FfiBool {
    if index < 0 {
        return FfiBool::FALSE;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        match input.raw_state.gamepads.get(index as usize) {
            Some(g) => FfiBool::from(g.connected),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `out_ptr` must point to a writable buffer of `out_capacity` bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_gamepad_name(
    index: i32,
    out_ptr: *mut u8,
    out_capacity: i32,
) -> i32 {
    if index < 0 || out_capacity < 0 {
        return 0;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(g) = input.raw_state.gamepads.get(index as usize) else {
            return 0;
        };
        let name_bytes = g.name.as_bytes();
        let required = name_bytes.len() as i32;
        if out_ptr.is_null() || out_capacity == 0 {
            return required;
        }
        let to_write = (required as usize).min(out_capacity as usize);
        unsafe { std::ptr::copy_nonoverlapping(name_bytes.as_ptr(), out_ptr, to_write) };
        required
    })
    .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn acacia_input_gamepad_model(index: i32) -> FfiGamepadModel {
    if index < 0 {
        return FfiGamepadModel::GENERIC;
    }
    with_world(|world| {
        let input = world.resource::<InputResource>();
        match input.raw_state.gamepads.get(index as usize) {
            Some(g) => crate::conversions::gamepad_model_to_ffi(g.model),
            None => FfiGamepadModel::GENERIC,
        }
    })
    .unwrap_or(FfiGamepadModel::GENERIC)
}

/// # Safety
/// `button_ptr` must point to valid UTF-8 bytes of length `button_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_gamepad_is_down(
    index: i32,
    button_ptr: *const u8,
    button_len: i32,
) -> FfiBool {
    if index < 0 {
        return FfiBool::FALSE;
    }
    let Some(button) = (unsafe { decode_str(button_ptr, button_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(g) = input.raw_state.gamepads.get(index as usize) else {
            return FfiBool::FALSE;
        };
        let path = format!("Gamepad/{button}");
        match control_id_for(&input, &path) {
            Some(id) => FfiBool::from(g.is_down(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `button_ptr` must point to valid UTF-8 bytes of length `button_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_gamepad_is_held(
    index: i32,
    button_ptr: *const u8,
    button_len: i32,
) -> FfiBool {
    if index < 0 {
        return FfiBool::FALSE;
    }
    let Some(button) = (unsafe { decode_str(button_ptr, button_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(g) = input.raw_state.gamepads.get(index as usize) else {
            return FfiBool::FALSE;
        };
        let path = format!("Gamepad/{button}");
        match control_id_for(&input, &path) {
            Some(id) => FfiBool::from(g.is_held(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `button_ptr` must point to valid UTF-8 bytes of length `button_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_gamepad_is_up(
    index: i32,
    button_ptr: *const u8,
    button_len: i32,
) -> FfiBool {
    if index < 0 {
        return FfiBool::FALSE;
    }
    let Some(button) = (unsafe { decode_str(button_ptr, button_len) }) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(g) = input.raw_state.gamepads.get(index as usize) else {
            return FfiBool::FALSE;
        };
        let path = format!("Gamepad/{button}");
        match control_id_for(&input, &path) {
            Some(id) => FfiBool::from(g.is_up(id)),
            None => FfiBool::FALSE,
        }
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `axis_ptr` must point to valid UTF-8 bytes of length `axis_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_gamepad_axis(
    index: i32,
    axis_ptr: *const u8,
    axis_len: i32,
) -> f32 {
    if index < 0 {
        return 0.0;
    }
    let Some(axis) = (unsafe { decode_str(axis_ptr, axis_len) }) else {
        return 0.0;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let Some(g) = input.raw_state.gamepads.get(index as usize) else {
            return 0.0;
        };
        let path = format!("Gamepad/{axis}");
        match control_id_for(&input, &path) {
            Some(id) => g.axis(id),
            None => 0.0,
        }
    })
    .unwrap_or(0.0)
}
