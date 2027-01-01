use acacia_ffi_abi::{self as abi, ArgError, Out};
use acacia_net::core::join_ticket::MAX_JOIN_TICKET_CLAIMS_BYTES;
use acacia_net::engine::{connection_id, connection_id_raw, session_status};
use acacia_scripting_core::error_buffer::set_last_error;

use std::time::{SystemTime, UNIX_EPOCH};

use super::support::{bad_arg, map_net_error, status_invalid, status_ok, with_net};
use super::{
    AUTHENTICATED_ABI, FfiAuthenticatedIdentity, FfiNetStats, FfiSessionRole, FfiSessionState, FfiSessionStatus,
    net_status,
};

/// What `acacia_net_bound_endpoints` returns when the call fails.
const BOUND_ENDPOINTS_ERROR: i32 = i32::MIN;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_authenticated_abi() -> u32 {
    acacia_ffi_abi::guard(|| AUTHENTICATED_ABI)
}

/// Stop the active endpoint and wait up to one second for socket teardown.
/// On success the same world session can be restarted immediately.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_stop() -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || match with_net(|net| {
            net.stop_and_wait(std::time::Duration::from_secs(1))
                .map_err(map_net_error)
        }) {
            Ok(()) => status_ok(),
            Err(code) => code,
        },
    )
}

/// Copy the current role/state/generation and generation-scoped lifecycle
/// queue overflow counters into `out_status`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_session_status(out_status: Out<'_, FfiSessionStatus>) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_status.is_null() {
                return bad_arg("out_status", ArgError::Null { len: None });
            }
            match with_net(|net| {
                let status = session_status(net);
                Ok(FfiSessionStatus {
                    role: FfiSessionRole::from(status.role) as u8,
                    state: FfiSessionState::from(status.state) as u8,
                    _pad0: [0; 6],
                    generation: status.generation.value(),
                    engine_events_dropped: net.engine_events_dropped(),
                })
            }) {
                Ok(status) => {
                    out_status.write(status);
                    status_ok()
                }
                Err(code) => code,
            }
        },
    )
}

/// Copy the current runtime network counters into `out_stats`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_session_stats(out_stats: Out<'_, FfiNetStats>) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_stats.is_null() {
                return bad_arg("out_stats", ArgError::Null { len: None });
            }
            match with_net(|net| Ok(FfiNetStats::from(net.stats()))) {
                Ok(stats) => {
                    out_stats.write(stats);
                    status_ok()
                }
                Err(code) => code,
            }
        },
    )
}

/// Copy the authenticated ACJT principal bound to a public engine connection
/// id. The fixed-size record keeps claims bounded and makes the snapshot
/// atomic from managed code's perspective.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_authenticated_identity(conn: u64, out_identity: Out<'_, FfiAuthenticatedIdentity>) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_identity.is_null() {
                return bad_arg("out_identity", ArgError::Null { len: None });
            }
            if conn == 0 {
                return status_invalid("connection is zero");
            }
            let identity = match with_net(|net| {
                net.authenticated_identity(connection_id(conn)).ok_or_else(|| {
                    set_last_error("connection has no authenticated join-ticket identity");
                    net_status::NotConnected
                })
            }) {
                Ok(identity) => identity,
                Err(code) => return code,
            };
            if identity.claims.len() > MAX_JOIN_TICKET_CLAIMS_BYTES {
                return status_invalid("authenticated join-ticket claims exceed the ABI capacity");
            }
            let mut snapshot = FfiAuthenticatedIdentity {
                subject: identity.subject.into_bytes(),
                issued_at: unix_seconds(identity.issued_at),
                expires_at: unix_seconds(identity.expires_at),
                claims_len: identity.claims.len() as u16,
                ..FfiAuthenticatedIdentity::default()
            };
            snapshot.claims[..identity.claims.len()].copy_from_slice(&identity.claims);
            out_identity.write(snapshot);
            status_ok()
        },
    )
}

/// The Unix time of a ticket's date, which the ticket holds in whole seconds.
fn unix_seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// Close a connection. `NetEvent::Disconnected` follows.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_disconnect(conn: u64) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || match with_net(|net| net.disconnect(connection_id(conn)).map_err(map_net_error)) {
            Ok(()) => status_ok(),
            Err(c) => c,
        },
    )
}

