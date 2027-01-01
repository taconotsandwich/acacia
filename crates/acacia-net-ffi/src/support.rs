use acacia_ffi_abi::ArgError;
use acacia_net::core::error::NetError;
#[cfg(any(feature = "quic", feature = "websocket"))]
use acacia_net::core::net::publish_net_event_to_queue;
use acacia_net::core::net::{ConnectionId, NetSession};
use acacia_net::replication::{ReplicationBridgeError, ReplicationBridgeSession};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::read_world as with_world;

use super::net_status;

/// Map a `NetError` to a `u32` status code, and leave in the thread-local
/// error buffer the detail the variant carries, or the error's text when it
/// carries none. The status names the variant, so the detail is not prefixed.
pub(super) fn map_net_error(err: NetError) -> u32 {
    let text = err.to_string();
    let (code, detail) = match err {
        NetError::IO(detail) => (net_status::IO, detail),
        NetError::Codec(detail) => (net_status::Codec, detail),
        NetError::Backpressure => (net_status::Backpressure, text),
        NetError::NotConnected => (net_status::NotConnected, text),
        NetError::Conflict => (net_status::Conflict, text),
        NetError::AuthRejected(detail) => (net_status::AuthRejected, detail),
        NetError::FrameTooLarge(_) => (net_status::FrameTooLarge, text),
        NetError::Transport(detail) => (net_status::Transport, detail),
        _ => (net_status::Transport, text),
    };
    set_last_error(&detail);
    code
}

/// Convenience: convert `StatusCode` to the same `u32` namespace.
pub(super) fn status_ok() -> u32 {
    StatusCode::Ok as u32
}

pub(super) fn status_invalid(msg: &str) -> u32 {
    set_last_error(msg);
    StatusCode::InvalidArgument as u32
}

/// Reports a rejected pointer argument in the net status width.
pub(super) fn bad_arg(arg: &'static str, err: ArgError) -> u32 {
    report(arg, err) as u32
}

pub(super) fn reject_managed_play_service_start() -> Option<u32> {
    if acacia_scripting_core::dispatch::managed_play_service_starts_blocked() {
        set_last_error("network service starts are blocked during managed play administration");
        Some(net_status::Conflict)
    } else {
        None
    }
}

/// Internal: run a closure with an immutable borrow on `NetSession`. Returns
/// `net_status::NetMissing` if the resource is absent and
/// `net_status::WorldUnavailable` if the world pointer is not set.
pub(super) fn with_net<R>(f: impl FnOnce(&NetSession) -> Result<R, u32>) -> Result<R, u32> {
    match with_world(|world| world.get_resource::<NetSession>().map(|session| f(&session))) {
        Some(Some(Ok(r))) => Ok(r),
        Some(Some(Err(code))) => Err(code),
        Some(None) => {
            set_last_error("NetSession resource not installed on World (call NetPlugin::build first)");
            Err(net_status::NetMissing)
        }
        None => {
            set_last_error("world pointer not set on current thread, or borrow contended");
            Err(net_status::WorldUnavailable)
        }
    }
}

pub(super) fn with_replication_bridge<R>(
    f: impl FnOnce(&ReplicationBridgeSession) -> Result<R, u32>,
) -> Result<R, u32> {
    match with_world(|world| {
        world
            .get_resource::<ReplicationBridgeSession>()
            .map(|session| f(&session))
    }) {
        Some(Some(Ok(result))) => Ok(result),
        Some(Some(Err(code))) => Err(code),
        Some(None) => {
            set_last_error("replication bridge resource is not installed on World");
            Err(net_status::NetMissing)
        }
        None => {
            set_last_error("world pointer not set on current thread, or borrow contended");
            Err(net_status::WorldUnavailable)
        }
    }
}

pub(super) fn map_replication_bridge_error(error: ReplicationBridgeError) -> u32 {
    let code = match error {
        ReplicationBridgeError::Offline | ReplicationBridgeError::UnknownPeer => net_status::NotConnected,
        ReplicationBridgeError::PeerCapacity
        | ReplicationBridgeError::QueueCapacity
        | ReplicationBridgeError::ByteCapacity
        | ReplicationBridgeError::PeerQueueCapacity
        | ReplicationBridgeError::PeerByteCapacity
        | ReplicationBridgeError::DisconnectCapacity
        | ReplicationBridgeError::LeaseActive
        | ReplicationBridgeError::DisconnectLeaseActive => net_status::Backpressure,
        ReplicationBridgeError::PayloadTooLarge => net_status::FrameTooLarge,
        ReplicationBridgeError::InvalidClientIdentity
        | ReplicationBridgeError::StaleGeneration
        | ReplicationBridgeError::DisconnectPending
        | ReplicationBridgeError::LeaseMismatch
        | ReplicationBridgeError::DisconnectLeaseMismatch
        | ReplicationBridgeError::LeaseExhausted => net_status::Conflict,
        ReplicationBridgeError::BufferTooSmall => StatusCode::InvalidArgument as u32,
    };
    set_last_error(&error.to_string());
    code
}

pub(super) fn push_replication_bridge_inbound(
    bridge: &ReplicationBridgeSession,
    peer: ConnectionId,
    payload: &[u8],
) -> Result<(), u32> {
    match bridge.push_inbound(peer, payload) {
        Ok(()) => Ok(()),
        Err(ReplicationBridgeError::PeerQueueCapacity | ReplicationBridgeError::PeerByteCapacity) => {
            match bridge.request_disconnect(peer) {
                Ok(_) | Err(ReplicationBridgeError::UnknownPeer) => Ok(()),
                Err(error) => Err(map_replication_bridge_error(error)),
            }
        }
        Err(error) => Err(map_replication_bridge_error(error)),
    }
}

// ---------------------------------------------------------------------------
// Lifecycle (none): no `acacia_net_init`/`drop` here.
// ---------------------------------------------------------------------------
//
// The engine's existing convention is "the App / World owns the lifecycle".
// `NetSession` is added to the world by `NetPlugin::build`. C# never directly
// owns a `NetSession*` handle; it just accesses `NetSession` through the world-pointer
// machinery (`acacia_scripting_core::ffi::world_ptr`). Every export
// resolves `NetSession` via `with_net`.
//
// Threading model: every export is `Send + Sync`-safe inside the
// world-borrow window. The world-pointer guard already serialises
// reentrant FFI on the current thread; `NetSession` itself uses internal
// `Arc<Mutex<>>`s so cross-thread access (background driver thread vs
// engine thread) is sound.

#[cfg(any(feature = "quic", feature = "websocket"))]
pub(super) fn flush_net_events_to_engine_queue() -> Result<(), u32> {
    let events = match with_world(|world| {
        world
            .get_resource::<NetSession>()
            .map(|net| acacia_net::engine::drain_events(&net))
    }) {
        Some(Some(events)) => events,
        Some(None) => return Err(net_status::NetMissing),
        None => return Err(net_status::WorldUnavailable),
    };
    if events.is_empty() {
        return Ok(());
    }
    let _ =
        acacia_scripting_core::ffi::access::write_resource_optional::<acacia_events::EngineEventQueue, _>(|queue| {
            for event in &events {
                publish_net_event_to_queue(queue, event);
            }
        });
    Ok(())
}

#[cfg(test)]
#[path = "tests/support/mod.rs"]
mod tests;
