use acacia_scripting_core::{
    FfiScriptTypeId, ScriptTypeMap, StatusCode,
    error_buffer::set_last_error,
    ffi::access::write_resource_optional,
    script_rpc::{ScriptRpcDirection, ScriptRpcMethod},
};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_register_network_contract(
    script_type: FfiScriptTypeId,
    network_type: u64,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match write_resource_optional::<ScriptTypeMap, _>(|types| {
            types.register_network_contract(
                acacia_scripting_core::ScriptTypeId::from_raw_unchecked(script_type.0),
                network_type,
            )
        }) {
            Some(Some(Ok(()))) => StatusCode::Ok,
            Some(Some(Err(error))) => {
                set_last_error(&error.to_string());
                StatusCode::InvalidArgument
            }
            Some(None) => StatusCode::ScriptNotFound,
            None => StatusCode::InternalError,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_script_register_rpc(
    script_type: FfiScriptTypeId,
    method: u64,
    signature: u64,
    direction: u8,
    require_owner: u8,
    predict: u8,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let direction = match direction {
            0 => ScriptRpcDirection::Server,
            1 => ScriptRpcDirection::Client,
            _ => {
                set_last_error("invalid RPC direction");
                return StatusCode::InvalidArgument;
            }
        };
        if require_owner > 1 || predict > 1 {
            set_last_error("invalid RPC ownership policy");
            return StatusCode::InvalidArgument;
        }
        match write_resource_optional::<ScriptTypeMap, _>(|types| {
            types.register_rpc(ScriptRpcMethod {
                id: method,
                script_type: script_type.0,
                signature,
                direction,
                require_owner: require_owner != 0,
                predict: predict != 0,
            })
        }) {
            Some(Some(Ok(()))) => StatusCode::Ok,
            Some(Some(Err(error))) => {
                set_last_error(&error.to_string());
                StatusCode::InvalidArgument
            }
            Some(None) => {
                set_last_error("script registration is missing");
                StatusCode::ScriptNotFound
            }
            None => {
                set_last_error("world is unavailable");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg(test)]
#[path = "../../tests/ffi/script/rpc/mod.rs"]
mod tests;
