use super::helpers::decode_str;
use super::user_access::{read_user, write_user};
use acacia_input::{InputBlocking, InputContextDescriptor, InputResource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_resource;
use acacia_scripting_core::{FfiBool, StatusCode};

/// # Safety
/// `name_ptr` and `map_ptr` must point to valid UTF-8 bytes of their respective lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_push_context(
    user_index: i32,
    name_ptr: *const u8,
    name_len: i32,
    priority: i32,
    map_ptr: *const u8,
    map_len: i32,
    blocking: u8,
    session: u64,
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
    write_user(user_index, |input, user| {
        let state = input.user_mut(user).expect("user was validated");
        let descriptor = InputContextDescriptor {
            name: name.to_string(),
            priority,
            map: map.to_string(),
            blocking,
        };
        match state.context_stack.push_for_session(descriptor, session) {
            Ok(context) => context.id,
            Err(error) => {
                set_last_error(&error.to_string());
                u32::MAX
            }
        }
    })
    .unwrap_or(u32::MAX)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_pop_context(user_index: i32, context_id: u32) -> StatusCode {
    write_user(user_index, |input, user| {
        match input
            .user_mut(user)
            .expect("user was validated")
            .context_stack
            .pop(context_id)
        {
            Some(_) => StatusCode::Ok,
            None => {
                set_last_error("context not found");
                StatusCode::InvalidArgument
            }
        }
    })
    .unwrap_or_else(|status| status)
}

/// Whether `context_id` is still on the stack of user `user_index`; false for
/// a popped context and for a user that does not exist.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_context_is_active(user_index: i32, context_id: u32) -> FfiBool {
    FfiBool::from(
        read_user(user_index, |_, user| {
            user.context_stack
                .iter()
                .any(|context| context.id == context_id)
        })
        .unwrap_or(false),
    )
}

/// Pops every context the script session `session` pushed, for every user.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_pop_session_contexts(session: u64) -> StatusCode {
    write_resource::<InputResource, _>(|input| {
        let users = input.users().collect::<Vec<_>>();
        for user in users {
            input
                .user_mut(user)
                .expect("listed user is valid")
                .context_stack
                .pop_session(session);
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|status| {
        set_last_error("input resource is unavailable");
        status
    })
}
