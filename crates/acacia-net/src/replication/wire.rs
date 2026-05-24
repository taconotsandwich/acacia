//! Wire types for the replication module.
//!
//! `ReplicationMessage` packs one tick's worth of per-entity, per-component
//! deltas into a single payload. `ReplicationAck` is the client-to-server
//! acknowledgement that advances the per-connection baseline tick.
//!
//! Wire layout (bincode-serialised):
//!
//! ```text
//! ReplicationMessage {
//!     tick:    u32,
//!     entries: Vec<DeltaEntry>,
//! }
//! DeltaEntry {
//!     entity:    u64,     // raw bits of acacia_core::Entity
//!     type_id:   u64,     // ReplicatedTypeId.raw()
//!     full:      bool,    // true = full snapshot, false = field-mask delta
//!     payload:   Vec<u8>, // either encode_full() or encode_delta() output
//! }
//! ReplicationAck { tick: u32 }
//! ```
//!
//! Both messages travel on a single typed `Sender<T>` (`ReplicationMessage`
//! server -> client, `ReplicationAck` client -> server), which keeps the
//! batching benefit (one bincode encode per tick) without needing the
//! `Net::send_bytes` escape hatch the spec leaves Tentative.

use serde::{Deserialize, Serialize};

use crate::NetMessage;

/// Stable, path-hash identifier for a `Replicated` component type. Same
/// derivation as `MessageTypeId` so the same identity guarantees apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct ReplicatedTypeId(pub u64);

impl ReplicatedTypeId {
    pub fn from_path(module_path: &str, type_name: &str, _type_name_hash: u64) -> Self {
        let mut input = String::with_capacity(module_path.len() + 2 + type_name.len());
        input.push_str(module_path);
        input.push_str("::");
        input.push_str(type_name);
        Self(xxhash_rust::xxh3::xxh3_64(input.as_bytes()))
    }

    pub fn raw(self) -> u64 {
        self.0
    }
}

/// One per-entity per-component update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeltaEntry {
    /// Raw bits of `acacia_core::Entity` (index | (generation << 32)).
    pub entity: u64,
    /// Wire id of the replicated component type.
    pub type_id: u64,
    /// `true` when `payload` is a full snapshot (no baseline available on the
    /// receiver); `false` when `payload` is a field-mask delta.
    pub full: bool,
    /// `encode_full` or `encode_delta` output, depending on `full`.
    pub payload: Vec<u8>,
}

/// One tick's batch of replication updates. Server -> client.
///
/// W6 INTEGRATION NOTE: this stays a pure replication wire type. The
/// prediction <-> replication bridge ships separately at
/// `prediction::bridge` (gated on
/// `cfg(all(feature = "prediction", feature = "replication"))`). It
/// reads `ReplicationApplied` (the fan-out of this type's applied
/// stream) and synthesizes `ServerSnapshot<S>` from it. Option (b) of
/// the W4.5 integration prompt; see the bridge module for rationale.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicationMessage {
    /// Server tick this batch corresponds to.
    pub tick: u32,
    /// Per-entity per-component deltas (or full snapshots when the receiver
    /// has no baseline yet).
    pub entries: Vec<DeltaEntry>,
}

impl NetMessage for ReplicationMessage {
    const COMPRESS: bool = false;

    fn type_id() -> crate::MessageTypeId {
        crate::MessageTypeId::from_path(
            "acacia_net::replication::wire",
            "ReplicationMessage",
            0xa1ec_1a5e_ed5f_0001,
        )
    }

    fn type_name() -> &'static str {
        "ReplicationMessage"
    }
}

/// Client -> server: acknowledges that all server ticks up to and including
/// `tick` have been applied locally. Server uses this to advance the
/// per-connection baseline and drop the now-redundant snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplicationAck {
    pub tick: u32,
}

impl NetMessage for ReplicationAck {
    const COMPRESS: bool = false;

    fn type_id() -> crate::MessageTypeId {
        crate::MessageTypeId::from_path(
            "acacia_net::replication::wire",
            "ReplicationAck",
            0xa1ec_1a5e_ed5f_0002,
        )
    }

    fn type_name() -> &'static str {
        "ReplicationAck"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replicated_type_id_is_deterministic() {
        let a = ReplicatedTypeId::from_path("acacia_net::tests", "Health", 0);
        let b = ReplicatedTypeId::from_path("acacia_net::tests", "Health", 0);
        assert_eq!(a, b);
        let c = ReplicatedTypeId::from_path("acacia_net::tests", "Other", 0);
        assert_ne!(a, c);
    }

    #[test]
    fn replication_message_is_a_net_message() {
        // Sanity: ensure NetMessage impls compile + the wire id is stable.
        assert_ne!(ReplicationMessage::type_id().raw(), 0);
        assert_ne!(ReplicationAck::type_id().raw(), 0);
        assert_ne!(
            ReplicationMessage::type_id().raw(),
            ReplicationAck::type_id().raw()
        );
    }
}
