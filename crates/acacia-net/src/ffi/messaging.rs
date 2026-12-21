use acacia_ffi_abi::{self as abi, ArgError, Len, Out};
use acacia_scripting_core::error_buffer::set_last_error;

use crate::core::channel::ChannelKind;
use crate::core::error::NetError;
use crate::core::message::MessageTypeId;
use crate::core::net::{ConnectionId, NetSession};

use super::support::{bad_arg, map_net_error, status_invalid, status_ok, with_net};
use super::{FfiChannelKind, FfiRawIncoming, net_status};

/// The byte count of an application payload.
///
/// It runs before the payload pointer is read, so a non-negative length above
/// the payload cap is `FrameTooLarge` whatever the pointer is.
fn payload_len(len: i32) -> Result<usize, u32> {
    let len = len.to_usize().map_err(|err| bad_arg("bytes_len", err))?;
    if len > crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES {
        return Err(map_net_error(NetError::FrameTooLarge(len)));
    }
    Ok(len)
}

/// Declare that the local app sends messages with the given
/// `MessageTypeId` on the given channel kind. Idempotent; safe to call
/// repeatedly. Returns `net_status::Conflict` if the same id was
/// already registered with a different channel kind.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_register_send(type_id: u64, channel: u8) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            let Some(channel) = FfiChannelKind::from_u8(channel) else {
                return status_invalid("invalid channel kind");
            };
            match with_net(|net| {
                net.register_raw_send(MessageTypeId::from_raw_unchecked(type_id), channel.into_channel_kind())
                    .map_err(map_net_error)
            }) {
                Ok(()) => status_ok(),
                Err(c) => c,
            }
        },
    )
}

/// Declare that the local app receives messages with the given
/// `MessageTypeId` on the given channel kind. Idempotent; safe to call
/// repeatedly. The receive path is materialised lazily — frames received
/// before this call are dropped with a warning.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_register_recv(type_id: u64, channel: u8) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            let Some(channel) = FfiChannelKind::from_u8(channel) else {
                return status_invalid("invalid channel kind");
            };
            match with_net(|net| {
                net.register_raw_wire(MessageTypeId::from_raw_unchecked(type_id), channel.into_channel_kind())
                    .map_err(map_net_error)?;
                if net.has_raw_inbox(MessageTypeId::from_raw_unchecked(type_id)) {
                    return Ok(());
                }
                net.register_raw_recv(MessageTypeId::from_raw_unchecked(type_id), channel.into_channel_kind())
                    .map(|_queue| ())
                    .map_err(map_net_error)
            }) {
                Ok(()) => status_ok(),
                Err(c) => c,
            }
        },
    )
}

/// Compute the `MessageTypeId` for a given UTF-8 type path. C# uses this
/// at startup to pre-compute the wire ids that the source generator
/// embedded as constants. The same hash is also returned by Rust's
/// `<T as NetMessage>::type_id`.
///
/// `path_ptr/path_len` is the type name, e.g. the C# canonical name
/// `"MyGame.Combat.RequestFire"`. The hash is
/// [`MessageTypeId::from_type_name`], the same xxh64 the C# source generator
/// applies to canonical type names.
///
/// # Safety
///
/// `path_ptr` must be non-null, even when `path_len` is zero, and point to
/// `path_len` initialized bytes that stay unmutated for this call. The input
/// is not retained.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_message_type_id_from_path(
    path_ptr: *const u8,
    path_len: i32,
    out_id: Out<'_, u64>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if path_ptr.is_null() {
                return bad_arg("path_ptr", ArgError::Null { len: None });
            }
            if out_id.is_null() {
                return bad_arg("out_id", ArgError::Null { len: None });
            }
            let len = match path_len.to_usize() {
                Ok(len) => len,
                Err(err) => return bad_arg("path_len", err),
            };
            // W10 M7: cap the path at a sane upper bound (4096 bytes -- well
            // above the longest plausible fully-qualified .NET type name) so
            // an attacker-controlled `path_len` can't force the hasher to
            // walk multi-gigabyte slices of process memory.
            const MAX_PATH_LEN: usize = 4096;
            if len > MAX_PATH_LEN {
                return status_invalid("path_len exceeds 4096-byte cap");
            }
            // SAFETY: C# passes `path_ptr` as a UTF-8 byte array of `path_len` bytes
            // that stays unmutated during the call.
            let path = match unsafe { abi::utf8(path_ptr, len) } {
                Ok(path) => path,
                Err(err) => return bad_arg("path", err),
            };
            // The whole name is hashed as given: a Rust caller passes
            // `module_path!() + "::" + type_name`, a C# caller its canonical name.
            let id = MessageTypeId::from_type_name(path);
            out_id.write(id.value());
            status_ok()
        },
    )
}

