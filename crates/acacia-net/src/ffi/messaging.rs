use acacia_scripting_core::error_buffer::set_last_error;

use crate::core::channel::ChannelKind;
use crate::core::error::NetError;
use crate::core::message::MessageTypeId;
use crate::core::net::{ConnectionId, NetworkSession};

use super::common::{
    map_net_error, slice_arg, status_invalid, status_ok, with_net, write_out, write_out_slice,
};
use super::{FfiChannelKind, FfiRawIncoming, net_status};

/// Declare that the local app sends messages with the given
/// `MessageTypeId` on the given channel kind. Idempotent; safe to call
/// repeatedly. Returns `net_status::Conflict` if the same id was
/// already registered with a different channel kind.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_register_send(type_id: u64, channel: u8) -> u32 {
    let Some(channel) = FfiChannelKind::from_u8(channel) else {
        return status_invalid("invalid channel kind");
    };
    match with_net(|net| {
        net.register_raw_send(MessageTypeId(type_id), channel.into())
            .map_err(map_net_error)
    }) {
        Ok(()) => status_ok(),
        Err(c) => c,
    }
}

/// Declare that the local app receives messages with the given
/// `MessageTypeId` on the given channel kind. Idempotent; safe to call
/// repeatedly. The receive path is materialised lazily — frames received
/// before this call are dropped with a warning.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_register_recv(type_id: u64, channel: u8) -> u32 {
    let Some(channel) = FfiChannelKind::from_u8(channel) else {
        return status_invalid("invalid channel kind");
    };
    match with_net(|net| {
        net.register_raw_wire(MessageTypeId(type_id), channel.into())
            .map_err(map_net_error)?;
        if net.has_raw_inbox(MessageTypeId(type_id)) {
            return Ok(());
        }
        net.register_raw_recv(MessageTypeId(type_id), channel.into())
            .map(|_queue| ())
            .map_err(map_net_error)
    }) {
        Ok(()) => status_ok(),
        Err(c) => c,
    }
}

/// Send a pre-encoded payload of the given `MessageTypeId` on `channel`
/// to `conn`. The payload is the body the receiver's postcard decoder
/// will see; framing happens inside Rust. Returns
/// `net_status::Backpressure` when the outbound queue is full.
///
/// # Safety
///
/// `bytes_len` is a non-negative byte count. When it is positive, `bytes_ptr`
/// must be non-null, aligned for `u8`, and address that many initialized bytes
/// available for shared read access without mutation for this call. When it is
/// zero, `bytes_ptr` is ignored and may be null. The pointer is not retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_send_bytes(
    conn: u64,
    type_id: u64,
    channel: u8,
    bytes_ptr: *const u8,
    bytes_len: i32,
) -> u32 {
    let Some(channel) = FfiChannelKind::from_u8(channel) else {
        return status_invalid("invalid channel kind");
    };
    if bytes_len < 0 {
        return status_invalid("bytes_len is negative");
    }
    if bytes_len as usize > crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES {
        return map_net_error(NetError::FrameTooLarge(bytes_len as usize));
    }
    let payload: &[u8] = if bytes_len == 0 {
        &[]
    } else if bytes_ptr.is_null() {
        return status_invalid("bytes_ptr is null but bytes_len > 0");
    } else {
        // SAFETY: The managed input range remains readable for this call; the
        // checks above enforce a non-negative length and a non-null pointer
        // when the range is non-empty.
        unsafe { slice_arg(bytes_ptr, bytes_len as usize) }
    };
    match with_net(|net| {
        net.send_raw(
            ConnectionId(conn),
            MessageTypeId(type_id),
            channel.into(),
            payload,
        )
        .map_err(map_net_error)
    }) {
        Ok(()) => status_ok(),
        Err(c) => c,
    }
}

