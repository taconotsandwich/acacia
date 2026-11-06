use crate::core::net::ConnectionId;

use super::common::{
    map_replication_bridge_error, push_replication_bridge_inbound, slice_arg, slice_arg_mut,
    status_invalid, status_ok, with_replication_bridge, write_out,
};
use super::{FfiReplicationBridgeDisconnectLease, FfiReplicationBridgeLease};

#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_ecs_ir_message_type_id() -> u64 {
    crate::replication::native_transport::message_type_id().raw()
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_ecs_ir_set_session(role: u8) -> u32 {
    let Some(role) = crate::replication::ReplicationBridgeRole::from_u8(role) else {
        return status_invalid("invalid ECS IR replication role");
    };
    match with_replication_bridge(|bridge| {
        bridge
            .restart(role)
            .map(|_| ())
            .map_err(map_replication_bridge_error)
    }) {
        Ok(()) => status_ok(),
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_ecs_ir_peer_connected(peer: u64, local_client: u64) -> u32 {
    match with_replication_bridge(|bridge| {
        bridge
            .bind_local_client((local_client != 0).then_some(ConnectionId(local_client)))
            .map_err(map_replication_bridge_error)?;
        bridge
            .connect_peer(ConnectionId(peer))
            .map(|_| ())
            .map_err(map_replication_bridge_error)
    }) {
        Ok(()) => status_ok(),
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_ecs_ir_peer_disconnected(peer: u64) -> u32 {
    match with_replication_bridge(|bridge| {
        bridge.disconnect_peer(ConnectionId(peer));
        Ok(())
    }) {
        Ok(()) => status_ok(),
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
/// Lease one terminal ECS IR peer-disconnect request.
///
/// # Safety
///
/// `out_lease` must be non-null, aligned for
/// [`FfiReplicationBridgeDisconnectLease`], and exclusively writable for one
/// lease record for this call. It is out-only: its prior contents are not read
/// or dropped, so the storage may be uninitialized. The pointer is not
/// retained. A zero request id means no request is currently queued.
pub unsafe extern "C" fn acacia_net_ecs_ir_disconnect_lease(
    out_lease: *mut FfiReplicationBridgeDisconnectLease,
) -> u32 {
    if out_lease.is_null() {
        return status_invalid("out_lease is null");
    }
    match with_replication_bridge(|bridge| {
        bridge
            .lease_disconnect_request()
            .map_err(map_replication_bridge_error)
    }) {
        Ok(lease) => {
            let record = lease.map_or(FfiReplicationBridgeDisconnectLease::default(), |lease| {
                FfiReplicationBridgeDisconnectLease {
                    request_id: lease.id,
                    peer: lease.peer.0,
                }
            });
            // SAFETY: The null check above enforces that `out_lease` is
            // non-null. The managed caller guarantees it is aligned and
            // writable for one `FfiReplicationBridgeDisconnectLease` without
            // concurrent access for this call. The storage need not be
            // initialized because `write_out` does not read or drop it.
            unsafe { write_out(out_lease, record) };
            status_ok()
        }
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_ecs_ir_disconnect_complete(request_id: u64, accepted: u8) -> u32 {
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
}

#[unsafe(no_mangle)]
/// Push one opaque ECS IR batch received by the active managed transport.
///
/// # Safety
///
/// `payload_len` is a non-negative byte count. When it is positive,
/// `payload_ptr` must be non-null, aligned for `u8`, and address that many
/// initialized bytes available for shared read access without mutation for
/// this call. When it is zero, `payload_ptr` is ignored and may be null. The
/// pointer is not retained.
pub unsafe extern "C" fn acacia_net_ecs_ir_push_inbound(
    peer: u64,
    payload_ptr: *const u8,
    payload_len: i32,
) -> u32 {
    if payload_len < 0 {
        return status_invalid("payload_len is negative");
    }
    let payload = if payload_len == 0 {
        &[]
    } else if payload_ptr.is_null() {
        return status_invalid("payload_ptr is null but payload_len is positive");
    } else {
        // SAFETY: The checks above enforce a non-negative byte length and a
        // non-null pointer when that length is positive. The managed caller
        // guarantees `payload_ptr` is aligned for `u8` and addresses
        // `payload_len` initialized bytes that remain readable without mutation
        // for this call. A zero length does not inspect `payload_ptr`.
        unsafe { slice_arg(payload_ptr, payload_len as usize) }
    };
    match with_replication_bridge(|bridge| {
        push_replication_bridge_inbound(bridge, ConnectionId(peer), payload)
    }) {
        Ok(()) => status_ok(),
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
/// Read the next outbound ECS IR payload length, or `-1` when idle.
///
/// # Safety
///
/// `out_len` must be non-null, aligned for `i32`, and exclusively writable for
/// one `i32` for this call. It is out-only: its prior contents are not read or
/// dropped, so the storage may be uninitialized. The pointer is not retained.
pub unsafe extern "C" fn acacia_net_ecs_ir_outbound_next_len(out_len: *mut i32) -> u32 {
    if out_len.is_null() {
        return status_invalid("out_len is null");
    }
    match with_replication_bridge(|bridge| {
        bridge
            .next_outbound_len()
            .map_err(map_replication_bridge_error)
    }) {
        Ok(length) => {
            let length = length.map_or(-1, |value| {
                i32::try_from(value).expect("bridge payload length exceeds i32")
            });
            // SAFETY: The null check above enforces that `out_len` is non-null.
            // The managed caller guarantees it is aligned and writable for one
            // `i32` without concurrent access for this call. The storage need
            // not be initialized because `write_out` does not read or drop it.
            unsafe { write_out(out_len, length) };
            status_ok()
        }
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
/// Copy and lease the next outbound ECS IR payload for transport delivery.
///
/// # Safety
///
/// `out_lease` must be non-null, aligned for [`FfiReplicationBridgeLease`], and
/// exclusively writable for one lease record for this call. It is out-only and
/// may be uninitialized.
///
/// `payload_capacity` is a non-negative byte count. `payload_ptr` may be null
/// only when that count is zero. For a positive capacity, it must be aligned
/// for `u8`, must not overlap `out_lease`, and must provide exclusive access to
/// `payload_capacity` initialized `u8` elements for this call. The callee does
/// not use their prior contents, but initialization is required because it
/// forms a mutable slice over the entire buffer. Neither pointer is retained.
pub unsafe extern "C" fn acacia_net_ecs_ir_outbound_lease(
    out_lease: *mut FfiReplicationBridgeLease,
    payload_ptr: *mut u8,
    payload_capacity: i32,
) -> u32 {
    if out_lease.is_null() {
        return status_invalid("out_lease is null");
    }
    if payload_capacity < 0 {
        return status_invalid("payload_capacity is negative");
    }
    if payload_capacity > 0 && payload_ptr.is_null() {
        return status_invalid("payload_ptr is null but payload_capacity is positive");
    }
    // SAFETY: The checks above enforce a non-null `out_lease`, a non-negative
    // byte capacity, and a non-null `payload_ptr` when that capacity is positive.
    // The managed caller guarantees `out_lease` is aligned and writable for one
    // `FfiReplicationBridgeLease` without concurrent access for this call; it
    // need not be initialized because `write_out` does not read or drop it. For
    // a positive capacity, `payload_ptr` must address that many initialized
    // bytes, aligned for `u8` and exclusively writable for the call without
    // overlapping `out_lease`. A zero capacity does not inspect `payload_ptr`.
    unsafe {
        let payload = slice_arg_mut(payload_ptr, payload_capacity as usize);
        match with_replication_bridge(|bridge| {
            bridge
                .lease_outbound_into(payload)
                .map_err(map_replication_bridge_error)
        }) {
            Ok(lease) => {
                let record = lease.map_or(FfiReplicationBridgeLease::default(), |lease| {
                    FfiReplicationBridgeLease {
                        lease_id: lease.id,
                        peer: lease.peer.0,
                        payload_len: i32::try_from(lease.payload_len)
                            .expect("bridge payload length exceeds i32"),
                        _reserved: 0,
                    }
                });
                write_out(out_lease, record);
                status_ok()
            }
            Err(code) => code,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_ecs_ir_outbound_complete(lease_id: u64, accepted: u8) -> u32 {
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
}
