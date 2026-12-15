#[cfg(feature = "input-maps")]
use super::user_access::{read_user, write_user};
#[cfg(feature = "input-maps")]
use acacia_input::{InputBlocking, InputContextDescriptor, InputResource};
#[cfg(feature = "input-maps")]
use acacia_scripting_core::abi::utf8;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::ffi::access::write_resource;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::report;
use acacia_scripting_core::{FfiBool, StatusCode};

/// # Safety
/// `name_ptr` and `map_ptr` point to `name_len` and `map_len` readable bytes,
/// or their length is 0.
///
/// A negative `name_len` or `map_len`, a null `name_ptr` with a nonzero
/// `name_len`, or a null `map_ptr` with a nonzero `map_len`, is refused with
/// the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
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
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!(
            (
                user_index, name_ptr, name_len, priority, map_ptr, map_len, blocking, session
            ),
            u32::MAX,
            {
                // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
                let name = match unsafe { utf8(name_ptr, name_len) } {
                    Ok(name) => name,
                    Err(err) => {
                        report("name_ptr", err);
                        return u32::MAX;
                    }
                };
                // SAFETY: C# passes `map_ptr` as `map_len` readable UTF-8 bytes.
                let map = match unsafe { utf8(map_ptr, map_len) } {
                    Ok(map) => map,
                    Err(err) => {
                        report("map_ptr", err);
                        return u32::MAX;
                    }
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
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_pop_context(user_index: i32, context_id: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, context_id), StatusCode::Unsupported, {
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
        })
    })
}

/// Whether `context_id` is still on the stack of user `user_index`; false for
/// a popped context and for a user that does not exist.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_context_is_active(user_index: i32, context_id: u32) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, context_id), FfiBool::FALSE, {
            FfiBool::from(
                read_user(user_index, |_, user| {
                    user.context_stack.iter().any(|context| context.id == context_id)
                })
                .unwrap_or(false),
            )
        })
    })
}

/// Pops every context the script session `session` pushed, for every user.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_pop_session_contexts(session: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((session), StatusCode::Unsupported, {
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
        })
    })
}
