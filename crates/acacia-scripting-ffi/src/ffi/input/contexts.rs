use super::helpers::decode_str;
use acacia_input::{InputBlocking, InputContextDescriptor, InputResource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::StatusCode;

/// # Safety
/// `name_ptr` and `map_ptr` must point to valid UTF-8 bytes of their respective lengths.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_push_context(
    name_ptr: *const u8,
    name_len: i32,
    priority: i32,
    map_ptr: *const u8,
    map_len: i32,
    blocking: u8,
) -> u32 {
    let Some(name) = (unsafe { decode_str(name_ptr, name_len) }) else {
        set_last_error("invalid input context name");
        return u32::MAX;
    };
    let Some(map) = (unsafe { decode_str(map_ptr, map_len) }) else {
        set_last_error("invalid input context map");
        return u32::MAX;
    };
    if map.is_empty() {
        set_last_error("input context requires one map");
        return u32::MAX;
    }
    let blocking = match blocking {
        0 => InputBlocking::None,
        1 => InputBlocking::BoundControls,
        2 => InputBlocking::All,
        _ => {
            set_last_error("invalid input blocking mode");
            return u32::MAX;
        }
    };
    with_world_mut(|world| {
        let input = world.resource_mut::<InputResource>();
        let descriptor = InputContextDescriptor {
            name: name.to_string(),
            priority,
            map: map.to_string(),
            blocking,
        };
        match input.context_stack.push(descriptor) {
            Ok(context) => context.id,
            Err(error) => {
                set_last_error(&error.to_string());
                u32::MAX
            }
        }
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        u32::MAX
    })
}

#[no_mangle]
pub extern "C" fn acacia_input_pop_context(context_id: u32) -> StatusCode {
    match with_world_mut(|world| {
        let input = world.resource_mut::<InputResource>();
        match input.context_stack.pop(context_id) {
            Some(_) => StatusCode::Ok,
            None => {
                set_last_error("context not found");
                StatusCode::InvalidArgument
            }
        }
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
