use acacia_scripting_core::{
    error_buffer::set_last_error,
    ffi::access::{read_world, write_world},
    script_commands::is_deferred,
    FfiEntity, ManagedScriptStore, ScriptTypeId, StatusCode,
};

use crate::{
    core::net::ConnectionId,
    replication::NetworkScriptCommands,
    rpc::{
        script_commands::ScriptRpcRequest, RpcTarget, ScriptRpcError, ScriptRpcInbox,
        MAX_SCRIPT_RPC_PAYLOAD_BYTES,
    },
};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FfiScriptRpcRequest {
    pub entity: u64,
    pub script_type: u64,
    pub attachment: u64,
    pub method: u64,
    pub recipient: u64,
    pub input_tick: u32,
    pub target: u32,
}

/// Queue an entity method on the world session.
///
/// # Safety
/// The request must be readable for one record. The payload must be readable
/// for length bytes, or null when the length is zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_script_rpc_send(
    request: *const FfiScriptRpcRequest,
    payload: *const u8,
    length: i32,
) -> u32 {
    if request.is_null() {
        return invalid("script RPC request is null");
    }
    // SAFETY: The caller supplies one readable record; no alignment is required.
    let FfiScriptRpcRequest {
        entity,
        script_type,
        attachment,
        method,
        recipient,
        input_tick,
        target,
    } = unsafe { request.read_unaligned() };
    if length < 0
        || length as usize > MAX_SCRIPT_RPC_PAYLOAD_BYTES
        || (length > 0 && payload.is_null())
        || attachment == 0
    {
        return invalid("invalid script RPC arguments");
    }
    let target = match (target, recipient) {
        (255, 0) => None,
        (0, 0) => Some(RpcTarget::All),
        (1, 0) => Some(RpcTarget::Owner),
        (2, 0) => Some(RpcTarget::Others),
        (3, peer) => Some(RpcTarget::Single(ConnectionId(peer))),
        (4, 0) => Some(RpcTarget::Observers),
        _ => return invalid("invalid script RPC target"),
    };
    let bytes = if length == 0 {
        Vec::new()
    } else {
        // SAFETY: The caller guarantees a readable range; null and the bound were checked above.
        unsafe { std::slice::from_raw_parts(payload, length as usize) }.to_vec()
    };
    let entity = FfiEntity(entity).into();
    let prepared = read_world(|world| {
        let descriptor = world
            .get_resource::<ScriptRpcInbox>()
            .and_then(|inbox| inbox.method(method))
            .ok_or(ScriptRpcError::UnknownMethod)?;
        if descriptor.script_type != script_type
            || world
                .get_resource::<ManagedScriptStore>()
                .and_then(|store| {
                    store.get(entity, ScriptTypeId(script_type)).map(|entry| {
                        entry.slot().gc_handle != 0 && entry.attachment_identity() == attachment
                    })
                })
                != Some(true)
        {
            return Err(ScriptRpcError::UnknownEntity);
        }
        let generation = crate::rpc::admission::preflight(world, entity, method, target)?;
        Ok(ScriptRpcRequest {
            permit: None,
            entity,
            method,
            input_tick,
            target,
            payload: bytes,
            generation,
            managed_attachment: Some((ScriptTypeId(script_type), attachment)),
            #[cfg(feature = "native-script-replication")]
            native_attachment: None,
        })
    });
    let request = match prepared {
        Some(Ok(request)) => request,
        Some(Err(error)) => return rpc_error(error),
        None => return unavailable(),
    };
    let result = if is_deferred() {
        read_world(|world| {
            world
                .get_resource::<NetworkScriptCommands>()
                .ok_or(ScriptRpcError::CommandsUnavailable)?
                .send_rpc(request)
        })
    } else {
        write_world(|world| request.apply(world))
    };
    match result {
        Some(Ok(())) => StatusCode::Ok as u32,
        Some(Err(error)) => rpc_error(error),
        None => unavailable(),
    }
}

pub(crate) fn rpc_error(error: ScriptRpcError) -> u32 {
    set_last_error(&error.to_string());
    match error {
        ScriptRpcError::Capacity => super::net_status::Backpressure,
        ScriptRpcError::PeerNotReady => super::net_status::NotConnected,
        ScriptRpcError::CommandsUnavailable => super::net_status::WorldUnavailable,
        ScriptRpcError::WrongDirection
        | ScriptRpcError::NotOwner
        | ScriptRpcError::EntityNotVisible
        | ScriptRpcError::SequenceExhausted
        | ScriptRpcError::Replay => super::net_status::Conflict,
        ScriptRpcError::UnknownEntity => StatusCode::EntityDead as u32,
        ScriptRpcError::InvalidMethod | ScriptRpcError::UnknownMethod => {
            StatusCode::InvalidArgument as u32
        }
    }
}

fn invalid(message: &str) -> u32 {
    set_last_error(message);
    StatusCode::InvalidArgument as u32
}

fn unavailable() -> u32 {
    set_last_error("world is unavailable");
    super::net_status::WorldUnavailable
}

#[cfg(test)]
#[path = "../tests/ffi/script_rpc/test_capture.rs"]
mod test_capture;
#[cfg(test)]
pub(crate) use test_capture::{capture, send as test_send, take_calls};
