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
    /// Ordered, guaranteed, head-of-line. QUIC: one bidirectional stream
    /// per registered message type (see cross-type caveat below).
    ///
    /// **Cross-type ordering caveat (W8.5 A7).** Ordering is **per-message-type**:
    /// each registered `T` gets its own QUIC stream. Two messages of
    /// different types sent in sequence on the same engine thread may
    /// arrive at the receiver in *either* order. Consumers porting from
    /// TCP / WebSocket / "single ordered stream" mental models are often
    /// surprised here -- the editor-livesync dogfood (W8) hit this when
    /// a `Spawn` and a `Move` for the same entity arrived out of order.
    ///
    /// If cross-type ordering matters, use one of:
    ///
    /// 1. A single wrapper message that carries an enum payload (every
    ///    variant rides the same stream).
    /// 2. Manual sequence numbers + a re-orderer on the receive side.
    /// 3. The same `Sender<T>` (typed) for every message you need
    ///    ordered together -- two `Sender<T>` instances for different `T`
    ///    share **nothing** at the stream level.
    ///
    /// The same caveat applies to `ReliableUnordered` (each `T` rides
    /// short-lived streams keyed by type id).
    ReliableOrdered = 0,
    /// Guaranteed, unordered. QUIC: short-lived streams.
    ///
    /// Same per-type stream caveat as `ReliableOrdered`. Unordered does
    /// not mean "one shared firehose"; each `T` is its own delivery
    /// lane.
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
