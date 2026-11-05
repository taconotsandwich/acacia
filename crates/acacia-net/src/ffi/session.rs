use acacia_scripting_core::error_buffer::set_last_error;

use crate::core::net::ConnectionId;

use super::common::{
    map_net_error, status_invalid, status_ok, with_net, write_out, write_out_slice,
};
use super::{
    net_status, FfiAuthenticatedIdentity, FfiNetStats, FfiSessionRole, FfiSessionState,
    FfiSessionStatus,
};

/// Stop the active endpoint and wait up to one second for socket teardown.
/// On success the same world session can be restarted immediately.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_stop() -> u32 {
    match with_net(|net| {
        net.stop_and_wait(std::time::Duration::from_secs(1))
            .map_err(map_net_error)
    }) {
        Ok(()) => status_ok(),
        Err(code) => code,
    }
}

/// Copy the current role/state/generation and generation-scoped lifecycle
/// queue overflow counters into `out_status`.
///
/// # Safety
///
/// `out_status` must be non-null, aligned for [`FfiSessionStatus`], and
/// exclusively writable for one status record for this call. It is out-only:
/// its prior contents are not read or dropped, so the storage may be
/// uninitialized. The pointer is not retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_session_status(out_status: *mut FfiSessionStatus) -> u32 {
    if out_status.is_null() {
        return status_invalid("out_status is null");
    }
    match with_net(|net| {
        let status = net.status();
        let (engine_events_dropped, ffi_events_dropped) = net.event_drop_counts();
        Ok(FfiSessionStatus {
            role: FfiSessionRole::from(status.role) as u8,
            state: FfiSessionState::from(status.state) as u8,
            _pad0: [0; 6],
            generation: status.generation.0,
            engine_events_dropped,
            ffi_events_dropped,
        })
    }) {
        Ok(status) => {
            // SAFETY: The null check above enforces that `out_status` is
            // non-null. The managed caller guarantees it is aligned and
            // writable for one `FfiSessionStatus` without concurrent access for
            // this call. The storage need not be initialized because `write_out`
            // does not read or drop it.
            unsafe { write_out(out_status, status) };
            status_ok()
        }
        Err(code) => code,
    }
}

/// Copy the current runtime network counters into `out_stats`.
///
/// # Safety
///
/// `out_stats` must be non-null, aligned for [`FfiNetStats`], and exclusively
/// writable for one stats record for this call. It is out-only: its prior
/// contents are not read or dropped, so the storage may be uninitialized. The
/// pointer is not retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_session_stats(out_stats: *mut FfiNetStats) -> u32 {
    if out_stats.is_null() {
        return status_invalid("out_stats is null");
    }
    match with_net(|net| Ok(FfiNetStats::from(net.stats()))) {
        Ok(stats) => {
            // SAFETY: The null check above enforces that `out_stats` is
            // non-null. The managed caller guarantees it is aligned and
            // writable for one `FfiNetStats` without concurrent access for
            // this call. The storage need not be initialized because
            // `write_out` does not read or drop it.
            unsafe { write_out(out_stats, stats) };
            status_ok()
        }
        Err(code) => code,
    }
}

/// Copy the authenticated ACJT principal bound to a public engine connection
/// id. The fixed-size record keeps claims bounded and makes the snapshot
/// atomic from managed code's perspective.
///
/// # Safety
///
/// `out_identity` must be non-null, aligned for [`FfiAuthenticatedIdentity`],
/// and exclusively writable for one identity record for this call. It is
/// out-only: its prior contents are not read or dropped, so the storage may be
/// uninitialized. The pointer is not retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_authenticated_identity_v1(
    conn: u64,
    out_identity: *mut FfiAuthenticatedIdentity,
) -> u32 {
    if conn == 0 || out_identity.is_null() {
        return status_invalid("connection is zero or out_identity is null");
    }
    let identity = match with_net(|net| {
        net.authenticated_identity(ConnectionId(conn))
            .and_then(|client| client.join_ticket)
            .ok_or_else(|| {
                set_last_error("connection has no authenticated join-ticket identity");
                net_status::NotConnected
            })
    }) {
        Ok(identity) => identity,
        Err(code) => return code,
    };
    if identity.claims.len() > crate::core::join_ticket::MAX_JOIN_TICKET_CLAIMS_BYTES {
        return status_invalid("authenticated join-ticket claims exceed the ABI capacity");
    }
    let mut snapshot = FfiAuthenticatedIdentity {
        subject: identity.subject,
        issued_at: identity.issued_at,
        expires_at: identity.expires_at,
        claims_len: identity.claims.len() as u16,
        ..FfiAuthenticatedIdentity::default()
    };
    snapshot.claims[..identity.claims.len()].copy_from_slice(&identity.claims);
    // SAFETY: The null check above enforces that `out_identity` is non-null. The
    // managed caller guarantees it is aligned and writable for one
    // `FfiAuthenticatedIdentity` without concurrent access for this call. The
    // storage need not be initialized because `write_out` does not read or drop
    // it.
    unsafe { write_out(out_identity, snapshot) };
    status_ok()
}

