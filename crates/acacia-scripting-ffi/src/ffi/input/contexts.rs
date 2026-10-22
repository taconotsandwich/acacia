use super::helpers::decode_str;
use acacia_input::InputResource;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

/// # Safety
/// `name_ptr` must point to valid UTF-8 bytes of length `name_len`, or be null.
/// `maps_ptr` must point to valid UTF-8 bytes of length `maps_len`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_push_context(
    name_ptr: *const u8,
    name_len: i32,
    priority: i32,
    maps_ptr: *const u8,
    maps_len: i32,
    consume_all: u8,
    modal: u8,
    session: u64,
) -> u32 {
    let Some(name) = (unsafe { decode_str(name_ptr, name_len) }) else {
        return u32::MAX;
    };
    let maps_str = unsafe { decode_str(maps_ptr, maps_len) }.unwrap_or("");
    let maps: Vec<String> = maps_str
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();

    with_world_mut(|world| {
        let input = world.resource_mut::<InputResource>();
        let desc = acacia_input::InputContextDescriptor {
            name: name.to_string(),
            priority,
            maps,
            consume_all: consume_all != 0,
            modal: modal != 0,
        };
        let ctx = input.context_stack.push_for_session(desc, session);
        ctx.id
    })
    .unwrap_or(u32::MAX)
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

/// Pops every context the script session `session` pushed.
#[no_mangle]
pub extern "C" fn acacia_input_pop_session_contexts(session: u64) -> StatusCode {
    match with_world_mut(|world| {
        let Some(input) = world.get_resource_mut::<InputResource>() else {
            set_last_error("no input resource");
            return StatusCode::InternalError;
        };
        input.context_stack.pop_session(session);
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_input_context_consumer_bit(context_id: u32) -> i32 {
    with_world(|world| {
        let input = world.resource::<InputResource>();
        match input.context_stack.consumer_bit_for(context_id) {
            Some(bit) => bit as i32,
            None => -1,
        }
    })
    .unwrap_or(-1)
}