/// Broadcast variant of [`acacia_net_send_bytes`]. Returns `Ok` even if
/// no connections are currently live (the message is silently dropped
/// by the driver loop).
///
/// # Safety
///
/// Same as [`acacia_net_send_bytes`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_broadcast_bytes(
    type_id: u64,
    channel: u8,
    bytes_ptr: *const u8,
    bytes_len: i32,
) -> u32 {
    let Some(channel) = FfiChannelKind::from_u8(channel) else {
        return status_invalid("invalid channel kind");
    };
    if bytes_len < 0 {
        return status_invalid("bytes_len is negative");
    }
    if bytes_len as usize > crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES {
        return map_net_error(NetError::FrameTooLarge(bytes_len as usize));
    }
    let payload: &[u8] = if bytes_len == 0 {
        &[]
    } else if bytes_ptr.is_null() {
        return status_invalid("bytes_ptr is null but bytes_len > 0");
    } else {
        // SAFETY: The managed input range remains readable for this call; the
        // checks above enforce a non-negative length and a non-null pointer
        // when the range is non-empty.
        unsafe { slice_arg(bytes_ptr, bytes_len as usize) }
    };
    match with_net(|net| {
        net.broadcast_raw(MessageTypeId(type_id), channel.into(), payload)
            .map_err(map_net_error)
    }) {
        Ok(()) => status_ok(),
        Err(c) => c,
    }
}

/// Drain the raw inbox for `type_id` into the caller-provided buffer.
///
/// On success writes up to `capacity` `FfiRawIncoming` records into
/// `out_records` and up to `payload_capacity` bytes into `payload_buf`.
/// Records reference their payload via `payload_offset` /
/// `payload_len` inside `payload_buf`. Writes `*out_count` and
/// `*out_payload_used` with the actual sizes consumed.
///
/// If either buffer is too small for the next record, that record is
/// **left in the queue** (the drain is partial — call again with larger
/// buffers). Returns `Ok` whether the drain is partial or complete; C#
/// inspects `*out_count` vs. the remaining inbox depth (via
/// `acacia_net_inbox_len`) to decide whether to call again.
///
/// # Safety
///
/// `capacity` is a non-negative count of [`FfiRawIncoming`] elements, and
/// `payload_capacity` is a non-negative byte count. `out_records` may be null
/// only when `capacity` is zero; otherwise it must be aligned for
/// [`FfiRawIncoming`] and exclusively writable for `capacity` records for this
/// call. `payload_buf` may be null only when `payload_capacity` is zero;
/// otherwise it must be aligned for `u8` and exclusively writable for
/// `payload_capacity` bytes for this call. Both buffers are out-only and may be
/// uninitialized.
///
/// `out_count` and `out_payload_used` must each be non-null, aligned for `i32`,
/// and exclusively writable for one `i32` for this call. They are out-only and
/// may be uninitialized. No pointer is retained after the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_inbox_drain(
    type_id: u64,
    out_records: *mut FfiRawIncoming,
    capacity: i32,
    payload_buf: *mut u8,
    payload_capacity: i32,
    out_count: *mut i32,
    out_payload_used: *mut i32,
) -> u32 {
    if out_count.is_null() || out_payload_used.is_null() {
        return status_invalid("out_count or out_payload_used is null");
    }
    if capacity < 0 || payload_capacity < 0 {
        return status_invalid("negative capacity");
    }
    if capacity > 0 && out_records.is_null() {
        return status_invalid("out_records null with non-zero capacity");
    }
    if payph_capacity_invalid(payload_buf, payload_capacity) {
        return status_invalid("payload_buf null with non-zero capacity");
    }

    // SAFETY: The managed output ranges and scalar outputs remain writable for
    // this call; the checks above enforce non-negative capacities and the
    // required non-null pointers.
    unsafe {
        match with_net(|net| {
            let queue = match net.runtime().raw_inbox_handle(MessageTypeId(type_id)) {
                Some(q) => q,
                None => {
                    // No inbox registered = no messages to drain. Set
                    // counts to zero and succeed.
                    return Ok(0u32);
                }
            };
            // Pop while we have room in both buffers.
            let mut q = queue.lock().map_err(|_| {
                set_last_error("raw inbox queue is poisoned");
                net_status::Transport
            })?;
            let mut wrote_records: i32 = 0;
            let mut wrote_payload: i32 = 0;
            while wrote_records < capacity {
                let Some(needed) = q.front_payload_len() else {
                    break;
                };
                if wrote_payload as usize + needed > payload_capacity as usize {
                    break;
                }
                let (from, channel, payload) = q.pop_front().expect("checked front");
                let record = FfiRawIncoming {
                    from: from.0,
                    channel: channel as u8,
                    _pad: [0; 3],
                    payload_offset: wrote_payload as u32,
                    payload_len: payload.len() as u32,
                    _reserved: 0,
                };
                write_out_slice(
                    out_records,
                    capacity as usize,
                    wrote_records as usize,
                    std::slice::from_ref(&record),
                );
                write_out_slice(
                    payload_buf,
                    payload_capacity as usize,
                    wrote_payload as usize,
                    &payload,
                );
                wrote_records += 1;
                wrote_payload += needed as i32;
            }
            write_out(out_count, wrote_records);
            write_out(out_payload_used, wrote_payload);
            Ok(0u32)
        }) {
            Ok(_) => status_ok(),
            Err(c) => c,
        }
    }
}

