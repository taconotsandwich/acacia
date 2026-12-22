//! Integration tests of the networking C ABI.
//!
//! These tests stand up a real `App` (loopback transport), bind its `World`
//! to the thread-local world pointer the exports read, and call the exports
//! the way the C# bridge does.

use std::net::SocketAddr;
use std::time::Duration;

use acacia_app::App;
use acacia_events::{
    ArenaReader, DRAIN_FLAG_ADVANCE_CURSOR, EventBlock, EventId, FfiEngineEvent, FfiEngineEventBatchInfo,
};
use acacia_net::core::plugin::TransportChoice;
use acacia_net::core::transport::loopback::LoopbackFabric;
use acacia_net::replication::{MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER, ReplicationBridgeSession};
use acacia_net::{ChannelKind, ConnectionId, MessageTypeId, NetError, NetMessage, NetPlugin, NetSession};
#[cfg(feature = "quic")]
use acacia_net::{QuicLocalDevelopmentIdentity, SessionRole, SessionState};
use acacia_net_ffi::{
    self as ffi, FfiRawIncoming, FfiReplicationBridgeDisconnectLease, FfiReplicationBridgeLease, FfiSessionStatus,
    net_status,
};
#[cfg(feature = "quic")]
use acacia_net_ffi::{FfiByteSlice, FfiSessionRole, FfiSessionState};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{acacia_error_clear, acacia_error_get_last};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use serde::{Deserialize, Serialize};

mod bridge;
mod events_rpc;
mod interest;
mod quic;
mod raw_messages;
mod session;
mod standalone;
mod support;

use support::*;

/// Managed code never binds the two QUIC start exports, so the table leaves
/// them out; every other export is in it.
#[cfg(feature = "quic")]
#[test]
fn the_export_table_covers_every_export_managed_code_binds() {
    let unregistered = acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &ffi::DOMAIN_FFI_EXPORTS,
    )
    .expect("the crate's sources are readable");
    assert_eq!(
        unregistered,
        [
            "acacia_net_quic_host_authenticated",
            "acacia_net_quic_listen_authenticated"
        ]
    );
}

// ---------------------------------------------------------------------------
// 1. MessageTypeId computed from C ABI matches Rust's `<T as NetMessage>::type_id`.
// ---------------------------------------------------------------------------

#[derive(NetMessage, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
struct ProbeMsg {
    seq: u32,
    text: String,
}