/// Close a connection. `NetEvent::Disconnected` follows.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_disconnect(conn: u64) -> u32 {
    match with_net(|net| net.disconnect(ConnectionId(conn)).map_err(map_net_error)) {
        Ok(()) => status_ok(),
        Err(c) => c,
    }
}

/// Copy the current list of connected `ConnectionId`s into the caller's
/// buffer. If `buf` is null or `buf_capacity` is too small, writes
/// `*out_count = <required>` and returns `Ok` without copying. Otherwise
/// writes the ids and `*out_count = <copied>`.
///
/// # Safety
///
/// `out_count` must be non-null, aligned for `i32`, and exclusively writable
/// for one `i32` for this call. It is out-only and may be uninitialized.
///
/// `buf_capacity` must be a non-negative count of `u64` elements. `buf` may be
/// null. When it is non-null, it must be aligned for `u64` and exclusively
/// writable for `buf_capacity` elements for this call; the elements are
/// out-only and may be uninitialized. A null buffer, or a non-null buffer whose
/// capacity is smaller than the returned connection count, is not accessed.
/// Neither pointer is retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_connections(
    buf: *mut u64,
    buf_capacity: i32,
    out_count: *mut i32,
) -> u32 {
    if out_count.is_null() {
        return status_invalid("out_count is null");
    }
    match with_net(|net| {
        let conns = net.connections();
        Ok(conns)
    }) {
        Ok(conns) => {
            // SAFETY: The null check above enforces that `out_count` is non-null.
            // The managed caller guarantees it is aligned and writable for one
            // `i32` without concurrent access for this call; it need not be
            // initialized. When `buf` is non-null and `buf_capacity` is at least
            // the returned connection count, the caller also guarantees `buf`
            // is aligned and exclusively writable for `buf_capacity` `u64`
            // elements for the call. A null or insufficient buffer is not
            // accessed.
            unsafe {
                write_out(out_count, conns.len() as i32);
                if buf.is_null() || buf_capacity < conns.len() as i32 {
                    return status_ok();
                }
                for (i, conn) in conns.iter().enumerate() {
                    write_out_slice(buf, conns.len(), i, &[conn.0]);
                }
            }
            status_ok()
        }
        Err(c) => c,
    }
}

// ---------------------------------------------------------------------------
// Message registration + raw-bytes send/recv
// ---------------------------------------------------------------------------

/// Read the server-issued identity for this client in the authority's
/// connection-id namespace.
///
/// Semantics:
/// - On a **server** (i.e. `NetworkSession::listen` has been called on this app),
///   the local app does not have a peer connection that refers back to
///   itself; this returns `0` (`ClientId::None` on the C# side). The C#
///   bridge treats `0` as "I am the server" and gates
///   `NetworkIdentity.IsOwner` accordingly.
/// - On a **client**, this returns the identity allocated by the accepting
///   server and delivered over Acacia's reliable internal control lane. It is
///   deliberately not the client's endpoint-local upstream connection handle.
/// - Before that assignment arrives, and after disconnect/stop, this returns
///   `0`. Callers should retry on a later tick.
///
/// # Safety
///
/// `out_conn` must be non-null, aligned for `u64`, and exclusively writable for
/// one `u64` for this call. It is out-only: its prior contents are not read or
/// dropped, so the storage may be uninitialized. The pointer is not retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_local_client_id(out_conn: *mut u64) -> u32 {
    if out_conn.is_null() {
        return status_invalid("out_conn is null");
    }
    match with_net(|net| {
        if net.is_server() {
            // Server: no peer link to ourselves; the sentinel is 0
            // (ClientId::None on the C# side).
            return Ok(0u64);
        }
        Ok(net.authoritative_client_id().map(|id| id.0).unwrap_or(0))
    }) {
        Ok(raw) => {
            // SAFETY: The null check above enforces that `out_conn` is non-null.
            // The managed caller guarantees it is aligned and writable for one
            // `u64` without concurrent access for this call. The storage need
            // not be initialized because `write_out` does not read or drop it.
            unsafe { write_out(out_conn, raw) };
            status_ok()
        }
        Err(c) => c,
    }
}
