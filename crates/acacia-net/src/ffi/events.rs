use std::net::SocketAddr;

use acacia_scripting_core::abi::{self, ArgError, Out};

use crate::core::error::DisconnectReason;
use crate::core::net::NetEvent;

use super::support::{bad_arg, status_ok, with_net};
use super::{FFI_NET_EVENT_DETAIL_CAPACITY, FfiDisconnectReason, FfiNetEvent, FfiNetEventKind};

/// Drain queued net events into a caller-provided buffer, writing the number
/// of events copied to `out_count` and returning a status code.
///
/// # Safety
///
/// When `capacity` is above zero, `out_events` must point to that many
/// writable [`FfiNetEvent`] slots; they may be uninitialized, nothing else may
/// touch them for this call, and the pointer is not retained.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_drain_events(
    out_events: *mut FfiNetEvent,
    capacity: i32,
    out_count: Out<'_, i32>,
) -> u32 {
    if out_count.is_null() {
        return bad_arg("out_count", ArgError::Null { len: None });
    }
    // SAFETY: C# passes `out_events` as a `NetEvent` array of `capacity` slots
    // that nothing else touches during the call.
    let slots = match unsafe { abi::out_slice(out_events, capacity) } {
        Ok(slots) => slots,
        Err(err) => return bad_arg("out_events", err),
    };
    match with_net(|net| Ok(net.runtime().drain_ffi_events(slots.len()))) {
        Ok(events) => {
            for (slot, ev) in slots.iter_mut().zip(&events) {
                slot.write(encode_event(ev));
            }
            out_count.write(events.len() as i32);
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