fn payph_capacity_invalid(payload_buf: *mut u8, payload_capacity: i32) -> bool {
    payload_capacity > 0 && payload_buf.is_null()
}

/// Returns the current pending-message count for the raw inbox keyed by
/// `type_id`, or 0 if no inbox is registered. Useful as a cheap
/// "should I bother allocating drain buffers?" probe.
///
/// # Safety
///
/// `out_len` must be non-null, aligned for `i32`, and exclusively writable for
/// one `i32` for this call. It is out-only: its prior contents are not read or
/// dropped, so the storage may be uninitialized. The pointer is not retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_inbox_len(type_id: u64, out_len: *mut i32) -> u32 {
    if out_len.is_null() {
        return status_invalid("out_len is null");
    }
    match with_net(|net| {
        let Some(queue) = net.runtime().raw_inbox_handle(MessageTypeId(type_id)) else {
            return Ok(0);
        };
        let len = queue
            .lock()
            .map_err(|_| {
                set_last_error("raw inbox queue is poisoned");
                net_status::Transport
            })?
            .len();
        Ok(len as i32)
    }) {
        Ok(n) => {
            // SAFETY: The managed scalar output remains writable for this call;
            // the check above enforces that it is non-null.
            unsafe { write_out(out_len, n) };
            status_ok()
        }
        Err(c) => c,
    }
}

/// Returns the byte length required to drain the next raw inbox record for
/// `type_id`, or 0 when the inbox is empty or not registered. Callers can use
/// this before [`acacia_net_inbox_drain`] to size the shared payload buffer
/// without removing the record.
///
/// # Safety
///
/// `out_len` must be non-null, aligned for `i32`, and exclusively writable for
/// one `i32` for this call. It is out-only: its prior contents are not read or
/// dropped, so the storage may be uninitialized. The pointer is not retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_inbox_next_payload_len(type_id: u64, out_len: *mut i32) -> u32 {
    if out_len.is_null() {
        return status_invalid("out_len is null");
    }
    match with_net(|net| {
        let Some(queue) = net.runtime().raw_inbox_handle(MessageTypeId(type_id)) else {
            return Ok(0);
        };
        let len = queue
            .lock()
            .map_err(|_| {
                set_last_error("raw inbox queue is poisoned");
                net_status::Transport
            })?
            .front_payload_len()
            .unwrap_or(0);
        Ok(len as i32)
    }) {
        Ok(n) => {
            // SAFETY: The managed scalar output remains writable for this call;
            // the check above enforces that it is non-null.
            unsafe { write_out(out_len, n) };
            status_ok()
        }
        Err(c) => c,
    }
}

