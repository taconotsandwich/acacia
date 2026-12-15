use super::support::{bad_arg, status_invalid, status_ok};
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::{FfiEntity, ManagedScriptStore, ScriptTypeId, ffi::access::read_world};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FfiNetworkInputAck {
    pub snapshot_sequence: u64,
    pub sequence: u64,
    pub server_tick: u64,
    pub valid: u64,
}

/// Acknowledge the current owner-only server RPC's input after its callback commits.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_acknowledge_input() -> u32 {
    acacia_scripting_core::abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            let result = read_world(|world| {
                world
                    .get_resource::<crate::rpc::ScriptRpcExecution>()
                    .ok_or(crate::rpc::ScriptRpcError::CommandsUnavailable)?
                    .acknowledge()
            });
            match result {
                Some(Ok(())) => status_ok(),
                Some(Err(error)) => super::script_rpc::rpc_error(error),
                None => super::net_status::WorldUnavailable,
            }
        },
    )
}

/// Read the processed input bound to a live managed script's current authoritative state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_input_ack(
    entity: FfiEntity,
    script_type: u64,
    attachment: u64,
    out_ack: Out<'_, FfiNetworkInputAck>,
) -> u32 {
    acacia_scripting_core::abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_ack.is_null() {
                return bad_arg("out_ack", ArgError::Null { len: None });
            }
            if attachment == 0 {
                return status_invalid("invalid input acknowledgment query");
            }
            let Some(ack) = read_world(|world| {
                let entity = entity.into();
                let attached = world
                    .get_resource::<ManagedScriptStore>()
                    .and_then(|store| {
                        store
                            .get(entity, ScriptTypeId::from_raw_unchecked(script_type))
                            .map(|entry| entry.attachment_identity() == attachment && entry.slot().gc_handle != 0)
                    })
                    .unwrap_or(false);
                attached
                    .then(|| crate::replication::network_input_ack(world, entity, script_type))
                    .flatten()
            }) else {
                return super::net_status::WorldUnavailable;
            };
            let value = ack.map_or(FfiNetworkInputAck::default(), |ack| FfiNetworkInputAck {
                snapshot_sequence: ack.snapshot_sequence,
                sequence: u64::from(ack.sequence.0),
                server_tick: ack.server_tick,
                valid: 1,
            });
            out_ack.write(value);
            status_ok()
        },
    )
}

#[cfg(test)]
thread_local! {
    static ACKNOWLEDGMENTS: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The statuses [`acknowledge_and_capture`] got back, oldest first.
#[cfg(test)]
pub(crate) fn take_acknowledgments() -> Vec<u32> {
    ACKNOWLEDGMENTS.take()
}

/// Acknowledges the current input, then records the packet like
/// [`capture_script_rpc`](crate::ffi::capture_script_rpc).
///
/// # Safety
///
/// The contract of [`capture_script_rpc`](crate::ffi::capture_script_rpc).
#[cfg(test)]
pub(crate) unsafe extern "C" fn acknowledge_and_capture(packet: *mut u8, length: u32) -> u32 {
    assert!(acacia_scripting_core::script_commands::is_deferred());
    let status = crate::ffi::acacia_net_acknowledge_input();
    ACKNOWLEDGMENTS.with_borrow_mut(|statuses| statuses.push(status));
    // SAFETY: Forward the exact packet supplied by the managed dispatch host.
    unsafe { crate::ffi::capture_script_rpc(packet, length) }
}
