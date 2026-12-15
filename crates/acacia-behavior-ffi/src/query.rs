use crate::ffi_types::FfiBehaviorState;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::access::{owner, with_instance};
use super::wire::encode_state;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_get_state(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    out_state: Out<'_, FfiBehaviorState>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_state.is_null() {
            return report("out_state", ArgError::Null { len: None });
        }
        let owner = owner(entity, script_type_id, attachment_identity);
        match with_instance(owner, handle, encode_state) {
            Ok(state) => {
                out_state.write(state);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}
