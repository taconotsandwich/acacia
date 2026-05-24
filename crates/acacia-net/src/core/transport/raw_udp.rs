//! `RawUdpTransport` is **not** W3 scope. The `Transport` trait still admits
//! it; the implementation lands later.
//!
//! TODO(W5+): Implement seq/ack/bitfield reliability on top of plain UDP per
//! the design notes §Transport ("Lower priority than QUIC; ships alongside
//! to bound `quinn`'s pre-1.0 ABI volatility").

#![cfg(feature = "raw-udp")]

compile_error!(
    "raw-udp transport is not implemented yet; see crates/acacia-net/src/core/transport/raw_udp.rs"
);
