//! Wire types for the replication module.
//!
//! `ReplicationMessage` packs one tick's worth of per-entity, per-component
//! deltas into a single payload. `ReplicationAck` is the client-to-server
//! acknowledgement that advances the per-connection baseline tick.
//!
//! Wire layout (postcard-serialised):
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
//!     payload:   Vec<u8>, // either encode_full_into() or encode_delta() output
//! }
//! ReplicationAck { tick: u32 }
//! ```
//!
//! Both messages travel on a single typed `Sender<T>` (`ReplicationMessage`
//! server -> client, `ReplicationAck` client -> server), which keeps the
//! batching benefit (one postcard encode per tick) without needing the
//! `NetworkSession::send_bytes` escape hatch the spec leaves Tentative.

use serde::{Deserialize, Serialize};

use crate::replication::entity::NetworkEntityId;
use crate::NetMessage;

pub const MAX_REPLICATION_ENTRIES_PER_MESSAGE: usize = 65_536;
pub const MAX_COMPONENT_REMOVALS_PER_MESSAGE: usize = 65_536;
pub const MAX_STRUCTURAL_ENTITIES_PER_MESSAGE: usize = 65_536;

/// Returns an unsigned varint's encoded width and must agree with postcard's
/// encoding. Signed values must be zigzagged before calling it.
pub(crate) const fn varint_len(value: u64) -> usize {
    if value == 0 {
        1
    } else {
        (64 - value.leading_zeros()).div_ceil(7) as usize
    }
}

impl NetworkEntityId {
    pub fn encoded_len(&self) -> usize {
        varint_len(self.get())
    }
}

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
    /// `encode_full_into` or `encode_delta` output, depending on `full`.
    pub payload: Vec<u8>,
}

impl DeltaEntry {
    pub fn encoded_len(&self) -> usize {
        self.entity
            .encoded_len()
            .saturating_add(varint_len(self.type_id))
            .saturating_add(1)
            .saturating_add(varint_len(self.payload.len() as u64))
            .saturating_add(self.payload.len())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ComponentRemoval {
    pub entity: NetworkEntityId,
    pub type_id: u64,
}

impl ComponentRemoval {
    pub fn encoded_len(&self) -> usize {
        self.entity
            .encoded_len()
            .saturating_add(varint_len(self.type_id))
    }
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
    pub fn encoded_payload_len(&self) -> usize {
        let size = varint_len(u64::from(self.tick))
            .saturating_add(varint_len(self.spawns.len() as u64))
            .saturating_add(varint_len(self.despawns.len() as u64))
            .saturating_add(varint_len(self.removals.len() as u64))
            .saturating_add(varint_len(self.entries.len() as u64));
        let size = self
            .spawns
            .iter()
            .chain(&self.despawns)
            .fold(size, |size, entity| {
                size.saturating_add(entity.encoded_len())
            });
        let size = self.removals.iter().fold(size, |size, removal| {
            size.saturating_add(removal.encoded_len())
        });
        self.entries
            .iter()
            .fold(size, |size, entry| size.saturating_add(entry.encoded_len()))
    }

    pub fn encoded_frame_len(&self) -> usize {
        crate::core::codec::FRAME_HEADER_BYTES.saturating_add(self.encoded_payload_len())
    }

    pub fn single_entry_frame_len(
        tick: u32,
        entity: NetworkEntityId,
        type_id: u64,
        payload_len: usize,
    ) -> usize {
        crate::core::codec::FRAME_HEADER_BYTES
            .saturating_add(varint_len(u64::from(tick)))
            .saturating_add(varint_len(0).saturating_mul(3))
            .saturating_add(varint_len(1))
            .saturating_add(entity.encoded_len())
            .saturating_add(varint_len(type_id))
            .saturating_add(1)
            .saturating_add(varint_len(payload_len as u64))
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
    fn varint_len_matches_postcard_at_boundaries() {
        let mut unsigned_values = vec![0, u64::MAX];
        for shift in (7..64).step_by(7) {
            let boundary = 1_u64 << shift;
            unsigned_values.extend([boundary - 1, boundary, boundary + 1]);
        }
        for value in unsigned_values {
            assert_eq!(
                varint_len(value),
                postcard::to_allocvec(&value).unwrap().len()
            );
        }

        let mut signed_values = vec![i64::MIN, -1, 0, 1, i64::MAX];
        for shift in (7..64).step_by(7) {
            let boundary = 1_i64 << (shift - 1);
            signed_values.extend([boundary - 1, boundary, -boundary, -boundary - 1]);
        }
        for value in signed_values {
            let zigzagged = ((value as u64) << 1) ^ ((value >> 63) as u64);
            assert_eq!(
                varint_len(zigzagged),
                postcard::to_allocvec(&value).unwrap().len()
            );
        }
    }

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
        let bytes = [0x00];
        assert!(crate::core::codec::decode_bounded_str::<NetworkEntityId>(&bytes).is_err());
    }

    #[test]
    fn encoded_size_estimator_matches_wire_payload() {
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
            ReplicationMessage::single_entry_frame_len(
                message.tick,
                message.entries[1].entity,
                message.entries[1].type_id,
                message.entries[1].payload.len(),
            ),
            ReplicationMessage {
                tick: message.tick,
                spawns: Vec::new(),
                despawns: Vec::new(),
                removals: Vec::new(),
                entries: vec![message.entries[1].clone()],
            }
            .encoded_frame_len()
        );
    }
}
