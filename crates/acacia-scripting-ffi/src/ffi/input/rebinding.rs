use super::bindings::{empty_key, encode, intern, resolve};
use super::names::name;
use acacia_input::rebind::RebindStatus;
use acacia_input::{InputConflictPolicy, InputRebind, InputRebindOptions, InputResource};
use acacia_scripting_core::abi::{In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_resource;
use acacia_scripting_core::{FfiInputBindingKey, FfiInputRebindState, report};

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_rebind_start(
    key: In<'_, FfiInputBindingKey>,
    cancel_path: u32,
    timeout: f64,
    conflicts: u8,
) -> u64 {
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
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_rebind_get_state(
    user_index: i32,
    handle: u64,
    out_state: Out<'_, FfiInputRebindState>,
) -> u8 {
    let out_state = match required(out_state) {
        Ok(out) => out,
        Err(err) => {
            report("out_state", err);
            return 0;
        }
    };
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
        let swapped = swapped
            .as_ref()
            .map_or_else(empty_key, |slot| encode(input, slot));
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
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_rebind_cancel(user_index: i32, handle: u64) -> u8 {
    super::user_access::write_user(user_index, |input, user| {
        u8::from(input.cancel_rebind(InputRebind::from_raw(user, handle)))
    })
    .unwrap_or(0)
}
