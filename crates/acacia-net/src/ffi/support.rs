use acacia_ffi_abi::ArgError;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::read_world as with_world;

use crate::core::error::NetError;
use crate::core::net::{ConnectionId, NetworkSession};

use super::net_status;

/// Map a `NetError` to a `u32` status code and stash its `Display` text
/// in the thread-local error buffer.
pub(super) fn map_net_error(err: NetError) -> u32 {
    let code = match &err {
        NetError::IO(_) => net_status::IO,
        NetError::Codec(_) => net_status::Codec,
        NetError::Backpressure => net_status::Backpressure,
        NetError::NotConnected => net_status::NotConnected,
        NetError::Conflict => net_status::Conflict,
        NetError::Transport(_) => net_status::Transport,
        NetError::AuthRejected(_) => net_status::AuthRejected,
        NetError::FrameTooLarge(_) => net_status::FrameTooLarge,
    };
    set_last_error(&format!("{err}"));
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

/// Internal: run a closure with an immutable borrow on `NetworkSession`. Returns
/// `net_status::NetMissing` if the resource is absent and
/// `net_status::WorldUnavailable` if the world pointer is not set.
pub(super) fn with_net<R>(f: impl FnOnce(&NetworkSession) -> Result<R, u32>) -> Result<R, u32> {
    match with_world(|world| world.get_resource::<NetworkSession>().map(|session| f(&session))) {
        Some(Some(Ok(r))) => Ok(r),
        Some(Some(Err(code))) => Err(code),
        Some(None) => {
            set_last_error("NetworkSession resource not installed on World (call NetPlugin::build first)");
            Err(net_status::NetMissing)
        }
        None => {
            set_last_error("world pointer not set on current thread, or borrow contended");
            Err(net_status::WorldUnavailable)
        }
    }
}

pub(super) fn with_replication_bridge<R>(
    f: impl FnOnce(&crate::replication::ReplicationBridgeSession) -> Result<R, u32>,
) -> Result<R, u32> {
    match with_world(|world| {
        world
            .get_resource::<crate::replication::ReplicationBridgeSession>()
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

pub(super) fn map_replication_bridge_error(error: crate::replication::ReplicationBridgeError) -> u32 {
    use crate::replication::ReplicationBridgeError;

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
    bridge: &crate::replication::ReplicationBridgeSession,
    peer: ConnectionId,
    payload: &[u8],
) -> Result<(), u32> {
    use crate::replication::ReplicationBridgeError;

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
// `NetworkSession` is added to the world by `NetPlugin::build`. C# never directly
// owns a `NetworkSession*` handle; it just accesses `NetworkSession` through the world-pointer
// machinery (`acacia_scripting_core::ffi::world_ptr`). All FFI calls
// below resolve `NetworkSession` via `with_net` / `with_net_mut`.
//
// Threading model: every call below is `Send + Sync`-safe inside the
// world-borrow window. The world-pointer guard already serialises
// reentrant FFI on the current thread; `NetworkSession` itself uses internal
// `Arc<Mutex<>>`s so cross-thread access (background driver thread vs
// engine thread) is sound.

#[cfg(any(feature = "quic", feature = "websocket"))]
pub(super) fn flush_net_events_to_engine_queue() -> Result<(), u32> {
    let events = match with_world(|world| {
        world.get_resource::<NetworkSession>().map(|net| {
            let events = net.runtime.drain_events();
            crate::core::plugin::dispatch_events_to_session_and_queue(Some(&net), &events, None);
            events
        })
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
            crate::core::plugin::dispatch_events_to_session_and_queue(None, &events, Some(queue));
        });
    Ok(())
}