/// Send a pre-encoded payload of the given `MessageTypeId` on `channel`
/// to `conn`. The payload is the body the receiver's postcard decoder
/// will see; framing happens inside Rust. Returns
/// `net_status::Backpressure` when the outbound queue is full.
///
/// # Safety
///
/// When `bytes_len` is above zero, `bytes_ptr` must point to that many
/// initialized bytes that stay unmutated for this call. A zero `bytes_len`
/// ignores `bytes_ptr`. The pointer is not retained.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_send_bytes(
    conn: u64,
    type_id: u64,
    channel: u8,
    bytes_ptr: *const u8,
    bytes_len: i32,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            let Some(channel) = FfiChannelKind::from_u8(channel) else {
                return status_invalid("invalid channel kind");
            };
            let len = match payload_len(bytes_len) {
                Ok(len) => len,
                Err(code) => return code,
            };
            // SAFETY: C# passes `bytes_ptr` as a payload byte array of `bytes_len`
            // bytes that stays unmutated during the call.
            let payload = match unsafe { abi::slice(bytes_ptr, len) } {
                Ok(payload) => payload,
                Err(err) => return bad_arg("bytes_ptr", err),
            };
            match with_net(|net| {
                net.send_raw(
                    ConnectionId(conn),
                    MessageTypeId::from_raw_unchecked(type_id),
                    channel.into_channel_kind(),
                    payload,
                )
                .map_err(map_net_error)
            }) {
                Ok(()) => status_ok(),
                Err(c) => c,
            }
        },
    )
}

/// Broadcast variant of [`acacia_net_send_bytes`]. Returns `Ok` even if
/// no connections are currently live (the message is silently dropped
/// by the driver loop).
///
/// # Safety
///
/// Same as [`acacia_net_send_bytes`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_broadcast_bytes(
    type_id: u64,
    channel: u8,
    bytes_ptr: *const u8,
    bytes_len: i32,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            let Some(channel) = FfiChannelKind::from_u8(channel) else {
                return status_invalid("invalid channel kind");
            };
            let len = match payload_len(bytes_len) {
                Ok(len) => len,
                Err(code) => return code,
            };
            // SAFETY: C# passes `bytes_ptr` as a payload byte array of `bytes_len`
            // bytes that stays unmutated during the call.
            let payload = match unsafe { abi::slice(bytes_ptr, len) } {
                Ok(payload) => payload,
                Err(err) => return bad_arg("bytes_ptr", err),
            };
            match with_net(|net| {
                net.broadcast_raw(
                    MessageTypeId::from_raw_unchecked(type_id),
                    channel.into_channel_kind(),
                    payload,
                )
                .map_err(map_net_error)
            }) {
                Ok(()) => status_ok(),
                Err(c) => c,
            }
        },
    )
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
/// When `capacity` is above zero, `out_records` must point to that many
/// writable [`FfiRawIncoming`] slots; when `payload_capacity` is above zero,
/// `payload_buf` must point to that many writable bytes. The slots may be
/// uninitialized, nothing else may touch them for this call, and neither
/// pointer is retained.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_inbox_drain(
    type_id: u64,
    out_records: *mut FfiRawIncoming,
    capacity: i32,
    payload_buf: *mut u8,
    payload_capacity: i32,
    out_count: Out<'_, i32>,
    out_payload_used: Out<'_, i32>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_count.is_null() {
                return bad_arg("out_count", ArgError::Null { len: None });
            }
            if out_payload_used.is_null() {
                return bad_arg("out_payload_used", ArgError::Null { len: None });
            }
            // SAFETY: C# passes `out_records` as a `RawIncoming` array of `capacity`
            // slots that nothing else touches during the call.
            let records = match unsafe { abi::out_slice(out_records, capacity) } {
                Ok(records) => records,
                Err(err) => return bad_arg("out_records", err),
            };
            // SAFETY: C# passes `payload_buf` as a byte array of `payload_capacity`
            // slots that nothing else touches during the call.
            let payload_out = match unsafe { abi::out_slice(payload_buf, payload_capacity) } {
                Ok(payload_out) => payload_out,
                Err(err) => return bad_arg("payload_buf", err),
            };

            match with_net(|net| {
                let Some(queue) = net
                    .runtime()
                    .raw_inbox_handle(MessageTypeId::from_raw_unchecked(type_id))
                else {
                    // No inbox registered means no messages to drain.
                    out_count.write(0);
                    out_payload_used.write(0);
                    return Ok(0u32);
                };
                // Pop while we have room in both buffers.
                let mut q = queue.lock().map_err(|_| {
                    set_last_error("raw inbox queue is poisoned");
                    net_status::Transport
                })?;
                let mut wrote_records = 0usize;
                let mut wrote_payload = 0usize;
                while wrote_records < records.len() {
                    let Some(needed) = q.front_payload_len() else {
                        break;
                    };
                    if wrote_payload + needed > payload_out.len() {
                        break;
                    }
                    let (from, channel, payload) = q.pop_front().expect("checked front");
                    records[wrote_records].write(FfiRawIncoming {
                        from: from.0,
                        channel: channel as u8,
                        _pad: [0; 3],
                        payload_offset: wrote_payload as u32,
                        payload_len: payload.len() as u32,
                        _reserved: 0,
                    });
                    payload_out[wrote_payload..wrote_payload + needed].write_copy_of_slice(&payload);
                    wrote_records += 1;
                    wrote_payload += needed;
                }
                out_count.write(wrote_records as i32);
                out_payload_used.write(wrote_payload as i32);
                Ok(0u32)
            }) {
                Ok(_) => status_ok(),
                Err(c) => c,
            }
        },
    )
}

