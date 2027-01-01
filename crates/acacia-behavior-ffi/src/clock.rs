use crate::ffi_types::FfiBehaviorYield;
use acacia_behavior::engine::execution_from_bits;
use acacia_behavior::{BehaviorClock, BehaviorOutcome, FeedbackRejected, PausePolicy};
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::access::{owner, with_instance_mut};
use super::input::map_vm_error;
use super::operations::advance;

const FEEDBACK_QUEUED: u8 = 0;
const FEEDBACK_STALE: u8 = 1;
const FEEDBACK_FULL: u8 = 2;

fn read_clock(clock: u8) -> Result<BehaviorClock, StatusCode> {
    match clock {
        value if value == BehaviorClock::Manual as u8 => Ok(BehaviorClock::Manual),
        value if value == BehaviorClock::Frame as u8 => Ok(BehaviorClock::Frame),
        value if value == BehaviorClock::Fixed as u8 => Ok(BehaviorClock::Fixed),
        _ => {
            set_last_error("behavior clock must be Manual, Frame or Fixed");
            Err(StatusCode::InvalidArgument)
        }
    }
}

fn read_pause_policy(policy: u8) -> Result<PausePolicy, StatusCode> {
    match policy {
        value if value == PausePolicy::Freeze as u8 => Ok(PausePolicy::Freeze),
        value if value == PausePolicy::CatchUp as u8 => Ok(PausePolicy::CatchUp),
        _ => {
            set_last_error("behavior pause policy must be Freeze or CatchUp");
            Err(StatusCode::InvalidArgument)
        }
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_step(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    clock: u8,
    step: u64,
    delta_time: f32,
    out_yield: Out<'_, FfiBehaviorYield>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let clock = match read_clock(clock) {
            Ok(clock) => clock,
            Err(status) => return status,
        };
        advance(
            entity,
            script_type_id,
            attachment_identity,
            handle,
            out_yield,
            |instance| instance.vm_mut().begin_step(clock, step, delta_time),
        )
    })
}

/// The phase comes from the owner, so one instance always ticks on the same steps.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_configure_clock(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    clock: u8,
    tick_interval: u32,
    pause_policy: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let (clock, pause_policy) = match (read_clock(clock), read_pause_policy(pause_policy)) {
            (Ok(clock), Ok(pause_policy)) => (clock, pause_policy),
            (Err(status), _) | (_, Err(status)) => return status,
        };
        let owner = owner(entity, script_type_id, attachment_identity);
        let tick_phase = owner.tick_phase(tick_interval);
        match with_instance_mut(owner, handle, |instance, _| {
            instance
                .vm_mut()
                .configure_clock(clock, tick_interval, tick_phase, pause_policy)
                .map_err(map_vm_error)
        }) {
            Ok(()) => StatusCode::Ok,
            Err(status) => status,
        }
    })
}

/// Reports through `out_result` whether the outcome was queued: refusing an outcome is an expected
/// answer for a sender that raced an activation's end, not a failed call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_post_feedback(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    execution: u64,
    kind: u32,
    value: u64,
    out_result: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_result.is_null() {
            return report("out_result", ArgError::Null { len: None });
        }
        let owner = owner(entity, script_type_id, attachment_identity);
        let posted = with_instance_mut(owner, handle, |instance, _| {
            let outcome = BehaviorOutcome { kind, value };
            Ok(instance.vm_mut().post_feedback(execution_from_bits(execution), outcome))
        });
        match posted {
            Ok(posted) => {
                let result = match posted {
                    Ok(()) => FEEDBACK_QUEUED,
                    Err(FeedbackRejected::Stale) => FEEDBACK_STALE,
                    Err(FeedbackRejected::Full) => FEEDBACK_FULL,
                };
                out_result.write(result);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}
