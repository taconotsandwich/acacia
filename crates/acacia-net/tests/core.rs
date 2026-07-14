//! Integration tests for the `acacia-net::core` module.
//!
//! Covers spec verification properties from §Phase Gate /
//! §Formally Verifiable Properties:
//!
//! - `MessageTypeId` stability via a snapshot test.
//! - Codec round-trip via `proptest`.
//! - Channel ordering for `ReliableOrdered` on `LoopbackTransport`.
//! - `NetError::Backpressure` returned on bounded queue full.
//! - Unknown `MessageTypeId` is logged + dropped, not fatal.

use std::net::SocketAddr;
use std::time::Duration;

use acacia_app::App;
use acacia_net::core::plugin::TransportChoice;
use acacia_net::{
    core::channel::ChannelKind,
    core::transport::loopback::{LoopbackFabric, LoopbackFaults},
    Net, NetError, NetInbox, NetMessage, NetPlugin, Sender, SessionRole, SessionState,
    TransportConfig,
};
#[cfg(not(target_arch = "wasm32"))]
use proptest::prelude::*;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Snapshot: MessageTypeId for a fixed type is stable across builds.
// ---------------------------------------------------------------------------

#[derive(NetMessage, Serialize, Deserialize, Debug, PartialEq, Eq, Clone)]
struct SnapMsg {
    value: u32,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(NetMessage, Serialize, Deserialize, Debug, PartialEq, Eq, Clone)]
struct PropMsg {
    seq: u32,
    text: String,
    tag: Vec<u8>,
}

#[derive(NetMessage, Serialize, Deserialize, Debug, PartialEq, Eq, Clone)]
#[net_message(version = 7)]
struct VersionedMsg {
    value: u32,
}

#[derive(NetMessage, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
struct Numbered {
    n: u32,
}

#[derive(NetMessage, Serialize, Deserialize, Debug, Clone)]
struct UnknownMsg {
    junk: u64,
}

#[derive(NetMessage, Serialize, Deserialize, Debug, Clone)]
struct ConflictMsg {
    x: u8,
}

fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

#[path = "core/hardening.rs"]
mod hardening;
#[path = "core/identity.rs"]
mod identity;
#[path = "core/session.rs"]
mod session;
#[path = "core/transport.rs"]
mod transport;
