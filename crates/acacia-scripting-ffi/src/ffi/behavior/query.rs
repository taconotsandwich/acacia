use acacia_scripting_core::abi::{Out, required};
use acacia_scripting_core::{FfiBehaviorState, FfiEntity, StatusCode, report};

use super::access::{owner, with_instance};
use super::wire::encode_state;

#[unsafe(no_mangle)]
pub extern "C" fn acacia_behavior_get_state(
    entity: FfiEntity,
    script_type_id: u64,
    attachment_identity: u64,
    handle: u64,
    out_state: Out<'_, FfiBehaviorState>,
) -> StatusCode {
    let out_state = match required(out_state) {
        Ok(out) => out,
        Err(err) => return report("out_state", err),
    };
    let owner = owner(entity, script_type_id, attachment_identity);
    match with_instance(owner, handle, encode_state) {
        Ok(state) => {
            out_state.write(state);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}
