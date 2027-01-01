use acacia_ffi_abi::{self as abi, ArgError, Out};
use acacia_net::core::net::SessionRole;
use acacia_net::engine::{self, connection_id, connection_id_raw};

use super::support::{
    bad_arg, map_replication_bridge_error, push_replication_bridge_inbound, status_invalid, status_ok,
    with_replication_bridge,
};
use super::{FfiReplicationBridgeDisconnectLease, FfiReplicationBridgeLease};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_replication_message_type_id() -> u64 {
    acacia_ffi_abi::guard(|| engine::replication_batch_type_id().value())
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_replication_set_session(role: u8) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            let Some(role) = SessionRole::from_u8(role) else {
                return status_invalid("invalid replication role");
            };
            match with_replication_bridge(|bridge| {
                engine::restart_replication_bridge(bridge, role).map_err(map_replication_bridge_error)
            }) {
                Ok(()) => status_ok(),
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_replication_peer_connected(peer: u64, local_client: u64) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || match with_replication_bridge(|bridge| {
            bridge
                .bind_local_client((local_client != 0).then_some(connection_id(local_client)))
                .map_err(map_replication_bridge_error)?;
            bridge
                .connect_peer(connection_id(peer))
                .map(|_| ())
                .map_err(map_replication_bridge_error)
        }) {
            Ok(()) => status_ok(),
            Err(code) => code,
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_replication_peer_disconnected(peer: u64) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || match with_replication_bridge(|bridge| {
            bridge.disconnect_peer(connection_id(peer));
            Ok(())
        }) {
            Ok(()) => status_ok(),
            Err(code) => code,
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
/// Lease one terminal replication peer-disconnect request. A zero request id means
/// no request is currently queued.
pub extern "C" fn acacia_net_replication_disconnect_lease(
    out_lease: Out<'_, FfiReplicationBridgeDisconnectLease>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_lease.is_null() {
                return bad_arg("out_lease", ArgError::Null { len: None });
            }
            match with_replication_bridge(|bridge| {
                bridge.lease_disconnect_request().map_err(map_replication_bridge_error)
            }) {
                Ok(lease) => {
                    let record = lease.map_or(FfiReplicationBridgeDisconnectLease::default(), |lease| {
                        FfiReplicationBridgeDisconnectLease {
                            request_id: lease.id,
                            peer: connection_id_raw(lease.peer),
                        }
                    });
                    out_lease.write(record);
                    status_ok()
                }
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_replication_disconnect_complete(request_id: u64, accepted: u8) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            let accepted = match accepted {
                0 => false,
                1 => true,
                _ => return status_invalid("accepted must be zero or one"),
            };
            match with_replication_bridge(|bridge| {
                bridge
                    .complete_disconnect_request(request_id, accepted)
                    .map_err(map_replication_bridge_error)
            }) {
                Ok(()) => status_ok(),
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
/// Push one opaque replication batch received by the active managed transport.
///
/// # Safety
///
/// When `payload_len` is above zero, `payload_ptr` must point to that many
/// initialized bytes that stay unmutated for this call. A zero `payload_len`
/// ignores `payload_ptr`. The pointer is not retained.
pub unsafe extern "C" fn acacia_net_replication_push_inbound(
    peer: u64,
    payload_ptr: *const u8,
    payload_len: i32,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            // SAFETY: C# passes `payload_ptr` as a replication batch byte array of
            // `payload_len` bytes that stays unmutated during the call.
            let payload = match unsafe { abi::slice(payload_ptr, payload_len) } {
                Ok(payload) => payload,
                Err(err) => return bad_arg("payload_ptr", err),
            };
            match with_replication_bridge(|bridge| {
                push_replication_bridge_inbound(bridge, connection_id(peer), payload)
            }) {
                Ok(()) => status_ok(),
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
/// Read the next outbound replication payload length, or `-1` when idle.
pub extern "C" fn acacia_net_replication_outbound_next_len(out_len: Out<'_, i32>) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_len.is_null() {
                return bad_arg("out_len", ArgError::Null { len: None });
            }
            match with_replication_bridge(|bridge| bridge.next_outbound_len().map_err(map_replication_bridge_error)) {
                Ok(length) => {
                    let length = length.map_or(-1, |value| {
                        i32::try_from(value).expect("bridge payload length exceeds i32")
                    });
                    out_len.write(length);
                    status_ok()
                }
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
/// Copy and lease the next outbound replication payload for transport delivery.
///
/// # Safety
///
/// When `payload_capacity` is above zero, `payload_ptr` must point to that
/// many initialized bytes that nothing else touches for this call. The callee
/// does not use their prior contents, but initialization is required because
/// it forms a mutable slice over the entire buffer. The pointer is not
/// retained.
pub unsafe extern "C" fn acacia_net_replication_outbound_lease(
    out_lease: Out<'_, FfiReplicationBridgeLease>,
    payload_ptr: *mut u8,
    payload_capacity: i32,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_lease.is_null() {
                return bad_arg("out_lease", ArgError::Null { len: None });
            }
            // SAFETY: C# passes `payload_ptr` as an initialized byte array of
            // `payload_capacity` elements that nothing else touches during the call.
            let payload = match unsafe { abi::slice_mut(payload_ptr, payload_capacity) } {
                Ok(payload) => payload,
                Err(err) => return bad_arg("payload_ptr", err),
            };
            match with_replication_bridge(|bridge| {
                bridge
                    .lease_outbound_into(payload)
                    .map_err(map_replication_bridge_error)
            }) {
                Ok(lease) => {
                    let record = lease.map_or(FfiReplicationBridgeLease::default(), |lease| {
                        FfiReplicationBridgeLease {
                            lease_id: lease.id,
                            peer: connection_id_raw(lease.peer),
                            payload_len: i32::try_from(lease.payload_len).expect("bridge payload length exceeds i32"),
                            _reserved: 0,
                        }
                    });
                    out_lease.write(record);
                    status_ok()
                }
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_replication_outbound_complete(lease_id: u64, accepted: u8) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            let accepted = match accepted {
                0 => false,
                1 => true,
                _ => return status_invalid("accepted must be zero or one"),
            };
            match with_replication_bridge(|bridge| {
                bridge
                    .complete_outbound(lease_id, accepted)
                    .map_err(map_replication_bridge_error)
            }) {
                Ok(()) => status_ok(),
                Err(code) => code,
            }
        },
    )
}
