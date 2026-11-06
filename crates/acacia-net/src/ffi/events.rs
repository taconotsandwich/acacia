use std::net::SocketAddr;

use crate::core::error::DisconnectReason;
use crate::core::net::NetEvent;

use super::common::{status_invalid, status_ok, with_net, write_out, write_out_slice};
use super::{FFI_NET_EVENT_DETAIL_CAPACITY, FfiDisconnectReason, FfiNetEvent, FfiNetEventKind};

/// Drain queued net events into a caller-provided buffer, writing the number
/// of events copied to `out_count` and returning a status code.
///
/// # Safety
///
/// `out_count` must be non-null, aligned for `i32`, and exclusively writable
/// for one `i32` for this call. It is out-only, so its storage may be
/// uninitialized.
///
/// `capacity` is a non-negative element count. `out_events` may be null only
/// when `capacity` is zero. For a positive capacity, it must be aligned for
/// [`FfiNetEvent`] and exclusively writable for `capacity` records for this
/// call. The records are out-only and may be uninitialized. No pointer is
/// retained after the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_drain_events(
    out_events: *mut FfiNetEvent,
    capacity: i32,
    out_count: *mut i32,
) -> u32 {
    if out_count.is_null() {
        return status_invalid("out_count is null");
    }
    if capacity < 0 {
        return status_invalid("negative capacity");
    }
    if capacity > 0 && out_events.is_null() {
        return status_invalid("out_events null with non-zero capacity");
    }
    match with_net(|net| Ok(net.runtime().drain_ffi_events(capacity as usize))) {
        Ok(events) => {
            let n = events.len() as i32;
            // SAFETY: The checks above enforce a non-null `out_count`, a
            // non-negative element capacity, and a non-null `out_events` when
            // that capacity is positive. The managed caller guarantees
            // `out_count` is aligned and writable for one `i32` without
            // concurrent access for this call. For a positive capacity,
            // `out_events` is aligned and exclusively writable for `capacity`
            // `FfiNetEvent` elements for the call. Neither output needs to be
            // initialized because the write helpers do not read or drop them.
            unsafe {
                for (i, ev) in events.iter().enumerate() {
                    let record = encode_event(ev);
                    write_out_slice(
                        out_events,
                        capacity as usize,
                        i,
                        std::slice::from_ref(&record),
                    );
                }
                write_out(out_count, n);
            }
            status_ok()
        }
        Err(code) => code,
    }
}

pub(super) fn encode_event(ev: &NetEvent) -> FfiNetEvent {
    let mut out = FfiNetEvent::default();
    match ev {
        NetEvent::Connected { conn, addr } => {
            out.kind = FfiNetEventKind::Connected as u8;
            out.has_conn = 1;
            out.conn = conn.0;
            encode_addr(addr, &mut out.addr_v6, &mut out.addr_port);
        }
        NetEvent::Disconnected { conn, reason } => {
            out.kind = FfiNetEventKind::Disconnected as u8;
            out.has_conn = 1;
            out.conn = conn.0;
            out.disconnect_reason = FfiDisconnectReason::from(reason) as u8;
            if let Some(ctx) = disconnect_ctx(reason) {
                encode_event_detail(&mut out, ctx);
            }
        }
        NetEvent::Error { conn, error } => {
            out.kind = FfiNetEventKind::Error as u8;
            if let Some(c) = conn {
                out.has_conn = 1;
                out.conn = c.0;
            }
            encode_event_detail(&mut out, error);
        }
    }
    out
}

fn encode_event_detail(out: &mut FfiNetEvent, detail: &str) {
    let mut len = detail.len().min(FFI_NET_EVENT_DETAIL_CAPACITY);
    while !detail.is_char_boundary(len) {
        len -= 1;
    }
    out.detail[..len].copy_from_slice(&detail.as_bytes()[..len]);
    out.detail_len = len as u16;
    out.detail_truncated = u8::from(len < detail.len());
}

fn disconnect_ctx(reason: &DisconnectReason) -> Option<&str> {
    match reason {
        DisconnectReason::LocalClose | DisconnectReason::RemoteClose => None,
        DisconnectReason::Lost(s) | DisconnectReason::AuthRejected(s) => Some(s.as_str()),
    }
}

fn encode_addr(addr: &SocketAddr, out: &mut [u8; 16], port: &mut u16) {
    *port = addr.port();
    match addr {
        SocketAddr::V4(v4) => {
            // IPv4-mapped IPv6: ::ffff:a.b.c.d
            out[10] = 0xff;
            out[11] = 0xff;
            let octets = v4.ip().octets();
            out[12] = octets[0];
            out[13] = octets[1];
            out[14] = octets[2];
            out[15] = octets[3];
        }
        SocketAddr::V6(v6) => {
            out.copy_from_slice(&v6.ip().octets());
        }
    }
}
