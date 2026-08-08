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
//!     spawns:  Vec<NetworkEntityId>,
//!     despawns: Vec<NetworkEntityId>,
//!     removals: Vec<ComponentRemoval>,
//!     entries: Vec<DeltaEntry>,
//! }
//! ComponentRemoval {
//!     entity:  NetworkEntityId,
//!     type_id: u64,
//! }
//! DeltaEntry {
//!     entity:    NetworkEntityId,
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
//! `NetworkSession::send_bytes` escape hatch the spec leaves Tentative.

use serde::{Deserialize, Serialize};

use crate::replication::entity::NetworkEntityId;
use crate::NetMessage;

pub const MAX_REPLICATION_ENTRIES_PER_MESSAGE: usize = 65_536;
pub const MAX_COMPONENT_REMOVALS_PER_MESSAGE: usize = 65_536;
pub const MAX_STRUCTURAL_ENTITIES_PER_MESSAGE: usize = 65_536;
pub const NETWORK_ENTITY_ID_ENCODED_BYTES: usize = std::mem::size_of::<u64>();

/// Stable, path-hash identifier for a `Replicated` component type. Same
/// derivation as `MessageTypeId` so the same identity guarantees apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(transparent)]
pub struct ReplicatedTypeId(pub u64);

impl ReplicatedTypeId {
    pub fn from_path(module_path: &str, type_name: &str) -> Self {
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
    pub entity: NetworkEntityId,
    /// Wire id of the replicated component type.
    pub type_id: u64,
    /// `true` when `payload` is a full snapshot (no baseline available on the
    /// receiver); `false` when `payload` is a field-mask delta.
    pub full: bool,
    /// `encode_full` or `encode_delta` output, depending on `full`.
    pub payload: Vec<u8>,
}

impl DeltaEntry {
    pub const FIXED_ENCODED_BYTES: usize = 8 + 8 + 1 + 8;

    pub fn encoded_len(&self) -> usize {
        Self::FIXED_ENCODED_BYTES.saturating_add(self.payload.len())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ComponentRemoval {
    pub entity: NetworkEntityId,
    pub type_id: u64,
}

impl ComponentRemoval {
    pub const ENCODED_BYTES: usize = NETWORK_ENTITY_ID_ENCODED_BYTES + std::mem::size_of::<u64>();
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
    pub spawns: Vec<NetworkEntityId>,
    pub despawns: Vec<NetworkEntityId>,
    pub removals: Vec<ComponentRemoval>,
    /// Per-entity per-component deltas (or full snapshots when the receiver
    /// has no baseline yet).
    pub entries: Vec<DeltaEntry>,
}

impl ReplicationMessage {
    pub const FIXED_ENCODED_BYTES: usize = 4 + 4 * 8;

    pub fn encoded_payload_len(&self) -> usize {
        let structural_bytes = self
            .spawns
            .len()
            .saturating_add(self.despawns.len())
            .saturating_mul(NETWORK_ENTITY_ID_ENCODED_BYTES);
        let removal_bytes = self
            .removals
            .len()
            .saturating_mul(ComponentRemoval::ENCODED_BYTES);
        self.entries.iter().fold(
            Self::FIXED_ENCODED_BYTES
                .saturating_add(structural_bytes)
                .saturating_add(removal_bytes),
            |size, entry| size.saturating_add(entry.encoded_len()),
        )
    }

    pub fn encoded_frame_len(&self) -> usize {
        crate::core::codec::FRAME_HEADER_BYTES.saturating_add(self.encoded_payload_len())
    }

    pub fn single_entry_frame_len(payload_len: usize) -> usize {
        crate::core::codec::FRAME_HEADER_BYTES
            .saturating_add(Self::FIXED_ENCODED_BYTES)
            .saturating_add(DeltaEntry::FIXED_ENCODED_BYTES)
            .saturating_add(payload_len)
    }
}

impl NetMessage for ReplicationMessage {
    const COMPRESS: bool = false;

    fn type_id() -> crate::MessageTypeId {
        crate::MessageTypeId::from_path("acacia_net::replication::wire", "ReplicationMessage")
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
        crate::MessageTypeId::from_path("acacia_net::replication::wire", "ReplicationAck")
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
        let a = ReplicatedTypeId::from_path("acacia_net::tests", "Health");
        let b = ReplicatedTypeId::from_path("acacia_net::tests", "Health");
        assert_eq!(a, b);
        let c = ReplicatedTypeId::from_path("acacia_net::tests", "Other");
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
        assert_eq!(
            ReplicationMessage::type_id(),
            crate::MessageTypeId::from_path("acacia_net::replication::wire", "ReplicationMessage",)
        );
    }

    #[test]
    fn component_removal_round_trips_in_v1_message() {
        let message = ReplicationMessage {
            tick: 9,
            spawns: Vec::new(),
            despawns: Vec::new(),
            removals: vec![ComponentRemoval {
                entity: NetworkEntityId::new(7).unwrap(),
                type_id: 0x1234,
            }],
            entries: Vec::new(),
        };

        let bytes = crate::core::codec::encode_bounded_str(&message).unwrap();
        let decoded: ReplicationMessage = crate::core::codec::decode_bounded_str(&bytes).unwrap();

        assert_eq!(decoded, message);
    }

    #[test]
    fn network_entity_id_rejects_zero_on_the_wire() {
        let bytes = 0u64.to_le_bytes();
        assert!(crate::core::codec::decode_bounded_str::<NetworkEntityId>(&bytes).is_err());
    }

    #[test]
    fn encoded_size_estimator_matches_bincode() {
        let first = NetworkEntityId::new(1).unwrap();
        let second = NetworkEntityId::new(3).unwrap();
        let removed = NetworkEntityId::new(6).unwrap();
        let message = ReplicationMessage {
            tick: 7,
            spawns: vec![first],
            despawns: vec![removed],
            removals: vec![ComponentRemoval {
                entity: second,
                type_id: 3,
            }],
            entries: vec![
                DeltaEntry {
                    entity: first,
                    type_id: 2,
                    full: true,
                    payload: vec![],
                },
                DeltaEntry {
                    entity: second,
                    type_id: 4,
                    full: false,
                    payload: vec![5; 257],
                },
            ],
        };
        let encoded = crate::core::codec::encode_bounded_str(&message).unwrap();

        assert_eq!(message.encoded_payload_len(), encoded.len());
        assert_eq!(
            message.encoded_frame_len(),
            crate::core::codec::FRAME_HEADER_BYTES + encoded.len()
        );
        assert_eq!(
            ReplicationMessage::single_entry_frame_len(257),
            crate::core::codec::FRAME_HEADER_BYTES
                + ReplicationMessage::FIXED_ENCODED_BYTES
                + DeltaEntry::FIXED_ENCODED_BYTES
                + 257
        );
    }
}
