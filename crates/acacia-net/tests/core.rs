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

use acacia_net::NetMessage;
use serde::{Deserialize, Serialize};

#[path = "core/support.rs"]
mod support;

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

#[path = "core/codec.rs"]
mod codec;
#[path = "core/lifecycle.rs"]
mod lifecycle;
#[path = "core/loopback.rs"]
mod loopback;