// ---------------------------------------------------------------------------
// Lifecycle event polling
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Module-specific FFI entry points
// ---------------------------------------------------------------------------
//
// `acacia_net_rpc_send` is fully wired for `Single` and `All` targets
// (W9 C-B1). `Owner` / `Others` are not valid FFI targets; managed code
// resolves those forms to `Single` or `All` before crossing the C ABI.

/// Forward an RPC payload to one or more peers.
///
/// `target_kind` encodes the `RpcTarget` discriminant emitted by the C#
/// source generator:
/// - `0` (Single): send to `target_conn` only.
/// - `1` (All): broadcast to every connected peer.
/// - `2` (Owner): invalid at this ABI boundary. The source generator must
///   pre-resolve `Owner` to a `ClientId` and call with `target_kind = 0`
///   (`Single`).
/// - `3` (Others): invalid at this ABI boundary. The source generator must
///   broadcast through `target_kind = 1` after applying any managed-side
///   filtering, or send one `Single` call per recipient.
///
/// Channel kind is always `ReliableOrdered` for RPCs (consistent with
/// the W6 spec: RPCs are reliable + ordered relative to other RPCs on
/// the same wire id). If the caller needs a different kind they should
/// use `acacia_net_send_bytes` directly.
///
/// # Safety
///
/// `bytes_len` is a non-negative byte count. When it is positive, `bytes_ptr`
/// must be non-null, aligned for `u8`, and address that many initialized bytes
/// available for shared read access without mutation for this call. When it is
/// zero, `bytes_ptr` is ignored and may be null. The pointer is not retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_rpc_send(
    type_id: u64,
    target_kind: u8,
    target_conn: u64,
    bytes_ptr: *const u8,
    bytes_len: i32,
) -> u32 {
    if bytes_len < 0 {
        return status_invalid("bytes_len is negative");
    }
    if bytes_len as usize > crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES {
        return map_net_error(NetError::FrameTooLarge(bytes_len as usize));
    }
    let payload: &[u8] = if bytes_len == 0 {
        &[]
    } else if bytes_ptr.is_null() {
        return status_invalid("bytes_ptr is null but bytes_len > 0");
    } else {
        // SAFETY: The managed input range remains readable for this call; the
        // checks above enforce a non-negative length and a non-null pointer
        // when the range is non-empty.
        unsafe { slice_arg(bytes_ptr, bytes_len as usize) }
    };
    // RPCs always use ReliableOrdered. The C# generator that calls this
    // assumes RPCs preserve issue order; see `RpcTarget` in
    // `dotnet/Acacia/Engine/NetworkingAttributes.cs` and the wire
    // expectations documented in W6.
    let channel = ChannelKind::ReliableOrdered;
    let type_id = MessageTypeId(type_id);

    match target_kind {
        0 /* Single */ => {
            match with_net(|net| {
                net.send_raw(ConnectionId(target_conn), type_id, channel, payload)
                    .map_err(map_net_error)
            }) {
                Ok(()) => status_ok(),
                Err(c) => c,
            }
        }
        1 /* All */ => {
            match with_net(|net| {
                net.broadcast_raw(type_id, channel, payload)
                    .map_err(map_net_error)
            }) {
                Ok(()) => status_ok(),
                Err(c) => c,
            }
        }
        2 /* Owner */ | 3 /* Others */ => status_invalid(
            "acacia_net_rpc_send: Owner/Others targets must be resolved to Single or All before FFI",
        ),
        _ => status_invalid("invalid target_kind (expected 0=Single, 1=All, 2=Owner, 3=Others)"),
    }
}

// ---------------------------------------------------------------------------
// Internal accessor: runtime handle on NetworkSession
// ---------------------------------------------------------------------------
//
// The FFI inbox-drain path needs the runtime's raw-inbox map. We add a
// pub(crate) accessor on `NetworkSession` rather than exposing `NetRuntimeHandle`
// from the public API.
impl NetworkSession {
    pub(crate) fn runtime(&self) -> &crate::core::runtime::NetRuntimeHandle {
        &self.runtime
    }
}
