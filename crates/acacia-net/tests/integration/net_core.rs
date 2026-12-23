//! Integration tests for the `acacia-net::core` module.
//!
//! Covers:
//!
//! - `MessageTypeId` stability via a snapshot test.
//! - Codec round-trip via `proptest`.
//! - Channel ordering for `ReliableOrdered` on `LoopbackTransport`.
//! - `NetError::Backpressure` returned on bounded queue full.
//! - Unknown `MessageTypeId` is logged + dropped, not fatal.

use acacia_net::NetMessage;

mod support;

#[derive(NetMessage, Debug, PartialEq, Eq, Clone)]
struct SnapMsg {
    value: u32,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(NetMessage, Debug, PartialEq, Eq, Clone)]
struct PropMsg {
    seq: u32,
    text: String,
    tag: Vec<u8>,
}

#[derive(NetMessage, Debug, Clone, PartialEq, Eq)]
struct Numbered {
    n: u32,
}

#[derive(NetMessage, Debug, Clone)]
struct UnknownMsg {
    junk: u64,
}

#[derive(NetMessage, Debug, Clone)]
struct ConflictMsg {
    x: u8,
}

mod codec;
mod endpoint;
#[cfg(any(feature = "quic", feature = "websocket"))]
mod launch;
mod lifecycle;
mod link_conditions;
mod live_link;
mod loopback;
mod net_serializable;
