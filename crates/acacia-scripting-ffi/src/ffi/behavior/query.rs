use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiBehaviorState, FfiEntity, StatusCode};

use super::access::{owner, with_instance};
use super::wire::encode_state;

/// # Safety
///
/// `out_state` must point to a writable `FfiBehaviorState`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_behavior_get_state(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    out_state: *mut FfiBehaviorState,
) -> StatusCode {
    if out_state.is_null() {
        set_last_error("behavior state output pointer is null");
        return StatusCode::InvalidArgument;
    }
    let owner = owner(entity, script_type_id, attachment_identity);
    match with_instance(owner, handle, encode_state) {
        Ok(state) => {
            unsafe { out_state.write(state) };
            StatusCode::Ok
        }
        Err(status) => status,
    }
}
