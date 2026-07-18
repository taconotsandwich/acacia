//! Integration tests for the `acacia-net::ffi` C ABI module (W4b).
//!
//! These tests stand up a real `App` (loopback transport), park the
//! `&mut World` on the thread-local world pointer that the FFI uses,
//! and drive the FFI entry points the way a C# bridge would.
//!
//! All tests are gated on the `ffi` Cargo feature so they only run
//! when that feature is enabled. Run with:
//!
//! ```bash
//! cargo test --package acacia-net --features ffi --test ffi
//! ```

#![cfg(feature = "ffi")]

use std::net::SocketAddr;
use std::time::Duration;

use acacia_app::App;
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::ffi::{
    self, net_status, FfiNetEvent, FfiNetEventKind, FfiRawIncoming,
    FfiReplicationBridgeDisconnectLease, FfiReplicationBridgeLease, FfiSessionStatus,
    FFI_NET_EVENT_QUEUE_CAPACITY,
};
#[cfg(feature = "quic")]
use acacia_net::ffi::{FfiByteSlice, FfiSessionRole, FfiSessionState};
use acacia_net::replication::{ReplicationBridgeSession, MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER};
use acacia_net::{
    ChannelKind, ConnectionId, MessageTypeId, NetError, NetMessage, NetPlugin, NetworkSession,
};
#[cfg(feature = "quic")]
use acacia_net::{QuicLocalDevelopmentIdentity, SessionRole, SessionState};
use acacia_scripting_core::error_buffer::{acacia_clear_error, acacia_get_last_error};
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::StatusCode;
use serde::{Deserialize, Serialize};

#[path = "ffi/bridge.rs"]
mod bridge;
#[path = "ffi/events_rpc.rs"]
mod events_rpc;
#[path = "ffi/quic.rs"]
mod quic;
#[path = "ffi/raw_messages.rs"]
mod raw_messages;
#[path = "ffi/session.rs"]
mod session;
#[path = "ffi/standalone.rs"]
mod standalone;
#[path = "ffi/support.rs"]
mod support;

use support::*;

// ---------------------------------------------------------------------------
// 1. MessageTypeId computed from C ABI matches Rust's `<T as NetMessage>::type_id`.
// ---------------------------------------------------------------------------

#[derive(NetMessage, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
struct ProbeMsg {
    seq: u32,
    text: String,
}
