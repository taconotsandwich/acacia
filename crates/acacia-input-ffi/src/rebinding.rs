#[cfg(feature = "input-maps")]
use super::bindings::{empty_key, encode, resolve};
#[cfg(feature = "input-maps")]
use super::names::{intern, name};
use crate::ffi_types::{FfiInputBindingKey, FfiInputRebindState};
#[cfg(feature = "input-maps")]
use acacia_input::rebind::RebindStatus;
#[cfg(feature = "input-maps")]
use acacia_input::{InputConflictPolicy, InputRebind, InputRebindOptions, InputResource};
#[cfg(feature = "input-maps")]
use acacia_scripting_core::abi::{ArgError, required};
use acacia_scripting_core::abi::{In, Out};
#[cfg(feature = "input-maps")]
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::ffi::access::write_resource;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::report;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_rebind_start(
    key: In<'_, FfiInputBindingKey>,
    cancel_path: u32,
    timeout: f64,
    conflicts: u8,
) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((key, cancel_path, timeout, conflicts), 0, {
            let key = match required(key) {
                Ok(key) => key,
                Err(err) => {
                    report("key", err);
                    return 0;
                }
            };
            let Ok(timeout) = std::time::Duration::try_from_secs_f64(timeout) else {
                return 0;
            };
            let conflicts = match conflicts {
                0 => InputConflictPolicy::Reject,
                1 => InputConflictPolicy::Swap,
                2 => InputConflictPolicy::Allow,
                _ => return 0,
            };
            write_resource::<InputResource, _>(|input| {
                let result = (|| {
                    let slot = resolve(input, key)?;
                    let cancel_with = if cancel_path == 0 {
                        None
                    } else {
                        Some(
                            name(input, cancel_path)
                                .ok_or(acacia_input::BindingError::EmptyPath)?
                                .to_owned(),
                        )
                    };
                    input.start_rebind(
                        &slot,
                        InputRebindOptions {
                            cancel_with,
                            timeout,
                            conflicts,
                        },
                    )
                })();
                match result {
                    Ok(handle) => handle.id(),
                    Err(error) => {
                        set_last_error(&error.to_string());
                        0
                    }
                }
            })
            .unwrap_or(0)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_rebind_get_state(
    user_index: i32,
    handle: u64,
    out_state: Out<'_, FfiInputRebindState>,
) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, handle, out_state), 0, {
            if out_state.is_null() {
                report("out_state", ArgError::Null { len: None });
                return 0;
            }
            write_resource::<InputResource, _>(|input| {
                let user = input.user_at(u32::try_from(user_index).ok()?)?;
                let handle = InputRebind::from_raw(user, handle);
                let status = match input.rebind_status(handle)? {
                    RebindStatus::Listening => 0,
                    RebindStatus::Completed { .. } => 1,
                    RebindStatus::Canceled => 2,
                    RebindStatus::TimedOut => 3,
                    RebindStatus::Rejected { .. } => 4,
                };
                let candidate = input.rebind_candidate(handle).unwrap_or("").to_owned();
                let swapped = input.rebind_swapped_with(handle).cloned();
                let swapped = swapped.as_ref().map_or_else(empty_key, |slot| encode(input, slot));
                out_state.write(FfiInputRebindState {
                    status,
                    candidate: intern(input, &candidate),
                    swapped,
                });
                Some(1)
            })
            .ok()
            .flatten()
            .unwrap_or(0)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_rebind_cancel(user_index: i32, handle: u64) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, handle), 0, {
            super::user_access::write_user(user_index, |input, user| {
                u8::from(input.cancel_rebind(InputRebind::from_raw(user, handle)))
            })
            .unwrap_or(0)
        })
    })
}
