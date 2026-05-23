//! Channel kinds.
//!
//! The three delivery semantics shipped by the core. **Channel kind is bound
//! to a message type once at declaration time** -- see spec 5h §Channels
//! ("No `ChannelId(u8)` is exposed to game code"). The kind is a runtime
//! parameter to the declaration, not a type tag.

use serde::{Deserialize, Serialize};

/// Delivery guarantee for a message type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum ChannelKind {
    /// Ordered, guaranteed, head-of-line. QUIC: bidirectional stream.
    ReliableOrdered = 0,
    /// Guaranteed, unordered. QUIC: short-lived streams.
    ReliableUnordered = 1,
    /// Fire-and-forget. QUIC: datagram.
    Unreliable = 2,
}

impl ChannelKind {
    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::ReliableOrdered),
            1 => Some(Self::ReliableUnordered),
            2 => Some(Self::Unreliable),
            _ => None,
        }
    }
}