/// Returns the current pending-message count for the raw inbox keyed by
/// `type_id`, or 0 if no inbox is registered. Useful as a cheap
/// "should I bother allocating drain buffers?" probe.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_inbox_len(type_id: u64, out_len: Out<'_, i32>) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_len.is_null() {
                return bad_arg("out_len", ArgError::Null { len: None });
            }
            match with_net(|net| {
                let Some(queue) = net
                    .runtime()
                    .raw_inbox_handle(MessageTypeId::from_raw_unchecked(type_id))
                else {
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
                    out_len.write(n);
                    status_ok()
                }
                Err(c) => c,
            }
        },
    )
}

/// Returns the byte length required to drain the next raw inbox record for
/// `type_id`, or 0 when the inbox is empty or not registered. Callers can use
/// this before [`acacia_net_inbox_drain`] to size the shared payload buffer
/// without removing the record.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_inbox_next_payload_len(type_id: u64, out_len: Out<'_, i32>) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_len.is_null() {
                return bad_arg("out_len", ArgError::Null { len: None });
            }
            match with_net(|net| {
                let Some(queue) = net
                    .runtime()
                    .raw_inbox_handle(MessageTypeId::from_raw_unchecked(type_id))
                else {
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
                    out_len.write(n);
                    status_ok()
                }
                Err(c) => c,
            }
        },
    )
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
///   pre-resolve `Owner` to a `ConnectionId` and call with `target_kind = 0`
///   (`Single`).
/// - `3` (Others): invalid at this ABI boundary. The source generator must
///   broadcast through `target_kind = 1` after applying any managed-side
///   filtering, or send one `Single` call per recipient.
///
/// Channel kind is always `ReliableOrdered` for RPCs (RPCs are
/// reliable + ordered relative to other RPCs on the same wire id). If the
/// caller needs a different kind they should
/// use `acacia_net_send_bytes` directly.
///
/// # Safety
///
/// When `bytes_len` is above zero, `bytes_ptr` must point to that many
/// initialized bytes that stay unmutated for this call. A zero `bytes_len`
/// ignores `bytes_ptr`. The pointer is not retained.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_rpc_send(
    type_id: u64,
    target_kind: u8,
    target_conn: u64,
    bytes_ptr: *const u8,
    bytes_len: i32,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            let len = match payload_len(bytes_len) {
                Ok(len) => len,
                Err(code) => return code,
            };
            // SAFETY: C# passes `bytes_ptr` as a payload byte array of `bytes_len`
            // bytes that stays unmutated during the call.
            let payload = match unsafe { abi::slice(bytes_ptr, len) } {
                Ok(payload) => payload,
                Err(err) => return bad_arg("bytes_ptr", err),
            };
            // RPCs always use ReliableOrdered. The C# generator that calls this
            // assumes RPCs preserve issue order; see `RpcTarget` in
            // `dotnet/Acacia/Engine/Networking/RpcTarget.cs`.
            let channel = ChannelKind::ReliableOrdered;
            let type_id = MessageTypeId::from_raw_unchecked(type_id);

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
        },
    )
}

// ---------------------------------------------------------------------------
// Internal accessor: runtime handle on NetSession
// ---------------------------------------------------------------------------
//
// The FFI inbox-drain path needs the runtime's raw-inbox map. We add a
// pub(crate) accessor on `NetSession` rather than exposing `NetRuntimeHandle`
// from the public API.
impl NetSession {
    pub(crate) fn runtime(&self) -> &crate::core::runtime::NetRuntimeHandle {
        &self.runtime
    }
}