/// Copy the current list of connected `ConnectionId`s into the caller's
/// buffer. If `buf` is null or `buf_capacity` is too small, writes
/// `*out_count = <required>` and returns `Ok` without copying. Otherwise
/// writes the ids and `*out_count = <copied>`.
///
/// # Safety
///
/// A non-null `buf` whose `buf_capacity` is at least the returned connection
/// count must point to `buf_capacity` writable `u64` slots; they may be
/// uninitialized. A null buffer, or one whose capacity is smaller than the
/// connection count, is not accessed. The pointer is not retained.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_connections(buf: *mut u64, buf_capacity: i32, out_count: Out<'_, i32>) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_count.is_null() {
                return bad_arg("out_count", ArgError::Null { len: None });
            }
            let conns = match with_net(|net| Ok(net.connections())) {
                Ok(conns) => conns,
                Err(c) => return c,
            };
            out_count.write(conns.len() as i32);
            if buf.is_null() || buf_capacity < conns.len() as i32 {
                return status_ok();
            }
            // SAFETY: C# passes `buf` as a `ulong` array of `buf_capacity` slots that
            // nothing else touches during the call.
            let slots = match unsafe { abi::out_slice(buf, buf_capacity) } {
                Ok(slots) => slots,
                Err(err) => return bad_arg("buf", err),
            };
            for (slot, conn) in slots.iter_mut().zip(&conns) {
                slot.write(connection_id_raw(*conn));
            }
            status_ok()
        },
    )
}

/// Copy the text form of every endpoint the session listens on, in listener
/// order and separated by newlines, which no listener path can hold.
///
/// Returns the text's UTF-8 byte length, 0 when no server or host runs. If
/// `out_buf` is null or shorter than that, no bytes are written. Returns
/// `i32::MIN` with the last error set when the call itself fails.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_bound_endpoints(out_buf: *mut u8, buf_len: i32) -> i32 {
    // `guard` answers a panic with -1, which a caller reads as "no text".
    acacia_ffi_abi::guard_or(
        || BOUND_ENDPOINTS_ERROR,
        || {
            // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null
            // to query the length.
            let out = match unsafe { abi::query_out_slice(out_buf, buf_len) } {
                Ok(out) => out,
                Err(err) => {
                    bad_arg("out_buf", err);
                    return BOUND_ENDPOINTS_ERROR;
                }
            };
            with_net(|net| Ok(net.bound_endpoints())).map_or(BOUND_ENDPOINTS_ERROR, |endpoints| {
                let texts: Vec<_> = endpoints.iter().map(ToString::to_string).collect();
                abi::copy_exact(out, texts.join("\n").as_bytes()).required as i32
            })
        },
    )
}

// ---------------------------------------------------------------------------
// Message registration + raw-bytes send/recv
// ---------------------------------------------------------------------------

/// Read the server-issued identity for this client in the authority's
/// connection-id namespace.
///
/// Semantics:
/// - On a **server** (the session of this app has the server or host role),
///   the local app does not have a peer connection that refers back to
///   itself; this returns `0` (`ConnectionId::None` on the C# side). The C#
///   bridge treats `0` as "I am the server" and gates
///   `NetworkIdentity.IsOwner` accordingly.
/// - On a **client**, this returns the identity allocated by the accepting
///   server and delivered over Acacia's reliable internal control lane. It is
///   deliberately not the client's endpoint-local upstream connection handle.
/// - Before that assignment arrives, and after disconnect/stop, this returns
///   `0`. Callers should retry on a later tick.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_local_client_id(out_conn: Out<'_, u64>) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_conn.is_null() {
                return bad_arg("out_conn", ArgError::Null { len: None });
            }
            match with_net(|net| {
                if net.is_server() {
                    // Server: no peer link to ourselves; the sentinel is 0
                    // (ConnectionId::None on the C# side).
                    return Ok(0u64);
                }
                Ok(net.authoritative_client_id().map_or(0, connection_id_raw))
            }) {
                Ok(raw) => {
                    out_conn.write(raw);
                    status_ok()
                }
                Err(c) => c,
            }
        },
    )
}
