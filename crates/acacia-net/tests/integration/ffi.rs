//! Integration tests for the `acacia-net::ffi` C ABI module (W4b).
//!
//! These tests stand up a real `App` (loopback transport), park the
//! `&mut World` on the thread-local world pointer that the FFI uses,
//! and drive the FFI entry points the way a C# bridge would.
//!
//! All tests are gated on the `script-bridge` Cargo feature so they only run
//! when that feature is enabled. Run with:
//!
//! ```bash
//! cargo test --package acacia-net --features script-bridge --test integration -- ffi::
//! ```

use std::net::SocketAddr;
use std::time::Duration;

use acacia_app::App;
use acacia_events::{
    ArenaReader, DRAIN_FLAG_ADVANCE_CURSOR, EventBlock, EventId, FfiEngineEvent, FfiEngineEventBatchInfo,
};
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::ffi::{
    self, FfiRawIncoming, FfiReplicationBridgeDisconnectLease, FfiReplicationBridgeLease, FfiSessionStatus, net_status,
};
#[cfg(feature = "quic")]
use acacia_net::ffi::{FfiByteSlice, FfiSessionRole, FfiSessionState};
use acacia_net::replication::{MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER, ReplicationBridgeSession};
use acacia_net::{ChannelKind, ConnectionId, MessageTypeId, NetError, NetMessage, NetPlugin, NetworkSession};
#[cfg(feature = "quic")]
use acacia_net::{QuicLocalDevelopmentIdentity, SessionRole, SessionState};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{acacia_clear_error, acacia_get_last_error};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use serde::{Deserialize, Serialize};

mod bridge;
mod events_rpc;
mod quic;
mod raw_messages;
mod session;
mod standalone;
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
